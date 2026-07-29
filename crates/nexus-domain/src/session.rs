use crate::{BlockId, PaneId, StyledLine};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractionMode {
    #[default]
    ClassicTerminalFallback,
    NativePrompt,
    InlinePassthrough,
    AlternateScreenCapture,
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
pub struct TerminalModes {
    pub alternate_screen: bool,
    pub bracketed_paste: bool,
    pub application_cursor: bool,
    pub application_keypad: bool,
    pub mouse_reporting: bool,
    pub synchronized_output: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectionSnapshot {
    pub generation: u64,
    pub pane_id: PaneId,
    pub status: SessionStatus,
    pub interaction_mode: InteractionMode,
    pub cwd: Option<PathBuf>,
    pub title: Option<String>,
    pub active_block: Option<BlockId>,
    pub blocks: Vec<crate::BlockRecord>,
    pub startup_lines: Vec<StyledLine>,
    pub modes: TerminalModes,
    pub shell_integration_detected: bool,
    pub diagnostics: Vec<String>,
}

impl ProjectionSnapshot {
    #[must_use]
    pub fn empty(pane_id: PaneId) -> Self {
        Self {
            generation: 0,
            pane_id,
            status: SessionStatus::Starting,
            interaction_mode: InteractionMode::ClassicTerminalFallback,
            cwd: None,
            title: None,
            active_block: None,
            blocks: Vec::new(),
            startup_lines: Vec::new(),
            modes: TerminalModes::default(),
            shell_integration_detected: false,
            diagnostics: Vec::new(),
        }
    }
}
