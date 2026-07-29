use nexus_domain::ByteRange;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyntaxKind {
    Command,
    AliasOrFunction,
    Option,
    Argument,
    String,
    Escape,
    Variable,
    Operator,
    Pipe,
    Redirection,
    CommandSubstitution,
    Comment,
    Glob,
    ParseError,
    ExistingPath,
    GitRef,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SyntaxSpan {
    pub range: ByteRange,
    pub kind: SyntaxKind,
    pub confidence: u8,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct SyntaxAnalysis {
    pub spans: Vec<SyntaxSpan>,
    pub incomplete: bool,
    pub diagnostics: Vec<String>,
}

#[must_use]
pub fn analyze_shell(buffer: &str) -> SyntaxAnalysis {
    let mut result = SyntaxAnalysis::default();
    let mut token_start = None;
    let mut quote = None;
    let mut escaped = false;
    let mut command_position = true;
    let bytes = buffer.as_bytes();
    let mut index = 0;

    while index < bytes.len() {
        let ch = buffer[index..].chars().next().unwrap_or('\0');
        let ch_len = ch.len_utf8();
        if escaped {
            result.spans.push(SyntaxSpan {
                range: ByteRange::new(index.saturating_sub(1), index + ch_len),
                kind: SyntaxKind::Escape,
                confidence: 100,
            });
            escaped = false;
            token_start.get_or_insert(index.saturating_sub(1));
            index += ch_len;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escaped = true;
            token_start.get_or_insert(index);
            index += ch_len;
            continue;
        }
        if let Some(active_quote) = quote {
            if ch == active_quote {
                let start = token_start.unwrap_or(index);
                result.spans.push(SyntaxSpan {
                    range: ByteRange::new(start, index + ch_len),
                    kind: SyntaxKind::String,
                    confidence: 100,
                });
                token_start = None;
                quote = None;
            } else {
                token_start.get_or_insert(index);
                if ch == '$' && active_quote == '"' {
                    let end = variable_end(buffer, index);
                    result.spans.push(SyntaxSpan {
                        range: ByteRange::new(index, end),
                        kind: SyntaxKind::Variable,
                        confidence: 95,
                    });
                }
            }
            index += ch_len;
            continue;
        }
        if matches!(ch, '\'' | '"') {
            flush_token(
                buffer,
                token_start.take(),
                index,
                command_position,
                &mut result,
            );
            quote = Some(ch);
            token_start = Some(index);
            index += ch_len;
            continue;
        }
        if ch == '#' && token_start.is_none() {
            result.spans.push(SyntaxSpan {
                range: ByteRange::new(index, buffer.len()),
                kind: SyntaxKind::Comment,
                confidence: 100,
            });
            break;
        }
        if ch.is_whitespace() {
            let was_command = flush_token(
                buffer,
                token_start.take(),
                index,
                command_position,
                &mut result,
            );
            if was_command {
                command_position = false;
            }
            index += ch_len;
            continue;
        }
        if let Some((kind, consumed)) = operator_at(&buffer[index..]) {
            let was_command = flush_token(
                buffer,
                token_start.take(),
                index,
                command_position,
                &mut result,
            );
            if was_command {
                command_position = false;
            }
            result.spans.push(SyntaxSpan {
                range: ByteRange::new(index, index + consumed),
                kind,
                confidence: 100,
            });
            if matches!(kind, SyntaxKind::Pipe | SyntaxKind::Operator) {
                command_position = true;
            }
            index += consumed;
            continue;
        }
        if ch == '$' {
            token_start.get_or_insert(index);
            let end = if buffer[index..].starts_with("$(") {
                find_balanced_command_substitution(buffer, index).unwrap_or(buffer.len())
            } else {
                variable_end(buffer, index)
            };
            result.spans.push(SyntaxSpan {
                range: ByteRange::new(index, end),
                kind: if buffer[index..].starts_with("$(") {
                    SyntaxKind::CommandSubstitution
                } else {
                    SyntaxKind::Variable
                },
                confidence: 90,
            });
            index = end.max(index + ch_len);
            continue;
        }
        token_start.get_or_insert(index);
        index += ch_len;
    }

    flush_token(
        buffer,
        token_start,
        buffer.len(),
        command_position,
        &mut result,
    );
    if quote.is_some() || escaped {
        result.incomplete = true;
    }
    let unmatched = unmatched_grouping(buffer);
    if unmatched != 0 {
        result.incomplete = true;
    }
    result
}

fn flush_token(
    buffer: &str,
    start: Option<usize>,
    end: usize,
    command_position: bool,
    result: &mut SyntaxAnalysis,
) -> bool {
    let Some(start) = start else {
        return false;
    };
    if start >= end {
        return false;
    }
    let token = &buffer[start..end];
    let kind = if command_position {
        SyntaxKind::Command
    } else if token.starts_with('-') && token != "-" {
        SyntaxKind::Option
    } else if contains_unescaped_glob(token) {
        SyntaxKind::Glob
    } else {
        SyntaxKind::Argument
    };
    result.spans.push(SyntaxSpan {
        range: ByteRange::new(start, end),
        kind,
        confidence: if command_position { 90 } else { 100 },
    });
    command_position
}

fn operator_at(value: &str) -> Option<(SyntaxKind, usize)> {
    for (operator, kind) in [
        ("2>>", SyntaxKind::Redirection),
        ("2>", SyntaxKind::Redirection),
        (">>", SyntaxKind::Redirection),
        ("<<", SyntaxKind::Redirection),
        ("&&", SyntaxKind::Operator),
        ("||", SyntaxKind::Operator),
        ("|", SyntaxKind::Pipe),
        (";", SyntaxKind::Operator),
        ("&", SyntaxKind::Operator),
        (">", SyntaxKind::Redirection),
        ("<", SyntaxKind::Redirection),
    ] {
        if value.starts_with(operator) {
            return Some((kind, operator.len()));
        }
    }
    None
}

fn variable_end(buffer: &str, start: usize) -> usize {
    let bytes = buffer.as_bytes();
    if bytes.get(start + 1) == Some(&b'{') {
        return buffer[start + 2..]
            .find('}')
            .map_or(buffer.len(), |offset| start + 3 + offset);
    }
    let mut end = start + 1;
    while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
        end += 1;
    }
    end.max(start + 1)
}

fn find_balanced_command_substitution(buffer: &str, start: usize) -> Option<usize> {
    let mut depth = 0_usize;
    let mut escaped = false;
    for (offset, ch) in buffer[start..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(start + offset + 1);
            }
        }
    }
    None
}

