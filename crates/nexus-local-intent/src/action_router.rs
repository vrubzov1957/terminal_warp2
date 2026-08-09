use crate::{entities::normalize_text, family_router::hashed_features};
use std::{cmp::Ordering, sync::OnceLock};

const MODEL: &[u8] = include_bytes!("../../../assets/intent/action-router-v1.bin");
const MAGIC: &[u8; 8] = b"NXACTR1\0";

pub const MIN_ACTION_SIGNAL_PROBABILITY: f32 = 0.15;
pub const STRONG_ACTION_PROBABILITY: f32 = 0.45;
pub const STRONG_ACTION_MARGIN: f32 = 0.18;

#[derive(Clone, Debug)]
pub struct ActionScore {
    pub action_id: String,
    pub probability: f32,
}

#[derive(Clone, Debug)]
pub struct ActionRouter {
    dimension: usize,
    actions: Vec<String>,
    biases: Vec<f32>,
    weights: Vec<f32>,
}

impl ActionRouter {
    pub fn built_in() -> Result<Self, String> {
        Self::from_bytes(MODEL)
    }

    #[must_use]
    pub fn global() -> &'static Self {
        static ROUTER: OnceLock<ActionRouter> = OnceLock::new();
        ROUTER.get_or_init(|| {
            ActionRouter::built_in()
                .unwrap_or_else(|error| panic!("built-in intent action router is invalid: {error}"))
        })
    }

    #[must_use]
    pub fn rank(&self, text: &str, limit: usize) -> Vec<ActionScore> {
        let canonical = canonicalize_action_text(text);
        let features = hashed_features(&canonical, self.dimension);
        let mut logits = self.biases.clone();
        for (action_index, logit) in logits.iter_mut().enumerate() {
            let offset = action_index * self.dimension;
            for &(feature, value) in &features {
                *logit += self.weights[offset + feature] * value;
            }
        }
        let probabilities = softmax(&logits);
        let mut ranked = self
            .actions
            .iter()
            .cloned()
            .zip(probabilities)
            .map(|(action_id, probability)| ActionScore {
                action_id,
                probability,
            })
            .collect::<Vec<_>>();
        ranked.sort_by(|left, right| {
            right
                .probability
                .partial_cmp(&left.probability)
                .unwrap_or(Ordering::Equal)
                .then_with(|| left.action_id.cmp(&right.action_id))
        });
        ranked.truncate(limit.min(ranked.len()));
        ranked
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut cursor = Cursor::new(bytes);
        if cursor.take(8)? != MAGIC {
            return Err("unexpected action-router magic".to_owned());
        }
        let dimension =
            usize::try_from(cursor.u32()?).map_err(|_| "action-router dimension overflow")?;
        let action_count = usize::from(cursor.u16()?);
        if !(128..=65_536).contains(&dimension) || !(2..=128).contains(&action_count) {
            return Err("action-router dimensions are outside safety bounds".to_owned());
        }
        let mut actions = Vec::with_capacity(action_count);
        for _ in 0..action_count {
            let length = usize::from(cursor.u16()?);
            let name = std::str::from_utf8(cursor.take(length)?)
                .map_err(|_| "action-router label is not UTF-8")?
                .to_owned();
            if name.is_empty() || actions.contains(&name) {
                return Err("action-router labels must be unique and non-empty".to_owned());
            }
            actions.push(name);
        }
        let biases = (0..action_count)
            .map(|_| cursor.f32())
            .collect::<Result<Vec<_>, _>>()?;
        let weight_count = dimension
            .checked_mul(action_count)
            .ok_or_else(|| "action-router weight count overflow".to_owned())?;
        let weights = (0..weight_count)
            .map(|_| cursor.f32())
            .collect::<Result<Vec<_>, _>>()?;
        if !cursor.remaining().is_empty() {
            return Err("action-router artifact contains trailing bytes".to_owned());
        }
        Ok(Self {
            dimension,
            actions,
            biases,
            weights,
        })
    }
}

