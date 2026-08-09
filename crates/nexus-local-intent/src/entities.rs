use std::{collections::BTreeSet, net::IpAddr};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum EntityAnchor {
    Integer,
    HostLike,
    Url,
    PathLike,
    Dimensions,
}

impl EntityAnchor {
    #[must_use]
    pub fn from_catalog(value: &str) -> Option<Self> {
        match value {
            "integer" => Some(Self::Integer),
            "host_like" => Some(Self::HostLike),
            "url" => Some(Self::Url),
            "path_like" => Some(Self::PathLike),
            "dimensions" => Some(Self::Dimensions),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TechnicalEntityKind {
    Integer,
    Ipv4,
    Ipv6,
    DottedNumericHost,
    Hostname,
    Url,
    Path,
    FileName,
    Dimensions,
    Duration,
    QuotedLiteral,
    EnvironmentVariable,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct TechnicalEntity {
    pub kind: TechnicalEntityKind,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedIntentInput {
    pub normalized: String,
    pub entities: Vec<TechnicalEntity>,
    pub technical_tokens: BTreeSet<String>,
}

impl ParsedIntentInput {
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let normalized = normalize_text(text);
        let technical_tokens = collect_technical_tokens(&normalized);
        let mut entities = Vec::new();
        collect_quoted_literals(text, &mut entities);
        for raw in normalized.split_whitespace() {
            let token = trim_token(raw);
            if token.is_empty() {
                continue;
            }
            classify_token(token, &mut entities);
        }
        deduplicate_entities(&mut entities);
        Self {
            normalized,
            entities,
            technical_tokens,
        }
    }

    #[must_use]
    pub fn has_strong_anchor(&self) -> bool {
        self.has_anchor(EntityAnchor::Integer)
            || self.has_anchor(EntityAnchor::HostLike)
            || self.has_anchor(EntityAnchor::Url)
            || self.has_anchor(EntityAnchor::Dimensions)
    }

    #[must_use]
    pub fn has_anchor(&self, anchor: EntityAnchor) -> bool {
        match anchor {
            EntityAnchor::Integer => self
                .entities
                .iter()
                .any(|entity| matches!(entity.kind, TechnicalEntityKind::Integer)),
            EntityAnchor::HostLike => self.entities.iter().any(|entity| {
                matches!(
                    entity.kind,
                    TechnicalEntityKind::Ipv4
                        | TechnicalEntityKind::Ipv6
                        | TechnicalEntityKind::DottedNumericHost
                        | TechnicalEntityKind::Hostname
                )
            }),
            EntityAnchor::Url => self
                .entities
                .iter()
                .any(|entity| matches!(entity.kind, TechnicalEntityKind::Url)),
            EntityAnchor::PathLike => self.entities.iter().any(|entity| {
                matches!(
                    entity.kind,
                    TechnicalEntityKind::Path | TechnicalEntityKind::FileName
                )
            }),
            EntityAnchor::Dimensions => self
                .entities
                .iter()
                .any(|entity| matches!(entity.kind, TechnicalEntityKind::Dimensions)),
        }
    }

    #[must_use]
    pub fn has_all_anchors(&self, anchors: &[String]) -> bool {
        anchors.iter().all(|value| {
            EntityAnchor::from_catalog(value).is_some_and(|anchor| self.has_anchor(anchor))
        })
    }

    #[must_use]
    pub fn grounded_text(&self, value: &str) -> bool {
        let value = normalize_text(value);
        if value.is_empty() {
            return false;
        }
        self.entities
            .iter()
            .any(|entity| normalize_text(&entity.text) == value)
            || contains_grounded_span(&self.normalized, &value)
    }

    #[must_use]
    pub fn grounded_integer(&self, value: i64) -> bool {
        let needle = value.to_string();
        self.entities
            .iter()
            .any(|entity| entity.kind == TechnicalEntityKind::Integer && entity.text == needle)
    }

    #[must_use]
    pub fn grounded_host(&self, value: &str) -> bool {
        let value = normalize_text(value);
        self.entities.iter().any(|entity| {
            matches!(
                entity.kind,
                TechnicalEntityKind::Ipv4
                    | TechnicalEntityKind::Ipv6
                    | TechnicalEntityKind::DottedNumericHost
                    | TechnicalEntityKind::Hostname
            ) && normalize_text(&entity.text) == value
        })
    }
}

fn contains_grounded_span(text: &str, value: &str) -> bool {
    text.match_indices(value).any(|(start, matched)| {
        let before = text[..start].chars().next_back();
        let end = start + matched.len();
        let after = text[end..].chars().next();
        before.is_none_or(|character| !grounding_continuation(character))
            && after.is_none_or(|character| !grounding_continuation(character))
    })
}

fn grounding_continuation(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '-' | '.' | '/' | '\\' | ':' | '@')
}

#[must_use]
pub fn normalize_text(text: &str) -> String {
    text.nfkc()
        .collect::<String>()
        .to_lowercase()
        .trim()
        .to_owned()
}

fn classify_token(token: &str, entities: &mut Vec<TechnicalEntity>) {
    if token.starts_with("http://") || token.starts_with("https://") {
        entities.push(TechnicalEntity {
            kind: TechnicalEntityKind::Url,
            text: token.to_owned(),
        });
        return;
    }
    if let Ok(address) = token
        .trim_matches(|character| matches!(character, '[' | ']'))
        .parse::<IpAddr>()
    {
        entities.push(TechnicalEntity {
            kind: match address {
                IpAddr::V4(_) => TechnicalEntityKind::Ipv4,
                IpAddr::V6(_) => TechnicalEntityKind::Ipv6,
            },
            text: token
                .trim_matches(|character| matches!(character, '[' | ']'))
                .to_owned(),
        });
        return;
    }
    if valid_dimensions(token) {
        entities.push(TechnicalEntity {
            kind: TechnicalEntityKind::Dimensions,
            text: token.to_owned(),
        });
        return;
    }
    if token.starts_with('$') && token.len() > 1 {
        entities.push(TechnicalEntity {
            kind: TechnicalEntityKind::EnvironmentVariable,
            text: token.to_owned(),
        });
        return;
    }
    if let Ok(value) = token.parse::<i64>() {
        entities.push(TechnicalEntity {
            kind: TechnicalEntityKind::Integer,
            text: value.to_string(),
        });
        return;
    }
    if dotted_numeric_host(token) {
        entities.push(TechnicalEntity {
            kind: TechnicalEntityKind::DottedNumericHost,
            text: token.to_owned(),
        });
        return;
    }
    if looks_like_path(token) {
        entities.push(TechnicalEntity {
            kind: if token.contains('/') || token.starts_with('.') || token.starts_with('~') {
                TechnicalEntityKind::Path
            } else {
                TechnicalEntityKind::FileName
            },
            text: token.to_owned(),
        });
        return;
    }
    if looks_like_hostname(token) {
        entities.push(TechnicalEntity {
            kind: TechnicalEntityKind::Hostname,
            text: token.to_owned(),
        });
        return;
    }
    if looks_like_duration(token) {
        entities.push(TechnicalEntity {
            kind: TechnicalEntityKind::Duration,
            text: token.to_owned(),
        });
    }
}

fn collect_technical_tokens(text: &str) -> BTreeSet<String> {
    const TOKENS: &[&str] = &[
        "docker",
        "podman",
        "git",
        "ssh",
        "scp",
        "ping",
        "dns",
        "dig",
        "traceroute",
        "tracert",
        "kubectl",
        "kubernetes",
        "k8s",
        "systemd",
        "journalctl",
        "launchctl",
        "nginx",
        "postgres",
        "postgresql",
        "mysql",
        "redis",
        "cargo",
        "npm",
        "pnpm",
        "yarn",
        "python",
        "python3",
        "pip",
        "ffmpeg",
        "ffprobe",
        "magick",
        "imagemagick",
        "pandoc",
        "curl",
        "wget",
        "lsof",
        "netstat",
        "json",
        "http",
        "https",
        "tcp",
        "udp",
    ];
    let words = text
        .split(|character: char| {
            !(character.is_alphanumeric() || matches!(character, '_' | '-' | '.'))
        })
        .filter(|word| !word.is_empty())
        .collect::<BTreeSet<_>>();
    TOKENS
        .iter()
        .filter(|token| words.contains(*token))
        .map(|token| (*token).to_owned())
        .collect()
}

fn trim_token(value: &str) -> &str {
    value.trim_matches(|character: char| {
        matches!(
            character,
            ',' | ';' | '!' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\''
        )
    })
}

fn collect_quoted_literals(text: &str, entities: &mut Vec<TechnicalEntity>) {
    for quote in ['\'', '"'] {
        let mut start = None;
        for (index, character) in text.char_indices() {
            if character != quote {
                continue;
            }
            if let Some(open) = start.take() {
                if index > open + quote.len_utf8() {
                    entities.push(TechnicalEntity {
                        kind: TechnicalEntityKind::QuotedLiteral,
                        text: text[open + quote.len_utf8()..index].to_owned(),
                    });
                }
            } else {
                start = Some(index);
            }
        }
    }
}

fn dotted_numeric_host(value: &str) -> bool {
    value.contains('.')
        && value.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 3
                && part.chars().all(|character| character.is_ascii_digit())
        })
}

fn looks_like_hostname(value: &str) -> bool {
    if value == "localhost" {
        return true;
    }
    if !value.is_ascii() || value.len() > 253 || value.contains('/') {
        return false;
    }
    let contains_hostname_signal = value.contains('.')
        || value.contains('-')
        || value.chars().any(|character| character.is_ascii_digit());
    contains_hostname_signal
        && value.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '-')
        })
        && !common_file_extension(value)
}