fn contains_unescaped_glob(token: &str) -> bool {
    let mut escaped = false;
    token.chars().any(|ch| {
        if escaped {
            escaped = false;
            return false;
        }
        if ch == '\\' {
            escaped = true;
            return false;
        }
        matches!(ch, '*' | '?' | '[' | ']')
    })
}

fn unmatched_grouping(buffer: &str) -> i32 {
    let mut balance = 0_i32;
    let mut quote = None;
    let mut escaped = false;
    for ch in buffer.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escaped = true;
            continue;
        }
        if matches!(ch, '\'' | '"') {
            quote = if quote == Some(ch) {
                None
            } else if quote.is_none() {
                Some(ch)
            } else {
                quote
            };
            continue;
        }
        if quote.is_none() {
            match ch {
                '(' | '{' => balance += 1,
                ')' | '}' => balance -= 1,
                _ => {}
            }
        }
    }
    balance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_command_options_and_pipe() {
        let analysis = analyze_shell("git status --short | grep rs");
        assert!(
            analysis
                .spans
                .iter()
                .any(|span| span.kind == SyntaxKind::Command)
        );
        assert!(
            analysis
                .spans
                .iter()
                .any(|span| span.kind == SyntaxKind::Option)
        );
        assert!(
            analysis
                .spans
                .iter()
                .any(|span| span.kind == SyntaxKind::Pipe)
        );
    }

    #[test]
    fn incomplete_quote_is_not_a_hard_error() {
        let analysis = analyze_shell("echo 'unfinished");
        assert!(analysis.incomplete);
        assert!(analysis.diagnostics.is_empty());
    }
}
