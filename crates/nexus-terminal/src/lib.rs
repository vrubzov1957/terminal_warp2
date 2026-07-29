//! Semantic projection of a continuous terminal stream into command blocks.
//!
//! The authoritative emulation grid is intentionally owned by the renderer
//! (`gpui-terminal` / `alacritty_terminal`). This crate consumes the same PTY
//! byte stream and extracts only presentation-safe semantic metadata.

mod projection;
mod transcript;

pub use projection::{ProjectionEngine, ProjectionEvent};
pub use transcript::{TranscriptBuffer, TranscriptLimits};
