use serde::{Deserialize, Serialize};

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

#[must_use]
pub const fn frame_for(state: MascotState, tick: u64, reduced_motion: bool) -> MascotFrame {
    let alternate = !reduced_motion && tick % 2 == 1;
    match state {
        MascotState::Idle => MascotFrame {
            face: "[•ᴗ•]",
            label: "Nexus is ready",
        },
        MascotState::Listening => MascotFrame {
            face: "[•⌄•]",
            label: "Listening",
        },
        MascotState::Thinking => MascotFrame {
            face: if alternate {
                "[•…•]"
            } else {
                "[…•…]"
            },
            label: "Thinking",
        },
        MascotState::Working => MascotFrame {
            face: if alternate {
                "[•▿•]"
            } else {
                "[•⌁•]"
            },
            label: "Working",
        },
        MascotState::AwaitingApproval => MascotFrame {
            face: "[•?•]",
            label: "Approval required",
        },
        MascotState::Success => MascotFrame {
            face: "[＾ᴗ＾]",
            label: "Completed successfully",
        },
        MascotState::Warning => MascotFrame {
            face: "[•△•]",
            label: "Attention required",
        },
        MascotState::Error => MascotFrame {
            face: "[×﹏×]",
            label: "Last action failed",
        },
        MascotState::Offline => MascotFrame {
            face: "[－_－]",
            label: "AI provider offline",
        },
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
            frame_for(MascotState::Idle, 1, true)
        );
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
