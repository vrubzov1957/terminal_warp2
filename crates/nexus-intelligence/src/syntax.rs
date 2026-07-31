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

    #[test]
    fn resolves_nested_commands_after_wrappers_and_pipes() {
        let buffer = "sudo -u root git status | env DEBUG=1 cargo test";
        let values = command_tokens(buffer)
            .into_iter()
            .map(|token| &buffer[token.range.start..token.range.end])
            .collect::<Vec<_>>();
        assert_eq!(values, vec!["sudo", "git", "env", "cargo"]);
    }

    #[test]
    fn dynamic_command_is_neutral_candidate() {
        let tokens = command_tokens("$TOOL --version");
        assert_eq!(tokens[0].state, CommandTokenState::Dynamic);
    }

    #[test]
    fn newline_starts_a_new_command_and_comments_stop_analysis() {
        let buffer = "echo ok\ngti status # ignored; missing";
        let values = command_tokens(buffer)
            .into_iter()
            .map(|token| &buffer[token.range.start..token.range.end])
            .collect::<Vec<_>>();
        assert_eq!(values, vec!["echo", "gti"]);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandTokenState {
    Static,
    Dynamic,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandToken {
    pub range: ByteRange,
    pub state: CommandTokenState,
}

#[must_use]
pub fn command_tokens(buffer: &str) -> Vec<CommandToken> {
    let lexical = command_lexemes(buffer);
    let mut result = Vec::new();
    let mut command_position = true;
    let mut wrapper = None::<&str>;
    let mut skip_wrapper_value = false;

    for lexeme in lexical {
        match lexeme.kind {
            CommandLexemeKind::Control => {
                command_position = true;
                wrapper = None;
                skip_wrapper_value = false;
            }
            CommandLexemeKind::Word if command_position => {
                let text = &buffer[lexeme.range.start..lexeme.range.end];
                if skip_wrapper_value {
                    skip_wrapper_value = false;
                    continue;
                }
                if wrapper.is_some() && text.starts_with('-') && text != "-" {
                    skip_wrapper_value =
                        wrapper.is_some_and(|wrapper| wrapper_option_takes_value(wrapper, text));
                    continue;
                }
                if is_assignment(text) {
                    continue;
                }
                let dynamic = text.starts_with('$')
                    || text.contains("$(")
                    || text.contains('`')
                    || text.starts_with('"') && text.contains('$');
                result.push(CommandToken {
                    range: lexeme.range,
                    state: if dynamic {
                        CommandTokenState::Dynamic
                    } else {
                        CommandTokenState::Static
                    },
                });
                let normalized = trim_shell_quotes(text);
                if is_command_wrapper(normalized) {
                    wrapper = Some(normalized);
                    command_position = true;
                } else {
                    wrapper = None;
                    command_position = false;
                }
            }
            CommandLexemeKind::Word => {}
        }
    }
    result
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CommandLexemeKind {
    Word,
    Control,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CommandLexeme {
    range: ByteRange,
    kind: CommandLexemeKind,
}

fn command_lexemes(buffer: &str) -> Vec<CommandLexeme> {
    let mut result = Vec::new();
    let mut start = None;
    let mut quote = None;
    let mut escaped = false;
    let mut index = 0;
    while index < buffer.len() {
        let ch = buffer[index..].chars().next().unwrap_or_default();
        let width = ch.len_utf8();
        if escaped {
            escaped = false;
            start.get_or_insert(index.saturating_sub(1));
            index += width;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escaped = true;
            start.get_or_insert(index);
            index += width;
            continue;
        }
        if let Some(active) = quote {
            if ch == active {
                quote = None;
            }
            start.get_or_insert(index);
            index += width;
            continue;
        }
        if matches!(ch, '\'' | '"') {
            quote = Some(ch);
            start.get_or_insert(index);
            index += width;
            continue;
        }
        if ch == '#' && start.is_none() {
            break;
        }
        if ch == '\n' {
            push_command_word(&mut result, start.take(), index);
            result.push(CommandLexeme {
                range: ByteRange::new(index, index + width),
                kind: CommandLexemeKind::Control,
            });
            index += width;
            continue;
        }
        if ch.is_whitespace() {
            push_command_word(&mut result, start.take(), index);
            index += width;
            continue;
        }
        if let Some(consumed) = command_control_at(&buffer[index..]) {
            push_command_word(&mut result, start.take(), index);
            result.push(CommandLexeme {
                range: ByteRange::new(index, index + consumed),
                kind: CommandLexemeKind::Control,
            });
            index += consumed;
            continue;
        }
        start.get_or_insert(index);
        index += width;
    }
    push_command_word(&mut result, start, buffer.len());
    result
}

fn push_command_word(result: &mut Vec<CommandLexeme>, start: Option<usize>, end: usize) {
    if let Some(start) = start.filter(|start| *start < end) {
        result.push(CommandLexeme {
            range: ByteRange::new(start, end),
            kind: CommandLexemeKind::Word,
        });
    }
}

fn command_control_at(value: &str) -> Option<usize> {
    ["&&", "||", "|", "&", ";", "(", ")", "{", "}"]
        .into_iter()
        .find(|operator| value.starts_with(operator))
        .map(str::len)
}

fn is_assignment(token: &str) -> bool {
    let token = trim_shell_quotes(token);
    let Some((name, _)) = token.split_once('=') else {
        return false;
    };
    !name.is_empty()
        && name.bytes().enumerate().all(|(index, byte)| {
            byte == b'_' || byte.is_ascii_alphabetic() || index > 0 && byte.is_ascii_digit()
        })
}

fn trim_shell_quotes(value: &str) -> &str {
    value
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
        .or_else(|| {
            value
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
        })
        .unwrap_or(value)
}

fn is_command_wrapper(command: &str) -> bool {
    matches!(
        command,
        "sudo"
            | "doas"
            | "env"
            | "command"
            | "builtin"
            | "exec"
            | "time"
            | "nohup"
            | "nice"
            | "ionice"
    )
}

fn wrapper_option_takes_value(wrapper: &str, option: &str) -> bool {
    match wrapper {
        "sudo" => matches!(
            option,
            "-u" | "-g" | "-h" | "-p" | "-C" | "-T" | "-R" | "-D"
        ),
        "env" => matches!(option, "-u" | "--unset" | "-C" | "--chdir"),
        "nice" => matches!(option, "-n" | "--adjustment"),
        "ionice" => matches!(
            option,
            "-c" | "--class" | "-n" | "--classdata" | "-p" | "--pid"
        ),
        _ => false,
    }
}
