//! Local natural-language command tips backed by a tiny bounded function-calling model.
//!
//! The model never produces authoritative shell text. It selects a first-party recipe and
//! extracts typed arguments; Nexus validates those arguments and renders the final command.
mod backend;
mod catalog;
mod compatibility;
mod confidence;
mod eligibility;
mod entities;
mod family_router;
mod render;
mod retrieve;
mod validate;
mod worker;

pub use catalog::{CommandRecipeCatalog, RecipeRisk};
pub use eligibility::{
    EligibilityDecision, EligibilityInput, IntentTipSuppressReason, evaluate_eligibility,
};
pub use entities::{ParsedIntentInput, TechnicalEntity, TechnicalEntityKind};
pub use family_router::{FamilyRouter, FamilyScore};
pub use worker::{IntentTipError, IntentTipService};

use nexus_domain::ShellFamily;
use std::{collections::HashSet, path::PathBuf, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetPlatform {
    MacOs,
    Linux,
    Windows,
}

impl TargetPlatform {
    #[must_use]
    pub const fn current() -> Option<Self> {
        #[cfg(target_os = "macos")]
        {
            return Some(Self::MacOs);
        }
        #[cfg(target_os = "linux")]
        {
            return Some(Self::Linux);
        }
        #[cfg(target_os = "windows")]
        {
            return Some(Self::Windows);
        }
        #[allow(unreachable_code)]
        None
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MacOs => "macos",
            Self::Linux => "linux",
            Self::Windows => "windows",
        }
    }
}

#[derive(Clone, Debug)]
pub struct IntentTipRequest {
    pub generation: u64,
    pub text: Arc<str>,
    pub platform: TargetPlatform,
    pub shell: ShellFamily,
    pub cwd: Arc<PathBuf>,
    pub in_git_repo: bool,
    pub available_commands: Arc<HashSet<String>>,
    pub max_candidate_tools: usize,
    pub min_confidence: f32,
    pub process_control_min_confidence: f32,
    pub slow_deadline_ms: u64,
    pub max_tip_bytes: usize,
    pub circuit_breaker_failures: u8,
    pub circuit_breaker_cooldown_secs: u64,
    pub tool_rag_top_k: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommandTip {
    pub generation: u64,
    pub action_id: Arc<str>,
    pub command: Arc<str>,
    pub confidence: f32,
    pub inference_ms: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IntentTipResult {
    Suggestion(CommandTip),
    NoMatch(IntentTipSuppressReason),
    Unavailable,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IntentTipState {
    Idle,
    Debouncing { generation: u64 },
    InFlight { generation: u64 },
    Ready(CommandTip),
    Suppressed(IntentTipSuppressReason),
}

impl Default for IntentTipState {
    fn default() -> Self {
        Self::Idle
    }
}
