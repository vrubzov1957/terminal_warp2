//! Client-side terminal surface fed by daemon frames.
//!
//! The daemon owns the authoritative VT model. A remote pane only caches the newest immutable
//! frame (`Arc<Vec<StyledLine>>`) and exposes the same small read surface `pane.rs` already uses.
//! This keeps paint cost bounded: a slow renderer can never hold the PTY reader or the daemon's
//! surface mutex.

use crate::{TerminalGridStats, TerminalSurfaceFrame, TerminalSurfaceHandle};
use nexus_domain::BlockId;
use parking_lot::Mutex;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub enum PaneSurface {
    Local(TerminalSurfaceHandle),
    Remote(RemoteSurfaceHandle),
}

impl From<TerminalSurfaceHandle> for PaneSurface {
    fn from(value: TerminalSurfaceHandle) -> Self {
        Self::Local(value)
    }
}

impl PaneSurface {
    #[must_use]
    pub fn revision(&self) -> u64 {
        match self {
            Self::Local(surface) => surface.revision(),
            Self::Remote(surface) => surface.revision(),
        }
    }

    #[must_use]
    pub fn active_block(&self) -> Option<BlockId> {
        match self {
            Self::Local(surface) => surface.active_block(),
            Self::Remote(surface) => surface.active_block(),
        }
    }

    #[must_use]
    pub fn grid_stats(&self) -> TerminalGridStats {
        match self {
            Self::Local(surface) => surface.grid_stats(),
            Self::Remote(surface) => surface.grid_stats(),
        }
    }

    pub fn clear_row_memo(&self) {
        match self {
            Self::Local(surface) => surface.clear_row_memo(),
            Self::Remote(surface) => surface.clear_row_memo(),
        }
    }

    #[must_use]
    pub fn trim_history(&self, keep_lines: usize) -> usize {
        match self {
            Self::Local(surface) => surface.trim_history(keep_lines),
            Self::Remote(surface) => surface.trim_history(keep_lines),
        }
    }

    #[must_use]
    pub fn frame_for_viewport(&self) -> TerminalSurfaceFrame {
        match self {
            Self::Local(surface) => surface.frame_for_viewport(),
            Self::Remote(surface) => surface.frame_for_viewport(),
        }
    }

    #[must_use]
    pub fn try_frame_for_viewport(&self) -> Option<TerminalSurfaceFrame> {
        match self {
            Self::Local(surface) => surface.try_frame_for_viewport(),
            Self::Remote(surface) => surface.try_frame_for_viewport(),
        }
    }

    #[must_use]
    pub fn frame_for_active_block(&self, max_live_lines: usize) -> TerminalSurfaceFrame {
        match self {
            Self::Local(surface) => surface.frame_for_active_block(max_live_lines),
            Self::Remote(surface) => surface.frame_for_active_block(max_live_lines),
        }
    }

    #[must_use]
    pub fn try_frame_for_active_block(
        &self,
        max_live_lines: usize,
    ) -> Option<TerminalSurfaceFrame> {
        match self {
            Self::Local(surface) => surface.try_frame_for_active_block(max_live_lines),
            Self::Remote(surface) => surface.try_frame_for_active_block(max_live_lines),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RemoteSurfaceHandle {
    state: Arc<Mutex<RemoteSurfaceState>>,
}

#[derive(Debug)]
struct RemoteSurfaceState {
    viewport: TerminalSurfaceFrame,
    active_block: Option<TerminalSurfaceFrame>,
    stats: TerminalGridStats,
    revision: u64,
    received: bool,
}

impl RemoteSurfaceHandle {
    #[must_use]
    pub fn new(columns: u16) -> Self {
        Self {
            state: Arc::new(Mutex::new(RemoteSurfaceState {
                viewport: TerminalSurfaceFrame::empty(columns),
                active_block: None,
                stats: TerminalGridStats::default(),
                revision: 0,
                received: false,
            })),
        }
    }

    /// Apply one daemon frame. Older frames are ignored so a reordered attach reply cannot
    /// overwrite a newer live frame.
    pub fn update(
        &self,
        revision: u64,
        viewport: Option<TerminalSurfaceFrame>,
        active_block: Option<TerminalSurfaceFrame>,
        stats: TerminalGridStats,
    ) {
        let mut surface = self.state.lock();
        if surface.received && revision < surface.revision {
            return;
        }
        if let Some(viewport) = viewport {
            surface.viewport = viewport;
            surface.active_block = active_block;
            surface.received = true;
        } else if surface.received && revision == surface.revision {
            surface.active_block = active_block;
        }
        surface.stats = stats;
        surface.revision = surface.revision.max(revision);
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.state.lock().revision
    }

    #[must_use]
    pub fn active_block(&self) -> Option<BlockId> {
        let state = self.state.lock();
        state
            .viewport
            .block_id
            .or_else(|| state.active_block.as_ref().and_then(|frame| frame.block_id))
    }

    #[must_use]
    pub fn grid_stats(&self) -> TerminalGridStats {
        self.state.lock().stats
    }

    pub fn clear_row_memo(&self) {}

    #[must_use]
    pub fn trim_history(&self, _keep_lines: usize) -> usize {
        0
    }

    #[must_use]
    pub fn frame_for_viewport(&self) -> TerminalSurfaceFrame {
        self.state.lock().viewport.clone()
    }

    #[must_use]
    pub fn try_frame_for_viewport(&self) -> Option<TerminalSurfaceFrame> {
        let state = self.state.lock();
        state.received.then(|| state.viewport.clone())
    }

    #[must_use]
    pub fn frame_for_active_block(&self, _max_live_lines: usize) -> TerminalSurfaceFrame {
        let state = self.state.lock();
        state
            .active_block
            .clone()
            .unwrap_or_else(|| state.viewport.clone())
    }

    #[must_use]
    pub fn try_frame_for_active_block(
        &self,
        _max_live_lines: usize,
    ) -> Option<TerminalSurfaceFrame> {
        let state = self.state.lock();
        if !state.received {
            return None;
        }
        Some(
            state
                .active_block
                .clone()
                .unwrap_or_else(|| state.viewport.clone()),
        )
    }
}
