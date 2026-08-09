use nexus_domain::ByteRange;
use regex::Regex;
use std::sync::OnceLock;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OutputTargetKind {
    Uri(String),
    Path {
        path: String,
        line: Option<u32>,
        column: Option<u32>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutputTargetCandidate {
    pub range: ByteRange,
    pub raw: String,
    pub kind: OutputTargetKind,
    pub exact: bool,
}

#[must_use]
pub fn exact_uri_target(text: &str, uri: &str, offset: usize) -> Option<OutputTargetCandidate> {
    let uri = normalize_uri(uri)?;
    Some(OutputTargetCandidate {
        range: ByteRange::new(offset, offset.saturating_add(text.len())),
        raw: text.to_owned(),
        kind: OutputTargetKind::Uri(uri),
        exact: true,
    })
}

#[must_use]
pub fn extract_output_targets(text: &str) -> Vec<OutputTargetCandidate> {
    let mut targets = url_targets(text);
    let paths = path_targets(text)
        .into_iter()
        .filter(|candidate| {
            !targets
                .iter()
                .any(|existing| ranges_overlap(existing.range, candidate.range))
        })
        .collect::<Vec<_>>();
    targets.extend(paths);
    targets.sort_by_key(|target| (target.range.start, target.range.end));
    targets.dedup_by(|left, right| left.range == right.range && left.kind == right.kind);
    targets
}

#[must_use]
pub fn uri_scheme_allowed(uri: &str) -> bool {
    let Some((scheme, _)) = uri.split_once(':') else {
        return false;
    };
    matches!(
        scheme.to_ascii_lowercase().as_str(),
        "https" | "http" | "mailto"
    )
}

fn normalize_uri(uri: &str) -> Option<String> {
    let trimmed = uri.trim();
    if trimmed.is_empty()
        || trimmed.len() > 2_048
        || trimmed.chars().any(char::is_control)
        || !uri_scheme_allowed(trimmed)
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn url_targets(text: &str) -> Vec<OutputTargetCandidate> {
    static URL: OnceLock<Regex> = OnceLock::new();
    let regex = URL.get_or_init(|| {
        Regex::new(r#"(?i)\b(?:https?://|mailto:)[^\s<>\"']+"#).expect("valid URL recognizer")
    });
    regex
        .find_iter(text)
        .filter_map(|matched| {
            let raw = trim_trailing_punctuation(matched.as_str());
            let uri = normalize_uri(raw)?;
            let end = matched.start().saturating_add(raw.len());
            Some(OutputTargetCandidate {
                range: ByteRange::new(matched.start(), end),
                raw: raw.to_owned(),
                kind: OutputTargetKind::Uri(uri),
                exact: false,
            })
        })
        .collect()
}

fn path_targets(text: &str) -> Vec<OutputTargetCandidate> {
    static LOCATION: OnceLock<Regex> = OnceLock::new();
    let regex = LOCATION.get_or_init(|| {
        Regex::new(
            r"(?x)
            (?P<path>
                (?:~?/|\.{1,2}/|/)?
                [A-Za-z0-9_@+.,()\-]+(?:/[A-Za-z0-9_@+.,()\-]+)*
                (?:\.[A-Za-z0-9_+\-]{1,16})
            )
            (?::(?P<line>[1-9][0-9]{0,8}))?
            (?::(?P<column>[1-9][0-9]{0,8}))?
            ",
        )
        .expect("valid path recognizer")
    });
    regex
        .captures_iter(text)
        .filter_map(|captures| {
            let matched = captures.get(0)?;
            let path = captures.name("path")?.as_str();
            if path.contains("://") || path.starts_with('.') && !path.contains('/') {
                return None;
            }
            let line = captures
                .name("line")
                .and_then(|value| value.as_str().parse::<u32>().ok());
            let column = captures
                .name("column")
                .and_then(|value| value.as_str().parse::<u32>().ok());
            Some(OutputTargetCandidate {
                range: ByteRange::new(matched.start(), matched.end()),
                raw: matched.as_str().to_owned(),
                kind: OutputTargetKind::Path {
                    path: path.to_owned(),
                    line,
                    column,
                },
                exact: false,
            })
        })
        .collect()
}

fn trim_trailing_punctuation(value: &str) -> &str {
    let mut end = value.len();
    while let Some(ch) = value[..end].chars().next_back() {
        let trailing_punctuation = matches!(ch, '.' | ',' | ';' | ':' | '!' | '?');
        let unbalanced_closing =
            matches!(ch, ')' | ']' | '}') && closing_is_unbalanced(&value[..end], ch);
        if trailing_punctuation || unbalanced_closing {
            end = end.saturating_sub(ch.len_utf8());
        } else {
            break;
        }
    }
    &value[..end]
}

fn closing_is_unbalanced(value: &str, closing: char) -> bool {
    let opening = match closing {
        ')' => '(',
        ']' => '[',
        '}' => '{',
        _ => return false,
    };
    value.chars().filter(|ch| *ch == closing).count()
        > value.chars().filter(|ch| *ch == opening).count()
}

fn ranges_overlap(left: ByteRange, right: ByteRange) -> bool {
    left.start < right.end && right.start < left.end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_url_and_source_location() {
        let targets = extract_output_targets("see https://example.com/a and src/main.rs:42:7");
        assert_eq!(targets.len(), 2);
        assert!(matches!(targets[0].kind, OutputTargetKind::Uri(_)));
        assert!(matches!(
            targets[1].kind,
            OutputTargetKind::Path {
                line: Some(42),
                column: Some(7),
                ..
            }
        ));
    }

    #[test]
    fn unsupported_exact_scheme_is_not_activatable() {
        assert!(exact_uri_target("click", "javascript:alert(1)", 0).is_none());
    }

    #[test]
    fn trims_sentence_punctuation_from_urls() {
        let targets = extract_output_targets("Open https://example.com/test.");
        assert_eq!(targets[0].raw, "https://example.com/test");
    }
}
