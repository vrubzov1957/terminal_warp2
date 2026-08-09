use crate::entities::normalize_text;
use std::{cmp::Ordering, sync::OnceLock};

const MODEL: &[u8] = include_bytes!("../../../assets/intent/router-v1.bin");
const MAGIC: &[u8; 8] = b"NXROUT1\0";
const LOGIT_SCALE: f32 = 1.0;

#[derive(Clone, Debug)]
pub struct FamilyScore {
    pub family: String,
    pub probability: f32,
}

#[derive(Clone, Debug)]
pub struct FamilyRouter {
    dimension: usize,
    families: Vec<String>,
    biases: Vec<f32>,
    weights: Vec<f32>,
}

impl FamilyRouter {
    pub fn built_in() -> Result<Self, String> {
        Self::from_bytes(MODEL)
    }

    #[must_use]
    pub fn global() -> &'static Self {
        static ROUTER: OnceLock<FamilyRouter> = OnceLock::new();
        ROUTER.get_or_init(|| {
            FamilyRouter::built_in()
                .unwrap_or_else(|error| panic!("built-in intent family router is invalid: {error}"))
        })
    }

    #[must_use]
    pub fn rank(&self, text: &str, limit: usize) -> Vec<FamilyScore> {
        let features = hashed_features(text, self.dimension);
        let mut logits = self.biases.clone();
        for (family_index, logit) in logits.iter_mut().enumerate() {
            let offset = family_index * self.dimension;
            for &(feature, value) in &features {
                *logit += self.weights[offset + feature] * value;
            }
            *logit *= LOGIT_SCALE;
        }
        let probabilities = softmax(&logits);
        let mut ranked = self
            .families
            .iter()
            .cloned()
            .zip(probabilities)
            .map(|(family, probability)| FamilyScore {
                family,
                probability,
            })
            .collect::<Vec<_>>();
        ranked.sort_by(|left, right| {
            right
                .probability
                .partial_cmp(&left.probability)
                .unwrap_or(Ordering::Equal)
                .then_with(|| left.family.cmp(&right.family))
        });
        ranked.truncate(limit.min(ranked.len()));
        ranked
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut cursor = Cursor::new(bytes);
        if cursor.take(8)? != MAGIC {
            return Err("unexpected router magic".to_owned());
        }
        let dimension = usize::try_from(cursor.u32()?).map_err(|_| "router dimension overflow")?;
        let family_count = usize::from(cursor.u16()?);
        if !(128..=65_536).contains(&dimension) || !(2..=64).contains(&family_count) {
            return Err("router dimensions are outside safety bounds".to_owned());
        }
        let mut families = Vec::with_capacity(family_count);
        for _ in 0..family_count {
            let length = usize::from(cursor.u16()?);
            let name = std::str::from_utf8(cursor.take(length)?)
                .map_err(|_| "router family name is not UTF-8")?
                .to_owned();
            if name.is_empty() || families.contains(&name) {
                return Err("router family names must be unique and non-empty".to_owned());
            }
            families.push(name);
        }
        let biases = (0..family_count)
            .map(|_| cursor.f32())
            .collect::<Result<Vec<_>, _>>()?;
        let weight_count = dimension
            .checked_mul(family_count)
            .ok_or_else(|| "router weight count overflow".to_owned())?;
        let weights = (0..weight_count)
            .map(|_| cursor.f32())
            .collect::<Result<Vec<_>, _>>()?;
        if !cursor.remaining().is_empty() {
            return Err("router artifact contains trailing bytes".to_owned());
        }
        Ok(Self {
            dimension,
            families,
            biases,
            weights,
        })
    }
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
            .ok_or_else(|| "router cursor overflow".to_owned())?;
        let value = self
            .bytes
            .get(self.offset..end)
            .ok_or_else(|| "router artifact is truncated".to_owned())?;
        self.offset = end;
        Ok(value)
    }

    fn u16(&mut self) -> Result<u16, String> {
        let bytes: [u8; 2] = self
            .take(2)?
            .try_into()
            .map_err(|_| "invalid u16 in router artifact")?;
        Ok(u16::from_le_bytes(bytes))
    }

    fn u32(&mut self) -> Result<u32, String> {
        let bytes: [u8; 4] = self
            .take(4)?
            .try_into()
            .map_err(|_| "invalid u32 in router artifact")?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn f32(&mut self) -> Result<f32, String> {
        let bytes: [u8; 4] = self
            .take(4)?
            .try_into()
            .map_err(|_| "invalid f32 in router artifact")?;
        let value = f32::from_le_bytes(bytes);
        if value.is_finite() {
            Ok(value)
        } else {
            Err("router artifact contains non-finite weight".to_owned())
        }
    }

    fn remaining(&self) -> &'a [u8] {
        &self.bytes[self.offset..]
    }
}

pub(crate) fn hashed_features(text: &str, dimension: usize) -> Vec<(usize, f32)> {
    let normalized = normalize_text(text);
    let mut characters = Vec::with_capacity(normalized.chars().count() + 2);
    characters.push('^');
    characters.extend(normalized.chars());
    characters.push('$');
    let mut counts = std::collections::BTreeMap::<usize, f32>::new();
    for size in 3..=5 {
        if characters.len() < size {
            continue;
        }
        for start in 0..=characters.len() - size {
            let mut value = String::from("C:");
            value.extend(characters[start..start + size].iter().copied());
            let dimension_u64 = u64::try_from(dimension).unwrap_or(1);
            let index =
                usize::try_from(fnv1a64(value.as_bytes()) % dimension_u64).unwrap_or_default();
            *counts.entry(index).or_default() += 1.0;
        }
    }
    for token in tokenize(&normalized) {
        let value = format!("T:{token}");
        let dimension_u64 = u64::try_from(dimension).unwrap_or(1);
        let index = usize::try_from(fnv1a64(value.as_bytes()) % dimension_u64).unwrap_or_default();
        *counts.entry(index).or_default() += 1.5;
    }
    let norm = counts
        .values()
        .map(|value| value * value)
        .sum::<f32>()
        .sqrt()
        .max(f32::EPSILON);
    counts
        .into_iter()
        .map(|(index, value)| (index, value / norm))
        .collect()
}

fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for character in text.chars() {
        if character.is_alphanumeric() || matches!(character, '.' | '_' | '-' | '/' | ':' | '@') {
            current.push(character);
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut value = 0xcbf2_9ce4_8422_2325_u64;
    let mut index = 0;
    while index < bytes.len() {
        value ^= u64::from(bytes[index]);
        value = value.wrapping_mul(0x0100_0000_01b3);
        index += 1;
    }
    value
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
    fn built_in_router_loads_and_prefers_expected_devops_families() {
        let router = FamilyRouter::built_in().expect("router");
        let port = router.rank("кто занимает порт 8080", 3);
        assert_eq!(
            port.first().map(|item| item.family.as_str()),
            Some("network.inspect")
        );
        let ssh = router.rank("подключись по ssh к 1.2.3.4", 3);
        assert_eq!(
            ssh.first().map(|item| item.family.as_str()),
            Some("remote.ssh")
        );
        let question = router.rank("why is docker slow", 3);
        assert_eq!(
            question.first().map(|item| item.family.as_str()),
            Some("other")
        );
    }
}
