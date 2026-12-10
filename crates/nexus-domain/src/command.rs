use crate::CommandSource;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Maximum UTF-8 payload accepted by one native-editor submission.
pub const MAX_COMMAND_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandWarning {
    UnclosedSingleQuote,
    UnclosedDoubleQuote,
    UnbalancedParenthesis,
    UnbalancedBrace,
    TrailingBackslash,
}

impl CommandWarning {
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::UnclosedSingleQuote => "unclosed single quote",
            Self::UnclosedDoubleQuote => "unclosed double quote",
            Self::UnbalancedParenthesis => "unbalanced parenthesis",
            Self::UnbalancedBrace => "unbalanced brace",
            Self::TrailingBackslash => "trailing backslash",
        }
    }
}

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum CommandRejection {
    #[error("command is empty")]
    Empty,
    #[error("command contains a NUL byte at offset {offset}")]
    NulByte { offset: usize },
    #[error("command is {actual} bytes, the limit is {limit} bytes")]
    TooLarge { actual: usize, limit: usize },
}

/// A normalized command is the only value allowed into the submit pipeline.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreparedCommand {
    text: String,
    source: CommandSource,
    warnings: Vec<CommandWarning>,
}

impl PreparedCommand {
    pub fn prepare(raw: &str, source: CommandSource) -> Result<Self, CommandRejection> {
        if let Some(offset) = raw.bytes().position(|byte| byte == 0) {
            return Err(CommandRejection::NulByte { offset });
        }
        if raw.len() > MAX_COMMAND_BYTES {
            return Err(CommandRejection::TooLarge {
                actual: raw.len(),
                limit: MAX_COMMAND_BYTES,
            });
        }

        let text = normalize_newlines(raw);
        if text.trim().is_empty() {
            return Err(CommandRejection::Empty);
        }
        let warnings = scan_warnings(&text);
        Ok(Self {
            text,
            source,
            warnings,
        })
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub const fn source(&self) -> CommandSource {
        self.source
    }

    #[must_use]
    pub fn warnings(&self) -> &[CommandWarning] {
        &self.warnings
    }

    #[must_use]
    pub fn is_multiline(&self) -> bool {
        self.text.contains('\n')
    }
}

fn normalize_newlines(raw: &str) -> String {
    let mut text = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            text.push('\n');
        } else {
            text.push(character);
        }
    }
    while text.ends_with('\n') {
        text.pop();
    }
    text
}

/// Conservative syntax scan. Warnings are attached to the block but never
/// prevent execution because the real shell remains authoritative.
fn scan_warnings(text: &str) -> Vec<CommandWarning> {
    let mut warnings = Vec::new();
    let mut single_quote = false;
    let mut double_quote = false;
    let mut parenthesis_balance = 0_i32;
    let mut brace_balance = 0_i32;
    let mut escaped = false;

    for character in text.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '\\' if !single_quote => escaped = true,
            '\'' if !double_quote => single_quote = !single_quote,
            '"' if !single_quote => double_quote = !double_quote,
            '(' if !single_quote && !double_quote => parenthesis_balance += 1,
            ')' if !single_quote && !double_quote => parenthesis_balance -= 1,
            '{' if !single_quote && !double_quote => brace_balance += 1,
            '}' if !single_quote && !double_quote => brace_balance -= 1,
            _ => {}
        }
    }

    if single_quote {
        warnings.push(CommandWarning::UnclosedSingleQuote);
    }
    if double_quote {
        warnings.push(CommandWarning::UnclosedDoubleQuote);
    }
    if parenthesis_balance != 0 {
        warnings.push(CommandWarning::UnbalancedParenthesis);
    }
    if brace_balance != 0 {
        warnings.push(CommandWarning::UnbalancedBrace);
    }
    // On Windows a trailing backslash is a path separator (`cd folder\`), not a line
    // continuation. The shell remains authoritative, so suppress the advisory there.
    #[cfg(not(windows))]
    if escaped {
        warnings.push(CommandWarning::TrailingBackslash);
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_path_trailing_backslash_is_not_a_warning() {
        let command =
            PreparedCommand::prepare("cd terminal_warp2\\", CommandSource::Typed).unwrap();
        assert!(command.warnings().is_empty());
    }

    #[cfg(not(windows))]
    #[test]
    fn posix_trailing_backslash_stays_an_advisory_warning() {
        let command = PreparedCommand::prepare("echo value\\", CommandSource::Typed).unwrap();
        assert_eq!(command.warnings(), &[CommandWarning::TrailingBackslash]);
    }

    #[test]
    fn normalizes_crlf_and_trailing_newlines() {
        let command =
            PreparedCommand::prepare("echo one\r\necho two\r\n", CommandSource::Paste).unwrap();
        assert_eq!(command.text(), "echo one\necho two");
        assert!(command.is_multiline());
    }

    #[test]
    fn rejects_nul_empty_and_oversized_input() {
        assert_eq!(
            PreparedCommand::prepare("a\0b", CommandSource::Typed),
            Err(CommandRejection::NulByte { offset: 1 })
        );
        assert_eq!(
            PreparedCommand::prepare("  \n", CommandSource::Typed),
            Err(CommandRejection::Empty)
        );
        let oversized = "x".repeat(MAX_COMMAND_BYTES + 1);
        assert!(matches!(
            PreparedCommand::prepare(&oversized, CommandSource::Typed),
            Err(CommandRejection::TooLarge { .. })
        ));
    }

    #[test]
    fn prepared_command_preserves_utf8_payload_byte_for_byte() {
        let raw = "uv run summaries /Users/user/Desktop/Валом/subtitles/ --label=тест-😀";
        let command = PreparedCommand::prepare(raw, CommandSource::Typed).unwrap();
        assert_eq!(command.text(), raw);
        assert_eq!(command.text().as_bytes(), raw.as_bytes());
    }

    #[test]
    fn syntax_warnings_do_not_reject_a_command() {
        let command = PreparedCommand::prepare("echo 'unfinished", CommandSource::Typed).unwrap();
        assert_eq!(command.warnings(), &[CommandWarning::UnclosedSingleQuote]);
    }
}
