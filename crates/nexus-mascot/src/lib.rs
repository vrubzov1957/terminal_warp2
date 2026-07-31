use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

const MASCOT_ASSET: &str = include_str!("../../../assets/mascot/nexus-mascot.toml");

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MascotState {
    #[default]
    Idle,
    Listening,
    Thinking,
    Working,
    AwaitingApproval,
    Success,
    Warning,
    Error,
    Offline,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ActivityOutcome {
    #[default]
    Success,
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AiActivity {
    #[default]
    Idle,
    Requesting,
    Streaming,
    AwaitingApproval,
    Failed,
    Offline,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AppActivitySummary {
    pub ai_activity: AiActivity,
    pub active_job_count: usize,
    pub active_block_count: usize,
    pub pending_approval_count: usize,
    pub last_outcome: Option<ActivityOutcome>,
    pub listening: bool,
    pub provider_online: bool,
}

#[must_use]
pub const fn project_mascot_state(summary: AppActivitySummary) -> MascotState {
    if summary.pending_approval_count > 0
        || matches!(summary.ai_activity, AiActivity::AwaitingApproval)
    {
        return MascotState::AwaitingApproval;
    }
    if matches!(summary.ai_activity, AiActivity::Failed)
        || matches!(summary.last_outcome, Some(ActivityOutcome::Error))
    {
        return MascotState::Error;
    }
    if !summary.provider_online || matches!(summary.ai_activity, AiActivity::Offline) {
        return MascotState::Offline;
    }
    if summary.active_job_count > 0
        || summary.active_block_count > 0
        || matches!(summary.ai_activity, AiActivity::Streaming)
    {
        return MascotState::Working;
    }
    if matches!(summary.ai_activity, AiActivity::Requesting) {
        return MascotState::Thinking;
    }
    if matches!(summary.last_outcome, Some(ActivityOutcome::Warning)) {
        return MascotState::Warning;
    }
    if matches!(summary.last_outcome, Some(ActivityOutcome::Success)) {
        return MascotState::Success;
    }
    if summary.listening {
        return MascotState::Listening;
    }
    MascotState::Idle
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MascotFrame {
    pub face: &'static str,
    pub label: &'static str,
}

#[derive(Clone, Debug, Deserialize)]
struct MascotAsset {
    version: u32,
    state: MascotStates,
}

#[derive(Clone, Debug, Deserialize)]
struct MascotStates {
    idle: MascotAnimation,
    listening: MascotAnimation,
    thinking: MascotAnimation,
    working: MascotAnimation,
    awaiting_approval: MascotAnimation,
    success: MascotAnimation,
    warning: MascotAnimation,
    error: MascotAnimation,
    offline: MascotAnimation,
}

#[derive(Clone, Debug, Deserialize)]
struct MascotAnimation {
    label: String,
    #[serde(default = "default_frame_hold")]
    frame_hold: u64,
    frames: Vec<String>,
}

const fn default_frame_hold() -> u64 {
    1
}

impl MascotStates {
    fn animation(&self, state: MascotState) -> &MascotAnimation {
        match state {
            MascotState::Idle => &self.idle,
            MascotState::Listening => &self.listening,
            MascotState::Thinking => &self.thinking,
            MascotState::Working => &self.working,
            MascotState::AwaitingApproval => &self.awaiting_approval,
            MascotState::Success => &self.success,
            MascotState::Warning => &self.warning,
            MascotState::Error => &self.error,
            MascotState::Offline => &self.offline,
        }
    }
}

fn fallback_animation(label: &str, face: &str) -> MascotAnimation {
    MascotAnimation {
        label: label.to_owned(),
        frame_hold: 1,
        frames: vec![face.to_owned()],
    }
}

fn fallback_asset() -> MascotAsset {
    MascotAsset {
        version: 1,
        state: MascotStates {
            idle: fallback_animation("Ready", "[•ᴗ•]"),
            listening: fallback_animation("Listening", "[•⌄•]"),
            thinking: fallback_animation("Thinking", "[•…•]"),
            working: fallback_animation("Working", "[•▿•]"),
            awaiting_approval: fallback_animation("Approval required", "[•?•]"),
            success: fallback_animation("Completed", "[＾ᴗ＾]"),
            warning: fallback_animation("Attention", "[•△•]"),
            error: fallback_animation("Action failed", "[×﹏×]"),
            offline: fallback_animation("AI offline", "[－_－]"),
        },
    }
}

fn asset() -> &'static MascotAsset {
    static ASSET: OnceLock<MascotAsset> = OnceLock::new();
    ASSET.get_or_init(|| {
        toml::from_str::<MascotAsset>(MASCOT_ASSET)
            .ok()
            .filter(|asset| asset.version == 1)
            .filter(|asset| {
                ALL_STATES.iter().all(|state| {
                    let animation = asset.state.animation(*state);
                    !animation.label.trim().is_empty()
                        && !animation.frames.is_empty()
                        && animation.frames.iter().all(|frame| {
                            !frame.trim().is_empty()
                                && !frame
                                    .chars()
                                    .any(|character| matches!(character, '\n' | '\r'))
                        })
                })
            })
            .unwrap_or_else(fallback_asset)
    })
}

const ALL_STATES: [MascotState; 9] = [
    MascotState::Idle,
    MascotState::Listening,
    MascotState::Thinking,
    MascotState::Working,
    MascotState::AwaitingApproval,
    MascotState::Success,
    MascotState::Warning,
    MascotState::Error,
    MascotState::Offline,
];

#[must_use]
pub fn frame_for(state: MascotState, tick: u64, reduced_motion: bool) -> MascotFrame {
    let animation = asset().state.animation(state);
    let frame_index = if reduced_motion {
        0
    } else {
        let frame_count = u64::try_from(animation.frames.len()).unwrap_or(1);
        let index = (tick / animation.frame_hold.max(1)) % frame_count;
        usize::try_from(index).unwrap_or(0)
    };
    MascotFrame {
        face: animation.frames[frame_index].as_str(),
        label: animation.label.as_str(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_has_highest_priority() {
        let state = project_mascot_state(AppActivitySummary {
            ai_activity: AiActivity::Failed,
            pending_approval_count: 1,
            last_outcome: Some(ActivityOutcome::Error),
            provider_online: false,
            ..AppActivitySummary::default()
        });
        assert_eq!(state, MascotState::AwaitingApproval);
    }

    #[test]
    fn reduced_motion_keeps_idle_frame_static() {
        assert_eq!(
            frame_for(MascotState::Idle, 0, true),
            frame_for(MascotState::Idle, 32, true)
        );
    }

    #[test]
    fn idle_animation_contains_breathing_frames() {
        let animation = asset().state.animation(MascotState::Idle);
        assert!(animation.frames.len() >= 3);
        assert!(animation.frames.iter().any(|frame| frame == "[·ᴗ·]"));
    }

    #[test]
    fn every_state_has_a_valid_frame() {
        for state in ALL_STATES {
            let frame = frame_for(state, 100, false);
            assert!(!frame.face.is_empty());
            assert!(!frame.label.is_empty());
            assert!(!frame.face.contains('\n'));
        }
    }

    #[test]
    fn active_terminal_work_has_priority_over_success() {
        let state = project_mascot_state(AppActivitySummary {
            active_block_count: 1,
            last_outcome: Some(ActivityOutcome::Success),
            provider_online: true,
            ..AppActivitySummary::default()
        });
        assert_eq!(state, MascotState::Working);
    }
}
