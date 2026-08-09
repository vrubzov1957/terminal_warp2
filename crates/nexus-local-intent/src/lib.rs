//! Local natural-language command tips backed by a tiny bounded function-calling model.
//!
//! The model never produces authoritative shell text. It selects a first-party recipe and
//! extracts typed arguments; Nexus validates those arguments and renders the final command.
mod action_router;
mod backend;
mod catalog;
mod compatibility;
mod confidence;
mod eligibility;
mod entities;
mod family_router;
mod render;
mod retrieve;
mod tip_gate;
mod validate;
mod worker;

pub use action_router::{
    ActionRouter, ActionScore, MIN_ACTION_SIGNAL_PROBABILITY, STRONG_ACTION_MARGIN,
    STRONG_ACTION_PROBABILITY,
};
pub use catalog::{CommandRecipeCatalog, RecipeRisk};
pub use eligibility::{
    EligibilityDecision, EligibilityInput, IntentTipSuppressReason, evaluate_eligibility,
};
pub use entities::{ParsedIntentInput, TechnicalEntity, TechnicalEntityKind};
pub use family_router::{FamilyRouter, FamilyScore};
pub use tip_gate::{TipGate, TipGateClass, TipGateScore};
pub use worker::{IntentTipError, IntentTipService};

use nexus_domain::ShellFamily;
use std::{collections::HashSet, path::PathBuf, sync::Arc};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum IntentTipInvocation {
    #[default]
    Automatic,
    Explicit,
}

impl IntentTipInvocation {
    #[must_use]
    pub const fn is_explicit(self) -> bool {
        matches!(self, Self::Explicit)
    }
}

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
    pub fn from_remote_platform(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase();
        if matches!(normalized.as_str(), "darwin" | "macos" | "mac" | "osx")
            || normalized.starts_with("darwin")
        {
            return Some(Self::MacOs);
        }
        if matches!(
            normalized.as_str(),
            "linux"
                | "debian"
                | "ubuntu"
                | "raspbian"
                | "fedora"
                | "rhel"
                | "centos"
                | "rocky"
                | "almalinux"
                | "arch"
                | "manjaro"
                | "alpine"
                | "opensuse"
                | "sles"
                | "gentoo"
                | "nixos"
                | "kali"
        ) {
            return Some(Self::Linux);
        }
        if matches!(
            normalized.as_str(),
            "windows" | "win32" | "win64" | "mingw" | "msys" | "cygwin"
        ) || normalized.starts_with("mingw")
            || normalized.starts_with("msys")
            || normalized.starts_with("cygwin")
        {
            return Some(Self::Windows);
        }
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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RepositoryContext {
    #[default]
    Unknown,
    OutsideRepository,
    InsideRepository,
}

#[derive(Clone, Debug)]
pub struct IntentTipRequest {
    pub generation: u64,
    pub text: Arc<str>,
    pub invocation: IntentTipInvocation,
    pub remote_context: bool,
    pub platform: TargetPlatform,
    pub shell: ShellFamily,
    pub cwd: Arc<PathBuf>,
    pub repository_context: RepositoryContext,
    pub available_commands: Arc<HashSet<String>>,
    pub command_availability_known: bool,
    pub max_candidate_tools: usize,
    pub min_confidence: f32,
    pub process_control_min_confidence: f32,
    pub slow_deadline_ms: u64,
    pub max_tip_bytes: usize,
    pub circuit_breaker_failures: u8,
    pub circuit_breaker_cooldown_secs: u64,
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

#[derive(Clone, Debug, Default, PartialEq)]
pub enum IntentTipState {
    #[default]
    Idle,
    Debouncing {
        generation: u64,
    },
    InFlight {
        generation: u64,
    },
    Ready(CommandTip),
    Suppressed(IntentTipSuppressReason),
}

#[cfg(test)]
mod target_platform_tests {
    use super::*;

    #[test]
    fn remote_distribution_maps_to_execution_platform() {
        assert_eq!(
            TargetPlatform::from_remote_platform("debian"),
            Some(TargetPlatform::Linux)
        );
        assert_eq!(
            TargetPlatform::from_remote_platform("ubuntu"),
            Some(TargetPlatform::Linux)
        );
        assert_eq!(
            TargetPlatform::from_remote_platform("darwin"),
            Some(TargetPlatform::MacOs)
        );
        assert_eq!(
            TargetPlatform::from_remote_platform("windows"),
            Some(TargetPlatform::Windows)
        );
        assert_eq!(TargetPlatform::from_remote_platform("freebsd"), None);
    }
}