fn canonicalize_action_text(text: &str) -> String {
    const FILE_SUFFIXES: &[&str] = &[
        "log", "txt", "md", "markdown", "json", "toml", "yaml", "yml", "xml", "csv", "png", "jpg",
        "jpeg", "webp", "gif", "svg", "mov", "mp4", "mkv", "avi", "webm", "mp3", "wav", "flac",
        "zip", "tar", "gz", "html", "htm", "docx", "pdf", "rs", "py", "js", "ts", "tsx", "jsx",
        "sh", "zsh", "bash", "conf", "ini",
    ];

    normalize_text(text)
        .split_whitespace()
        .filter_map(|raw| {
            let token = raw.trim_matches(|character: char| {
                matches!(
                    character,
                    ',' | ';' | '!' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\''
                )
            });
            if token.is_empty() {
                return None;
            }
            if token.starts_with("http://") || token.starts_with("https://") {
                return Some("__url__".to_owned());
            }
            if looks_like_dimensions(token) {
                return Some("__dimensions__".to_owned());
            }
            if token.is_ascii() && token.bytes().all(|byte| byte.is_ascii_digit()) {
                return Some("__number__".to_owned());
            }
            if dotted_numeric_host(token) {
                return Some("__host__".to_owned());
            }
            let suffix = token
                .rsplit_once('.')
                .map_or("", |(_, extension)| extension);
            let known_suffix = FILE_SUFFIXES
                .iter()
                .any(|candidate| suffix.eq_ignore_ascii_case(candidate));
            if token.starts_with("./")
                || token.starts_with("../")
                || token.starts_with("~/")
                || token.starts_with('/')
                || token.contains('/')
                || known_suffix
            {
                return Some(if known_suffix {
                    format!("__path_ext_{}__", suffix.to_ascii_lowercase())
                } else {
                    "__path__".to_owned()
                });
            }
            let hostname_signal = token.contains('.')
                || token.contains('-')
                || token.bytes().any(|byte| byte.is_ascii_digit());
            if hostname_signal && token.is_ascii() && !known_suffix {
                return Some("__host__".to_owned());
            }
            Some(token.to_owned())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn looks_like_dimensions(value: &str) -> bool {
    let Some((width, height)) = value.split_once('x').or_else(|| value.split_once('X')) else {
        return false;
    };
    !width.is_empty()
        && !height.is_empty()
        && width.bytes().all(|byte| byte.is_ascii_digit())
        && height.bytes().all(|byte| byte.is_ascii_digit())
}

fn dotted_numeric_host(value: &str) -> bool {
    value.contains('.')
        && value.split('.').all(|part| {
            !part.is_empty() && part.len() <= 3 && part.bytes().all(|byte| byte.is_ascii_digit())
        })
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let end = self
            .offset
            .checked_add(count)
            .ok_or_else(|| "action-router cursor overflow".to_owned())?;
        let value = self
            .bytes
            .get(self.offset..end)
            .ok_or_else(|| "action-router artifact is truncated".to_owned())?;
        self.offset = end;
        Ok(value)
    }

    fn u16(&mut self) -> Result<u16, String> {
        let bytes: [u8; 2] = self
            .take(2)?
            .try_into()
            .map_err(|_| "invalid u16 in action-router artifact")?;
        Ok(u16::from_le_bytes(bytes))
    }

    fn u32(&mut self) -> Result<u32, String> {
        let bytes: [u8; 4] = self
            .take(4)?
            .try_into()
            .map_err(|_| "invalid u32 in action-router artifact")?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn f32(&mut self) -> Result<f32, String> {
        let bytes: [u8; 4] = self
            .take(4)?
            .try_into()
            .map_err(|_| "invalid f32 in action-router artifact")?;
        let value = f32::from_le_bytes(bytes);
        if value.is_finite() {
            Ok(value)
        } else {
            Err("action-router artifact contains non-finite weight".to_owned())
        }
    }

    fn remaining(&self) -> &'a [u8] {
        &self.bytes[self.offset..]
    }
}

fn softmax(logits: &[f32]) -> Vec<f32> {
    let peak = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut values = logits
        .iter()
        .map(|value| (*value - peak).exp())
        .collect::<Vec<_>>();
    let total = values.iter().sum::<f32>().max(f32::EPSILON);
    for value in &mut values {
        *value /= total;
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn technical_values_are_canonicalized_before_action_routing() {
        assert_eq!(
            canonicalize_action_text("trace route to 8.8.8.8"),
            canonicalize_action_text("trace route to 1.1.1.1")
        );
        assert_eq!(
            canonicalize_action_text("inspect demo.mp4 metadata"),
            canonicalize_action_text("inspect sample.mp4 metadata")
        );
    }

    #[test]
    fn built_in_action_router_separates_confusable_devops_actions() {
        let router = ActionRouter::built_in().expect("action router");
        let ssh = router.rank("подключись по ssh к 8.8.8.8", 3);
        assert_eq!(
            ssh.first().map(|score| score.action_id.as_str()),
            Some("remote.ssh_connect")
        );
        let trace = router.rank("трассировка до 8.8.8.8", 3);
        assert_eq!(
            trace.first().map(|score| score.action_id.as_str()),
            Some("net.trace_route")
        );
        let docker = router.rank("доккер процессы", 3);
        assert_eq!(
            docker.first().map(|score| score.action_id.as_str()),
            Some("docker.ps")
        );
        let question = router.rank("why is docker slow", 3);
        assert_eq!(
            question.first().map(|score| score.action_id.as_str()),
            Some("other")
        );
    }
}