fn looks_like_path(value: &str) -> bool {
    value.starts_with("./")
        || value.starts_with("../")
        || value.starts_with("~/")
        || value.starts_with('/')
        || value.contains('/')
        || common_file_extension(value)
}

fn common_file_extension(value: &str) -> bool {
    const EXTENSIONS: &[&str] = &[
        "rs", "go", "ex", "exs", "dart", "toml", "yaml", "yml", "json", "xml", "csv", "log", "txt",
        "md", "markdown", "html", "htm", "docx", "pdf", "zip", "tar", "gz", "mov", "mp4", "mkv",
        "avi", "webm", "mp3", "wav", "flac", "png", "jpg", "jpeg", "webp", "gif", "svg", "py",
        "js", "ts", "tsx", "jsx", "sh", "zsh", "bash", "conf", "ini",
    ];
    value.rsplit_once('.').is_some_and(|(_, extension)| {
        EXTENSIONS
            .iter()
            .any(|candidate| extension.eq_ignore_ascii_case(candidate))
    })
}

fn valid_dimensions(value: &str) -> bool {
    let Some((width, height)) = value.split_once('x').or_else(|| value.split_once('X')) else {
        return false;
    };
    let Ok(width) = width.parse::<u32>() else {
        return false;
    };
    let Ok(height) = height.parse::<u32>() else {
        return false;
    };
    (1..=32_768).contains(&width) && (1..=32_768).contains(&height)
}

