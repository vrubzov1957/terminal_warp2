use nexus_domain::{BlockId, SessionId, TabLineageId};
use nexus_history::{HistoryTransition, HistoryTransitionResult};
use nexus_intelligence::analyze_shell;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
};
use time::OffsetDateTime;

pub const MAX_CONTEXTUAL_HISTORY_EXAMPLES: usize = 25;
pub const MAX_RECENT_BLOCK_CONTEXT: usize = 5;
pub const MAX_PREVIOUS_HISTORY_COMMANDS: usize = 2;
pub const ZERO_STATE_MIN_OBSERVATIONS: u32 = 2;
pub const ZERO_STATE_MIN_PROBABILITY: f32 = 0.25;
pub const PREFIX_MIN_OBSERVATIONS: u32 = 1;
pub const PREFIX_MIN_PROBABILITY: f32 = 0.10;
pub const MAX_RANKED_CONTEXTUAL_CANDIDATES: usize = 5;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum NextCommandSource {
    ContextualHistory,
    PrefixHistory,
    Completion,
    RemoteAi,
    LocalModel,
}

#[derive(Clone, Debug)]
pub struct NextCommandCandidate {
    pub generation: u64,
    pub command: Arc<str>,
    pub source: NextCommandSource,
    pub confidence: f32,
    pub observations: u32,
    pub context_score: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NextCommandSuppressReason {
    Disabled,
    PrivateMode,
    SensitiveCommand,
    NonUserBlock,
    PromptUnavailable,
    DraftBusy,
    SessionChanged,
    Stale,
}

#[derive(Clone, Debug, Default)]
pub enum NextCommandState {
    #[default]
    Idle,
    Pending {
        generation: u64,
        completed_block_id: BlockId,
    },
    Ready(NextCommandCandidate),
    Suppressed {
        generation: u64,
        reason: NextCommandSuppressReason,
    },
}

#[derive(Clone, Debug)]
pub struct RankedContextualCommand {
    pub command: Arc<str>,
    pub observations: u32,
    pub weighted_context_score: i64,
    pub most_recent: OffsetDateTime,
}

#[derive(Clone, Debug)]
pub struct ZeroStatePredictionContext {
    pub generation: u64,
    pub completed_block_id: BlockId,
    pub ranked: Arc<[RankedContextualCommand]>,
    pub transitions: Arc<[HistoryTransition]>,
    pub total_observations: u32,
    pub exact_invocation_examples: usize,
    pub persistent_cache_examples: usize,
}

impl ZeroStatePredictionContext {
    #[must_use]
    pub fn from_history_result(
        completed_block_id: BlockId,
        result: HistoryTransitionResult,
    ) -> Self {
        let total_observations = result
            .transitions
            .iter()
            .filter(|transition| contextual_command_is_safe(&transition.next.command, usize::MAX))
            .map(|transition| transition.observation_weight.max(1))
            .sum::<u32>();
        let ranked = rank_transitions(&result.transitions);
        Self {
            generation: result.request_generation,
            completed_block_id,
            ranked: Arc::from(ranked),
            transitions: Arc::from(result.transitions),
            total_observations,
            exact_invocation_examples: result.exact_invocation_examples,
            persistent_cache_examples: result.persistent_cache_examples,
        }
    }

    #[must_use]
    pub fn candidate_for_prefix(
        &self,
        prefix: &str,
        max_suggestion_bytes: usize,
    ) -> Option<NextCommandCandidate> {
        self.candidate_for_prefix_internal(prefix, max_suggestion_bytes, None)
    }

    #[must_use]
    pub fn candidate_for_prefix_excluding(
        &self,
        prefix: &str,
        max_suggestion_bytes: usize,
        excluded_commands: &HashSet<String>,
    ) -> Option<NextCommandCandidate> {
        self.candidate_for_prefix_internal(prefix, max_suggestion_bytes, Some(excluded_commands))
    }

