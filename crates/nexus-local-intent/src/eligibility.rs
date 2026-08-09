use nexus_domain::InteractionMode;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IntentTipSuppressReason {
    Disabled,
    Private,
    NotNativePrompt,
    Remote,
    KnownCommand,
    ShellLike,
    TooShort,
    TooLong,
    Selection,
    Ime,
    Paste,
    Overlay,
    GhostAlreadyAvailable,
    Multiline,
    PasswordLike,
    NoRecipeCandidates,
    ModelUnavailable,
    ModelNoMatch,
    SemanticMismatch,
    LowConfidence,
    InvalidArguments,
    MissingDependency,
    Dismissed,
    Stale,
    Slow,
    BackendError,
}

#[derive(Clone, Debug)]
#[allow(clippy::struct_excessive_bools)] // Snapshot of independent editor suppression facts.
pub struct EligibilityInput<'a> {
    pub enabled: bool,
    pub private: bool,
    pub remote: bool,
    pub remote_supported: bool,
    pub interaction_mode: InteractionMode,
    pub text: &'a str,
    pub max_input_bytes: usize,
    pub selection: bool,
    pub ime_active: bool,
    pub paste_active: bool,
    pub password_like: bool,
    pub overlay_active: bool,
    pub ghost_available: bool,
    pub known_command: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EligibilityDecision {
    Eligible,
    Suppressed(IntentTipSuppressReason),
}

#[must_use]
pub fn evaluate_eligibility(input: &EligibilityInput<'_>) -> EligibilityDecision {
    use IntentTipSuppressReason as S;
    if !input.enabled {
        return EligibilityDecision::Suppressed(S::Disabled);
    }
    if input.private {
        return EligibilityDecision::Suppressed(S::Private);
    }
    if input.remote && !input.remote_supported {
        return EligibilityDecision::Suppressed(S::Remote);
    }
    if !matches!(input.interaction_mode, InteractionMode::NativePrompt) {
        return EligibilityDecision::Suppressed(S::NotNativePrompt);
    }
    if input.selection {
        return EligibilityDecision::Suppressed(S::Selection);
    }
    if input.ime_active {
        return EligibilityDecision::Suppressed(S::Ime);
    }
    if input.paste_active {
        return EligibilityDecision::Suppressed(S::Paste);
    }
    if input.password_like {
        return EligibilityDecision::Suppressed(S::PasswordLike);
    }
    if input.overlay_active {
        return EligibilityDecision::Suppressed(S::Overlay);
    }
    if input.ghost_available {
        return EligibilityDecision::Suppressed(S::GhostAlreadyAvailable);
    }
    if input.known_command {
        return EligibilityDecision::Suppressed(S::KnownCommand);
    }
    let text = input.text.trim();
    if text.len() < 5 {
        return EligibilityDecision::Suppressed(S::TooShort);
    }
    if text.len() > input.max_input_bytes {
        return EligibilityDecision::Suppressed(S::TooLong);
    }
    if text.contains(['\n', '\r']) {
        return EligibilityDecision::Suppressed(S::Multiline);
    }
    if shell_like_score(text) > 1 {
        return EligibilityDecision::Suppressed(S::ShellLike);
    }
    if !structurally_natural_text(text) {
        return EligibilityDecision::Suppressed(S::ShellLike);
    }
    EligibilityDecision::Eligible
}

fn shell_like_score(text: &str) -> u8 {
    let trimmed = text.trim_start();
    let mut score = 0_u8;
    if ["./", "../", "~/", "/", "-"]
        .iter()
        .any(|prefix| trimmed.starts_with(prefix))
    {
        score = score.saturating_add(2);
    }
    if ["&&", "||", ">>", "|", ">", "<", ";", "`", "$(", "${"]
        .iter()
        .any(|token| text.contains(token))
    {
        score = score.saturating_add(2);
    }
    if trimmed.starts_with('$') || trimmed.contains(" --") || trimmed.contains(" -") {
        score = score.saturating_add(1);
    }
    score
}

fn structurally_natural_text(text: &str) -> bool {
    // v2 intentionally contains no human-language imperative dictionary. Open-ended natural
    // language can reach the learned family router, which has an explicit `other`/abstain class.
    // Deterministic eligibility owns only shell syntax and structural facts.
    let word_count = text.unicode_words().count();
    let alphabetic = text
        .chars()
        .filter(|character| character.is_alphabetic())
        .count();
    word_count >= 2 && alphabetic >= 2
}

// Historical regression phrases are test data only. They keep iteration-73 coverage visible while
// ensuring production eligibility no longer branches on RU/EN keyword lists.
#[cfg(test)]
const LEGACY_REGRESSION_PHRASES: &[&str] = &[
    "пропинг",
    "подключ",
    "ssh",
    "пропингуй адрес 8.8.8.8",
    "подключись к ssh серверу 1.2.3.4",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn input(text: &str) -> EligibilityInput<'_> {
        EligibilityInput {
            enabled: true,
            private: false,
            remote: false,
            remote_supported: false,
            interaction_mode: InteractionMode::NativePrompt,
            text,
            max_input_bytes: 512,
            selection: false,
            ime_active: false,
            paste_active: false,
            password_like: false,
            overlay_active: false,
            ghost_available: false,
            known_command: false,
        }
    }

    #[test]
    fn natural_command_intents_are_eligible_without_language_rules() {
        assert_eq!(LEGACY_REGRESSION_PHRASES.len(), 5);
        assert_eq!(
            evaluate_eligibility(&input("закрой порт 8080")),
            EligibilityDecision::Eligible
        );
        assert_eq!(
            evaluate_eligibility(&input("convert demo.mov to mp4")),
            EligibilityDecision::Eligible
        );
        assert_eq!(
            evaluate_eligibility(&input("пропингуй адрес 8.8.8.8")),
            EligibilityDecision::Eligible
        );
        assert_eq!(
            evaluate_eligibility(&input("подключись к ssh серверу 1.2.3.4")),
            EligibilityDecision::Eligible
        );
    }

    #[test]
    fn verified_enhanced_remote_prompt_can_use_command_tips() {
        let mut candidate = input("show docker processes");
        candidate.remote = true;
        candidate.remote_supported = true;
        assert_eq!(
            evaluate_eligibility(&candidate),
            EligibilityDecision::Eligible
        );
        candidate.remote_supported = false;
        assert_eq!(
            evaluate_eligibility(&candidate),
            EligibilityDecision::Suppressed(IntentTipSuppressReason::Remote)
        );
    }

    #[test]
    fn shell_syntax_is_suppressed() {
        assert_eq!(
            evaluate_eligibility(&input("ffmpeg -i demo.mov > out.txt")),
            EligibilityDecision::Suppressed(IntentTipSuppressReason::ShellLike)
        );
    }
}
