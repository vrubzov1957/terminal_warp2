//! Small terminal paint batching boundary.
//!
//! GPUI 0.2.2 exposes individual `Window::paint_glyph` / `paint_emoji` calls; there is no public
//! bulk terminal-glyph submission API in the pinned surface. This module still makes batching an
//! explicit renderer concept: prepared instances are counted/grouped by contiguous render state,
//! telemetry can measure the gap between logical batches and actual glyph calls, and a future
//! narrow GPUI scene adapter can replace the submit loop without touching pane business logic.

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct TerminalPaintBatchStats {
    pub glyph_instances: usize,
    pub glyph_groups: usize,
}

#[derive(Debug)]
pub(crate) struct TerminalPaintBatchCounter<K> {
    last_key: Option<K>,
    stats: TerminalPaintBatchStats,
}

impl<K> Default for TerminalPaintBatchCounter<K> {
    fn default() -> Self {
        Self {
            last_key: None,
            stats: TerminalPaintBatchStats::default(),
        }
    }
}

impl<K: PartialEq> TerminalPaintBatchCounter<K> {
    pub(crate) fn observe(&mut self, key: K) {
        self.stats.glyph_instances = self.stats.glyph_instances.saturating_add(1);
        if self.last_key.as_ref() != Some(&key) {
            self.stats.glyph_groups = self.stats.glyph_groups.saturating_add(1);
            self.last_key = Some(key);
        }
    }

    #[must_use]
    pub(crate) fn stats(&self) -> TerminalPaintBatchStats {
        self.stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contiguous_equal_keys_form_one_logical_batch() {
        let mut counter = TerminalPaintBatchCounter::default();
        for key in [1u8, 1, 1, 2, 2, 1] {
            counter.observe(key);
        }
        assert_eq!(
            counter.stats(),
            TerminalPaintBatchStats {
                glyph_instances: 6,
                glyph_groups: 3,
            }
        );
    }
}
