//! Semantic projection of a continuous terminal stream into command blocks.
//!
//! The authoritative emulation grid is intentionally owned by the renderer
//! (`gpui-terminal` / `alacritty_terminal`). This crate consumes the same PTY
//! byte stream and extracts only presentation-safe semantic metadata.

mod projection;
mod synchronized_output;
mod transcript;

pub use projection::{BlockRetention, ProjectionEngine, ProjectionEvent};
pub use synchronized_output::{
    SynchronizedOutputConfig, SynchronizedOutputFlushReason, SynchronizedOutputFrame,
    SynchronizedOutputFramer,
};
pub use transcript::{TerminalWidthPolicy, TranscriptBuffer, TranscriptLimits};