fn looks_like_duration(value: &str) -> bool {
    let split = value.find(|character: char| !character.is_ascii_digit());
    let Some(split) = split else {
        return false;
    };
    let (number, unit) = value.split_at(split);
    !number.is_empty()
        && number.chars().all(|character| character.is_ascii_digit())
        && matches!(unit, "ms" | "s" | "m" | "h" | "d")
}

fn deduplicate_entities(entities: &mut Vec<TechnicalEntity>) {
    let mut seen = BTreeSet::new();
    entities.retain(|entity| seen.insert(entity.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_port_number_is_not_a_host() {
        let parsed = ParsedIntentInput::parse("кто занимает порт 8080");
        assert!(parsed.has_anchor(EntityAnchor::Integer));
        assert!(!parsed.has_anchor(EntityAnchor::HostLike));
    }

    #[test]
    fn dotted_numeric_and_real_ip_are_host_like() {
        assert!(ParsedIntentInput::parse("пропингуй 8.8.8").has_anchor(EntityAnchor::HostLike));
        assert!(
            ParsedIntentInput::parse("ping address 8.8.8.8").has_anchor(EntityAnchor::HostLike)
        );
    }

    #[test]
    fn grounding_requires_a_real_span_not_an_identifier_substring() {
        let parsed = ParsedIntentInput::parse("show docker logs for api-server in production");
        assert!(parsed.grounded_text("api-server"));
        assert!(!parsed.grounded_text("api"));
        assert!(!parsed.grounded_text("prod"));
        assert!(parsed.grounded_text("production"));
    }

    #[test]
    fn paths_urls_dimensions_and_tokens_are_language_neutral() {
        let parsed = ParsedIntentInput::parse(
            "resize ./logo.png to 512x512 then fetch https://example.com with docker",
        );
        assert!(parsed.has_anchor(EntityAnchor::PathLike));
        assert!(parsed.has_anchor(EntityAnchor::Dimensions));
        assert!(parsed.has_anchor(EntityAnchor::Url));
        assert!(parsed.technical_tokens.contains("docker"));
    }
}
