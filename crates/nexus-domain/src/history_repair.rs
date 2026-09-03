//! Conservative policy for detecting command-history records that look like two
//! independent commands accidentally concatenated by a line-editor handoff.

use std::collections::{BTreeSet, HashSet};

const MAX_ANALYZED_COMMAND_BYTES: usize = 16 * 1024;
const MIN_OBSERVED_PART_BYTES: usize = 2;
const MIN_UNOBSERVED_REPEAT_BYTES: usize = 4;

/// Return exact command strings that are high-confidence concatenation artifacts.
///
/// The detector intentionally prefers precision over recall. A record is suspicious when:
/// - it can be split at a non-whitespace seam into two commands that also occur independently
///   in the same corpus; or
/// - it is an exact repeated command body (for example `just devjust dev`) and the repeated
///   body is command-like even if the clean half is missing from this particular corpus.
///
/// No fuzzy edit-distance cleanup is attempted: deleting a legitimate shell command is more
/// damaging than leaving an ambiguous artifact for a future pass.
#[must_use]
pub fn likely_concatenated_history_commands<I, S>(commands: I) -> BTreeSet<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut corpus = HashSet::new();
    let mut candidates = Vec::new();
    for command in commands {
        let command = command.as_ref().trim();
        if command.is_empty() {
            continue;
        }
        let owned = command.to_owned();
        corpus.insert(owned.clone());
        candidates.push(owned);
    }

    let mut suspicious = BTreeSet::new();
    for command in candidates {
        if is_likely_concatenated(&command, &corpus) {
            suspicious.insert(command);
        }
    }
    suspicious
}

fn is_likely_concatenated(command: &str, corpus: &HashSet<String>) -> bool {
    if command.contains('\n')
        || !command.chars().any(char::is_whitespace)
        || command.len() < MIN_OBSERVED_PART_BYTES.saturating_mul(2)
        || command.len() > MAX_ANALYZED_COMMAND_BYTES
    {
        return false;
    }

    for split in command.char_indices().map(|(index, _)| index).skip(1) {
        let Some(left_last) = command[..split].chars().next_back() else {
            continue;
        };
        let Some(right_first) = command[split..].chars().next() else {
            continue;
        };
        // Native-composer gluing appends one line buffer directly to the other. A visible
        // whitespace separator is ordinary shell syntax and is deliberately not treated as
        // evidence of concatenation.
        if left_last.is_whitespace() || right_first.is_whitespace() {
            continue;
        }

        let left = command[..split].trim();
        let right = command[split..].trim();
        if left.len() < MIN_OBSERVED_PART_BYTES || right.len() < MIN_OBSERVED_PART_BYTES {
            continue;
        }
        if corpus.contains(left) && corpus.contains(right) {
            return true;
        }
        if left == right
            && left.len() >= MIN_UNOBSERVED_REPEAT_BYTES
            && left.chars().any(char::is_whitespace)
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_repeated_native_submission_glue() {
        let suspicious =
            likely_concatenated_history_commands(["just dev", "just devjust dev", "cargo test"]);
        assert!(suspicious.contains("just devjust dev"));
        assert!(!suspicious.contains("just dev"));
    }

    #[test]
    fn catches_two_different_observed_commands_at_the_seam() {
        let suspicious =
            likely_concatenated_history_commands(["git status", "ls -la", "git statusls -la"]);
        assert!(suspicious.contains("git statusls -la"));
    }

    #[test]
    fn does_not_split_normal_shell_words_on_whitespace() {
        let suspicious = likely_concatenated_history_commands(["echo", "hello", "echo hello"]);
        assert!(suspicious.is_empty());
    }

    #[test]
    fn does_not_delete_single_token_word_composed_of_observed_parts() {
        let suspicious = likely_concatenated_history_commands(["git", "hub", "github"]);
        assert!(suspicious.is_empty());
    }

    #[test]
    fn exact_repeat_fallback_requires_a_command_like_body() {
        let suspicious = likely_concatenated_history_commands(["abcabc", "just devjust dev"]);
        assert!(!suspicious.contains("abcabc"));
        assert!(suspicious.contains("just devjust dev"));
    }
}