    fn candidate_for_prefix_internal(
        &self,
        prefix: &str,
        max_suggestion_bytes: usize,
        excluded_commands: Option<&HashSet<String>>,
    ) -> Option<NextCommandCandidate> {
        if prefix.chars().any(char::is_control) {
            return None;
        }
        let matching = self.ranked.iter().filter(|candidate| {
            candidate.command.starts_with(prefix)
                && candidate.command.as_ref() != prefix
                && nexus_domain::collapsed_repeated_command(&candidate.command).is_none()
                && !command_reintroduces_draft(prefix, &candidate.command)
                && contextual_command_fits(&candidate.command, max_suggestion_bytes)
        });
        let total = if prefix.is_empty() {
            self.total_observations
        } else {
            matching
                .clone()
                .map(|candidate| candidate.observations)
                .sum()
        };
        let (minimum_observations, minimum_probability, source) = if prefix.is_empty() {
            (
                ZERO_STATE_MIN_OBSERVATIONS,
                ZERO_STATE_MIN_PROBABILITY,
                NextCommandSource::ContextualHistory,
            )
        } else {
            (
                PREFIX_MIN_OBSERVATIONS,
                PREFIX_MIN_PROBABILITY,
                NextCommandSource::PrefixHistory,
            )
        };
        // Warp validates at most the five most likely local candidates. Preserve that bound even
        // when one of those candidates is rejected by Nexus command/catalog validation.
        let candidate = matching
            .take(MAX_RANKED_CONTEXTUAL_CANDIDATES)
            .filter(|candidate| {
                excluded_commands
                    .is_none_or(|excluded| !excluded.contains(candidate.command.as_ref()))
            })
            .find(|candidate| {
                let confidence = observation_ratio(candidate.observations, total);
                candidate.observations >= minimum_observations && confidence >= minimum_probability
            })?;
        let confidence = observation_ratio(candidate.observations, total);
        Some(NextCommandCandidate {
            generation: self.generation,
            command: Arc::clone(&candidate.command),
            source,
            confidence,
            observations: candidate.observations,
            context_score: candidate.weighted_context_score,
        })
    }
}

// Transition counts can exceed f32's exact integer range, but this value is a bounded
// statistical probability rather than an identity/count. Keep the existing f32 public
// contract and localize the intentional precision loss to this conversion boundary.
#[allow(clippy::cast_precision_loss)]
fn observation_ratio(observations: u32, total: u32) -> f32 {
    if total == 0 {
        0.0
    } else {
        observations as f32 / total as f32
    }
}

#[derive(Clone, Debug)]
pub struct NextCommandFeedback {
    pub predicted_command: Arc<str>,
    pub source: NextCommandSource,
    pub accepted: bool,
    pub actual_command: Option<Arc<str>>,
    pub confidence: f32,
    pub observations: u32,
}

#[derive(Clone, Debug)]
pub struct NextCommandRecentBlock {
    pub command: String,
    pub output_excerpt: String,
    pub output_truncated: bool,
    pub exit_code: Option<i32>,
    pub cwd: Option<PathBuf>,
    pub git_branch: Option<String>,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct NextCommandCompletedBlockContext {
    pub block_id: BlockId,
    pub block_index: usize,
    pub session_id: SessionId,
    pub command: String,
    pub output_excerpt: String,
    pub output_truncated: bool,
    pub exit_code: Option<i32>,
    pub cwd: Option<PathBuf>,
    pub shell: String,
    pub git_branch: Option<String>,
    pub started_at: OffsetDateTime,
    pub completed_at: OffsetDateTime,
    pub os: String,
    pub host_context: Option<String>,
    pub remote: bool,
}

#[derive(Clone, Debug)]
pub struct NextCommandSystemContext {
    pub os: String,
    pub distribution: Option<String>,
    pub shell_name: String,
    pub shell_version: Option<String>,
    pub remote: bool,
}

#[derive(Clone, Debug)]
pub struct NextCommandRemotePreview {
    pub generation: u64,
    pub session_id: SessionId,
    pub tab_lineage_id: TabLineageId,
    pub prefix: String,
    pub recent_blocks: Vec<NextCommandRecentBlock>,
    pub rejected_suggestions: Vec<String>,
    pub history_context: Vec<HistoryTransition>,
    pub system_context: NextCommandSystemContext,
    pub block_context: NextCommandCompletedBlockContext,
    pub previous_feedback: Option<NextCommandFeedback>,
}

#[derive(Clone, Debug)]
struct CandidateAccumulator {
    command: Arc<str>,
    observations: u32,
    weighted_context_score: i64,
    most_recent: OffsetDateTime,
}

fn rank_transitions(transitions: &[HistoryTransition]) -> Vec<RankedContextualCommand> {
    let mut accumulated = HashMap::<String, CandidateAccumulator>::new();
    for transition in transitions {
        let command = transition.next.command.trim();
        if !contextual_command_is_safe(command, usize::MAX) {
            continue;
        }
        let weight = transition.observation_weight.max(1);
        let weighted_context = i64::from(weight)
            .saturating_mul(i64::from(transition.context_score.max(0)).saturating_add(100));
        let entry = accumulated
            .entry(command.to_owned())
            .or_insert_with(|| CandidateAccumulator {
                command: Arc::from(command),
                observations: 0,
                weighted_context_score: 0,
                most_recent: transition.next.started_at,
            });
        entry.observations = entry.observations.saturating_add(weight);
        entry.weighted_context_score = entry
            .weighted_context_score
            .saturating_add(weighted_context);
        entry.most_recent = entry.most_recent.max(transition.next.started_at);
    }
    let mut ranked = accumulated
        .into_values()
        .map(|candidate| RankedContextualCommand {
            command: candidate.command,
            observations: candidate.observations,
            weighted_context_score: candidate.weighted_context_score,
            most_recent: candidate.most_recent,
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|left, right| {
        right
            .weighted_context_score
            .cmp(&left.weighted_context_score)
            .then_with(|| right.observations.cmp(&left.observations))
            .then_with(|| right.most_recent.cmp(&left.most_recent))
            .then_with(|| left.command.cmp(&right.command))
    });
    ranked
}

fn contextual_command_fits(command: &str, max_suggestion_bytes: usize) -> bool {
    !command.is_empty()
        && command.len() <= max_suggestion_bytes
        && !command.chars().any(char::is_control)
}

/// True when `command` continues `prefix` by repeating the whole draft instead of extending it.
///
/// Two corrupted shapes have been observed in history: the glued `sleep 20sleep 20` and the
/// whitespace-separated `sleep 20 sleep 20`. Both come from an earlier acceptance path applying a
/// full-line candidate on top of an unchanged draft. A legitimate continuation that merely repeats
/// a word (`brew upgrade --formula` after `brew upgrade`) is not rejected: the suffix must equal
/// the whole trimmed draft, or the glued suffix must start with it.
#[must_use]
pub fn command_reintroduces_draft(prefix: &str, command: &str) -> bool {
    let Some(suffix) = command.strip_prefix(prefix) else {
        return true;
    };
    if suffix.is_empty() {
        return true;
    }
    let draft = prefix.trim();
    if draft.is_empty() {
        return false;
    }
    if suffix.trim() == draft {
        return true;
    }
    !suffix.starts_with(char::is_whitespace) && suffix.trim_start().starts_with(draft)
}

#[must_use]
pub fn contextual_command_is_safe(command: &str, max_suggestion_bytes: usize) -> bool {
    let command = command.trim();
    if command.is_empty()
        || command.len() > max_suggestion_bytes
        || command.contains('\n')
        || command.contains('\r')
        || command.chars().any(char::is_control)
    {
        return false;
    }
    !analyze_shell(command).incomplete
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_domain::{BlockId, CommandSource};
    use nexus_history::{HistoryTransition, HistoryTransitionEntry, HistoryTransitionResult};

    fn entry(command: &str, seconds: i64) -> HistoryTransitionEntry {
        HistoryTransitionEntry {
            command: command.to_owned(),
            normalized_command: command.to_lowercase(),
            shell_family: "zsh".to_owned(),
            session_id: Some(SessionId::new()),
            tab_lineage_id: Some(TabLineageId::new()),
            block_id: Some(BlockId::new()),
            source: CommandSource::Typed,
            cwd: Some(PathBuf::from("/repo")),
            git_root: Some(PathBuf::from("/repo")),
            git_branch: Some("main".to_owned()),
            project_workspace_id: None,
            session_template_id: None,
            remote_context: false,
            started_at: OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(seconds),
            exit_code: Some(0),
            repeated_count: 1,
        }
    }

    fn transition(next: &str, score: i32, weight: u32, seconds: i64) -> HistoryTransition {
        HistoryTransition {
            previous: Vec::new(),
            anchor: entry("cargo check", seconds.saturating_sub(1)),
            next: entry(next, seconds),
            context_score: score,
            observation_weight: weight,
        }
    }

    #[test]
    fn duplicated_draft_is_never_a_continuation() {
        assert!(command_reintroduces_draft("sleep 20", "sleep 20sleep 20"));
        assert!(command_reintroduces_draft("sleep 20", "sleep 20 sleep 20"));
        assert!(command_reintroduces_draft(
            "brew upgrade",
            "brew upgradebrew upgrade"
        ));
        assert!(command_reintroduces_draft(
            "brew upgrade",
            "brew upgrade brew upgrade"
        ));
        // The exact draft adds nothing and must not be painted as a ghost.
        assert!(command_reintroduces_draft("sleep 20", "sleep 20"));
        // Real continuations are still accepted, including repeated words with new arguments.
        assert!(!command_reintroduces_draft(
            "brew upgrade",
            "brew upgrade --formula"
        ));
        assert!(!command_reintroduces_draft("sleep", "sleep 20"));
        assert!(!command_reintroduces_draft("git", "git status"));
    }

    #[test]
    fn contextual_prefix_skips_a_repeated_draft() {
        let result = HistoryTransitionResult {
            request_generation: 11,
            transitions: vec![
                transition("sleep 20sleep 20", 100, 5, 1),
                transition("sleep 20 && echo done", 90, 1, 2),
            ],
            exact_invocation_examples: 2,
            persistent_cache_examples: 0,
        };
        let context = ZeroStatePredictionContext::from_history_result(BlockId::new(), result);
        let candidate = context
            .candidate_for_prefix("sleep 20", 32 * 1024)
            .expect("a clean continuation remains");
        assert_eq!(candidate.command.as_ref(), "sleep 20 && echo done");
    }

    #[test]
    fn contextual_prefix_rejects_an_internally_repeated_row() {
        let result = HistoryTransitionResult {
            request_generation: 12,
            transitions: vec![transition("sleep 20sleep 20", 100, 5, 1)],
            exact_invocation_examples: 1,
            persistent_cache_examples: 0,
        };
        let context = ZeroStatePredictionContext::from_history_result(BlockId::new(), result);
        assert!(
            context.candidate_for_prefix("sleep", 32 * 1024).is_none(),
            "a corrupted row must not be offered even when the draft is only its first word"
        );
    }

    #[test]
    fn zero_state_requires_two_observations_and_quarter_probability() {
        let result = HistoryTransitionResult {
            request_generation: 7,
            transitions: vec![
                transition("cargo test", 100, 1, 1),
                transition("cargo test", 90, 1, 2),
                transition("git diff", 80, 1, 3),
            ],
            exact_invocation_examples: 3,
            persistent_cache_examples: 0,
        };
        let context = ZeroStatePredictionContext::from_history_result(BlockId::new(), result);
        let candidate = context
            .candidate_for_prefix("", 32 * 1024)
            .expect("contextual candidate");
        assert_eq!(candidate.command.as_ref(), "cargo test");
        assert_eq!(candidate.observations, 2);
        assert!(candidate.confidence >= 0.25);
    }

    #[test]
    fn prefix_reuses_cached_context_with_lower_threshold() {
        let result = HistoryTransitionResult {
            request_generation: 9,
            transitions: vec![
                transition("cargo test", 100, 1, 1),
                transition("git status", 95, 3, 2),
            ],
            exact_invocation_examples: 2,
            persistent_cache_examples: 0,
        };
        let context = ZeroStatePredictionContext::from_history_result(BlockId::new(), result);
        let candidate = context
            .candidate_for_prefix("car", 32 * 1024)
            .expect("prefix candidate");
        assert_eq!(candidate.command.as_ref(), "cargo test");
        assert_eq!(candidate.source, NextCommandSource::PrefixHistory);
    }

    #[test]
    fn multiline_or_incomplete_commands_are_never_ghost_candidates() {
        assert!(!contextual_command_is_safe("echo one\necho two", 1024));
        assert!(!contextual_command_is_safe("echo 'unterminated", 1024));
        assert!(contextual_command_is_safe("cargo test --workspace", 1024));
    }

    #[test]
    fn prefix_probability_is_scoped_to_matching_candidates() {
        let result = HistoryTransitionResult {
            request_generation: 11,
            transitions: vec![
                transition("cargo test", 100, 1, 1),
                transition("cargo build", 95, 1, 2),
                transition("git status", 90, 8, 3),
            ],
            exact_invocation_examples: 3,
            persistent_cache_examples: 0,
        };
        let context = ZeroStatePredictionContext::from_history_result(BlockId::new(), result);
        let candidate = context
            .candidate_for_prefix("cargo ", 32 * 1024)
            .expect("prefix candidate");
        assert_eq!(candidate.command.as_ref(), "cargo test");
        assert!((candidate.confidence - 0.5).abs() < f32::EPSILON);
    }

    #[test]
    fn local_validity_fallback_never_scans_beyond_top_five_candidates() {
        let result = HistoryTransitionResult {
            request_generation: 13,
            transitions: (0..6)
                .map(|index| {
                    transition(
                        &format!("cargo candidate-{index}"),
                        100 - index,
                        1,
                        i64::from(index),
                    )
                })
                .collect(),
            exact_invocation_examples: 6,
            persistent_cache_examples: 0,
        };
        let context = ZeroStatePredictionContext::from_history_result(BlockId::new(), result);
        let excluded = context
            .ranked
            .iter()
            .take(MAX_RANKED_CONTEXTUAL_CANDIDATES)
            .map(|candidate| candidate.command.to_string())
            .collect::<HashSet<_>>();
        assert!(
            context
                .candidate_for_prefix_excluding("cargo ", 32 * 1024, &excluded)
                .is_none()
        );
    }
}
