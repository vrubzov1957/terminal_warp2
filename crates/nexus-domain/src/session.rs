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
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct TerminalModes {
    pub alternate_screen: bool,
    pub bracketed_paste: bool,
    pub application_cursor: bool,
    pub application_keypad: bool,
    pub mouse_reporting: bool,
    pub focus_reporting: bool,
    pub synchronized_output: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClipboardRequest {
    pub id: u64,
    pub selection: String,
    pub text: String,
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
    pub visual_epoch: u64,
}

impl ProjectionSnapshot {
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
