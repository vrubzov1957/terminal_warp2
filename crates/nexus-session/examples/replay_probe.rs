//! Replay a captured PTY byte stream through the production terminal surface
//! and print the cell column of every occurrence of a marker character per row.
//!
//! This is the layout-regression probe behind the emoji-width fix: capture a real
//! program's stream (for example rich's Progress output), replay it here, and
//! compare marker columns against the same stream replayed through a vanilla
//! alacritty grid — both must agree, because the surface must never rewrite the
//! emulator's grid geometry.
//!
//! Usage:
//!   cargo run -p nexus-session --example `replay_probe` -- [stream.bin] [cols] [marker]
//!
//! Defaults: stream `/tmp/rich_progress_stream.bin`, 131 cols, marker `|`.

use nexus_domain::{BlockId, TerminalDimensions};
use nexus_session::TerminalSurfaceHandle;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthChar;

fn marker_columns(line: &nexus_domain::StyledLine, marker: &str) -> Vec<usize> {
    let mut columns = Vec::new();
    let mut col = 0usize;
    for run in &line.runs {
        // Walk grapheme clusters while consuming authoritative cell widths: every
        // non-zero-width scalar occupies one width entry, wide pairs sum to 2.
        let mut widths = run.cell_widths.iter();
        for (_offset, cluster) in UnicodeSegmentation::grapheme_indices(run.text.as_str(), true) {
            let cells = cluster
                .chars()
                .filter(|c| c.width().unwrap_or(0) > 0)
                .count()
                .max(1);
            let span: usize = (0..cells)
                .map(|_| widths.next().map_or(1, |&v| usize::from(v)))
                .sum();
            if cluster == marker {
                columns.push(col);
            }
            col += span;
        }
    }
    columns
}

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/tmp/rich_progress_stream.bin".to_string());
    let cols: u16 = std::env::args()
        .nth(2)
        .and_then(|v| v.parse().ok())
        .unwrap_or(131);
    let marker = std::env::args().nth(3).unwrap_or_else(|| "|".to_string());

    let bytes = std::fs::read(&path).unwrap();
    let surface = TerminalSurfaceHandle::new(
        TerminalDimensions {
            cols,
            rows: 32,
            ..TerminalDimensions::default()
        },
        10_000,
    );
    let block = BlockId::new();
    let _ = surface.begin_block(block);
    surface.reanchor_block_at_cursor(block);
    surface.advance(&bytes);

    println!("=== nexus-session surface replay ({path:?}), {cols} cols, marker {marker:?} ===");
    for (row, line) in surface
        .frame_for_active_block(10_000)
        .lines
        .iter()
        .enumerate()
    {
        let text = line.plain_text();
        if text.trim().is_empty() {
            continue;
        }
        let columns = marker_columns(line, &marker);
        if !columns.is_empty() {
            let preview: String = text.chars().take(55).collect();
            println!("row {row:>2} cols={columns:?} | {preview}");
        }
    }
}
