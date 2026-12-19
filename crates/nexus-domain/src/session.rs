use crate::{BlockId, PaneId, StyledLine};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::PathBuf};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractionMode {
    #[default]
    ClassicTerminalFallback,
    NativePrompt,
    InlinePassthrough,
    AlternateScreenCapture,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum PaneKind {
    #[default]
    LocalShell,
    Ssh {
        host_id: String,
        connection_id: String,
        remote_mode: RemoteInteractionMode,
    },
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteInteractionMode {
    #[default]
    Classic,
    Enhanced,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteCwdConfidence {
    VerifiedByNexusIntegration,
    Osc7Advisory,
    SftpBrowserDirectory,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Starting,
    Ready,
    Exited,
    Disconnected,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationTrust {
    None,
    ThirdPartyOsc133,
    NexusUnverified,
    NexusVerified,
    Desynchronized,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShellIntegrationInfo {
    pub detected: bool,
    pub trust: IntegrationTrust,
    pub version: Option<String>,
    pub shell: Option<String>,
    #[serde(default)]
    pub remote_platform: Option<String>,
    pub session_matches: bool,
    pub capabilities: BTreeSet<String>,
    pub catalog_generation: u64,
    /// The remote Readline buffer reported by the `line-report` integration capability. It is
    /// `None` until the shell answers a report request, and is replaced (never accumulated) on
    /// every reply. The UI uses it to mirror a host-native completion back into the composer.
    #[serde(default)]
    pub line_report: Option<String>,
    /// Monotonic counter that changes on every accepted line report. A request stores the last
    /// value it saw so a late reply from an older request cannot overwrite a newer draft.
    #[serde(default)]
    pub line_report_generation: u64,
}

impl Default for ShellIntegrationInfo {
    fn default() -> Self {
        Self {
            detected: false,
            trust: IntegrationTrust::None,
            version: None,
            shell: None,
            remote_platform: None,
            session_matches: false,
            capabilities: BTreeSet::new(),
            catalog_generation: 0,
            line_report: None,
            line_report_generation: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TerminalDimensions {
    pub cols: u16,
    pub rows: u16,
    pub pixel_width: u16,
    pub pixel_height: u16,
}

impl Default for TerminalDimensions {
    fn default() -> Self {
        Self {
            cols: 120,
            rows: 36,
            pixel_width: 0,
            pixel_height: 0,
        }
    }
}

/// Which pointer events a foreground program asked the terminal to report.
///
/// A single `mouse_reporting` flag cannot drive the encoders: `1000` reports press/release only,
/// `1002` adds motion while a button is held and `1003` adds motion with no button at all. Keeping
/// the granularity lets the UI decide whether a plain hover has to be forwarded.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum MouseTracking {
    /// No DECSET 1000/1002/1003 requested: the pointer belongs to Nexus.
    #[default]
    Off,
    /// DECSET 1000: press/release only.
    Click,
    /// DECSET 1002: press/release plus motion while a button is held.
    Drag,
    /// DECSET 1003: press/release plus every motion event.
    Motion,
}

impl MouseTracking {
    /// Whether any pointer event has to be forwarded to the PTY.
    #[must_use]
    pub const fn reports(self) -> bool {
        !matches!(self, Self::Off)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct TerminalModes {
    pub alternate_screen: bool,
    pub bracketed_paste: bool,
    pub application_cursor: bool,
    pub application_keypad: bool,
    pub mouse_reporting: bool,
    pub focus_reporting: bool,
    pub synchronized_output: bool,
    /// Granularity behind `mouse_reporting` (DECSET 1000/1002/1003).
    #[serde(default)]
    pub mouse_tracking: MouseTracking,
    /// DECSET 1006: SGR-encoded reports, which is the only encoding the UI emits. Without it the
    /// legacy X10 encoding would be required, which cannot address columns past 223.
    #[serde(default)]
    pub mouse_sgr: bool,
    /// DECTCEM (CSI ?25h/?25l). Defaults to visible: `alacritty_terminal` does not track this
    /// mode, so the projection layer is the sole authority and absent data means "shown".
    #[serde(default = "default_cursor_visible")]
    pub cursor_visible: bool,
}

impl Default for TerminalModes {
    fn default() -> Self {
        Self {
            alternate_screen: false,
            bracketed_paste: false,
            application_cursor: false,
            application_keypad: false,
            mouse_reporting: false,
            focus_reporting: false,
            synchronized_output: false,
            mouse_tracking: MouseTracking::Off,
            mouse_sgr: false,
            cursor_visible: true,
        }
    }
}

fn default_cursor_visible() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClipboardRequest {
    pub id: u64,
    pub selection: String,
    pub text: String,
}

/// Live state reported by a coding agent or another terminal program through `OSC 7501`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    /// The program is waiting for the next command. No tab indicator is shown.
    #[default]
    Idle,
    /// The program is doing work.
    Working,
    /// The program finished its work and its result is ready.
    Done,
    /// The program waits for the user (permission, question, authentication).
    Blocked,
    /// The program failed.
    Error,
}

impl AgentState {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "idle" => Some(Self::Idle),
            "working" => Some(Self::Working),
            "done" => Some(Self::Done),
            "blocked" => Some(Self::Blocked),
            "error" => Some(Self::Error),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Done => "done",
            Self::Blocked => "blocked",
            Self::Error => "error",
        }
    }
}

/// One program-status record for a pane. `app` is the stable program id (for example
/// `opencode` or `claude-code`); `title` is the agent session name shown in the tab when the
/// agent is active. `message` carries the short human-readable detail for the tooltip.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct AgentStatus {
    #[serde(default)]
    pub state: AgentState,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub progress: Option<u8>,
    #[serde(default)]
    pub session_id: Option<String>,
}

impl AgentStatus {
    /// Whether the status deserves a tab marker and can override the tab title.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        !matches!(self.state, AgentState::Idle)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectionSnapshot {
    pub generation: u64,
    pub pane_id: PaneId,
    pub pane_kind: PaneKind,
    pub status: SessionStatus,
    pub interaction_mode: InteractionMode,
    pub cwd: Option<PathBuf>,
    pub cwd_is_remote: bool,
    pub remote_cwd_confidence: RemoteCwdConfidence,
    pub title: Option<String>,
    pub active_block: Option<BlockId>,
    pub blocks: Vec<crate::BlockRecord>,
    pub startup_lines: Vec<StyledLine>,
    pub modes: TerminalModes,
    pub shell_integration: ShellIntegrationInfo,
    pub shell_catalog: crate::ShellCatalog,
    pub diagnostics: Vec<String>,
    pub clipboard_request: Option<ClipboardRequest>,
    #[serde(default)]
    pub agent_status: Option<AgentStatus>,
    pub visual_epoch: u64,
}

impl ProjectionSnapshot {
    #[must_use]
    pub fn bounded_clone(&self, _max_output_lines: usize, _max_lines_per_block: usize) -> Self {
        // Completed output is immutable and Arc-backed. Running BlockRecord.output is
        // intentionally empty in iteration 118: live cells are owned by the session's
        // authoritative terminal surface and never transported through ProjectionSnapshot.
        // This clone therefore carries only semantic/lifecycle state plus frozen history.
        let blocks = self.blocks.clone();
        let startup_retain = self.startup_lines.len().min(256);
        Self {
            generation: self.generation,
            pane_id: self.pane_id,
            pane_kind: self.pane_kind.clone(),
            status: self.status,
            interaction_mode: self.interaction_mode,
            cwd: self.cwd.clone(),
            cwd_is_remote: self.cwd_is_remote,
            remote_cwd_confidence: self.remote_cwd_confidence,
            title: self.title.clone(),
            active_block: self.active_block,
            blocks,
            startup_lines: self.startup_lines
                [self.startup_lines.len().saturating_sub(startup_retain)..]
                .to_vec(),
            modes: self.modes.clone(),
            shell_integration: self.shell_integration.clone(),
            shell_catalog: self.shell_catalog.clone(),
            diagnostics: self.diagnostics.clone(),
            clipboard_request: self.clipboard_request.clone(),
            agent_status: self.agent_status.clone(),
            visual_epoch: self.visual_epoch,
        }
    }

    #[must_use]
    pub fn empty(pane_id: PaneId) -> Self {
        Self {
            generation: 0,
            pane_id,
            pane_kind: PaneKind::LocalShell,
            status: SessionStatus::Starting,
            interaction_mode: InteractionMode::ClassicTerminalFallback,
            cwd: None,
            cwd_is_remote: false,
            remote_cwd_confidence: RemoteCwdConfidence::Unknown,
            title: None,
            active_block: None,
            blocks: Vec::new(),
            startup_lines: Vec::new(),
            modes: TerminalModes::default(),
            shell_integration: ShellIntegrationInfo::default(),
            shell_catalog: crate::ShellCatalog::default(),
            diagnostics: Vec::new(),
            clipboard_request: None,
            agent_status: None,
            visual_epoch: 0,
        }
    }

    #[must_use]
    pub fn shell_integration_detected(&self) -> bool {
        self.shell_integration.detected
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ShellCatalog {
    pub aliases: Vec<String>,
    pub functions: Vec<String>,
    pub builtins: Vec<String>,
    pub environment_names: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_visible_defaults_to_true_and_tolerates_legacy_snapshots() {
        assert!(TerminalModes::default().cursor_visible);
        // Snapshots persisted before DECTCEM tracking have no cursor_visible field;
        // absent data must mean "shown", not silently hide the hardware cursor.
        let legacy: TerminalModes = serde_json::from_str(
            "{\"alternate_screen\":true,\"bracketed_paste\":false,\
             \"application_cursor\":false,\"application_keypad\":false,\
             \"mouse_reporting\":false,\"focus_reporting\":false,\
             \"synchronized_output\":false}",
        )
        .expect("legacy modes json");
        assert!(legacy.alternate_screen);
        assert!(legacy.cursor_visible);
        let round_trip = serde_json::to_string(&legacy).expect("serialize");
        assert!(round_trip.contains("\"cursor_visible\":true"));
    }
}
