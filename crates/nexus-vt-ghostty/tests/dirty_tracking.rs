//! Regression coverage for render-state dirty tracking.
//!
//! A render state's dirty flags are only cleared when the consumer acknowledges the frame with
//! `ghostty_render_state_clean`. Missing that call leaves the global state stuck on FULL, which
//! makes every later `dirty()` report "redraw everything" with no changed rows. The live block
//! extent in the Ghostty surface trusts damage rows, so that regression silently reduces a
//! multi-row `\r` progress block (Homebrew's download queue) to the cursor row.
//!
//! `scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt` runs this suite.

#![cfg(feature = "libghostty-vt")]

use std::collections::BTreeSet;

use nexus_vt_engine::VtDirty;
use nexus_vt_ghostty::GhosttyVt;

fn terminal() -> GhosttyVt {
    GhosttyVt::new(80, 24).expect("ghostty terminal")
}

#[test]
fn dirty_state_is_consumed_between_reads() {
    let mut terminal = terminal();
    terminal.write(b"hello\r\n");

    let (first, _rows) = terminal.dirty().expect("first dirty report");
    assert_ne!(
        first,
        VtDirty::Clean,
        "a completed write must be visible to the renderer"
    );

    let (second, rows) = terminal.dirty().expect("second dirty report");
    assert_eq!(
        second,
        VtDirty::Clean,
        "an acknowledged frame must not replay its damage"
    );
    assert!(rows.is_empty(), "a clean frame has no dirty rows: {rows:?}");
}

#[test]
fn scrolling_write_reports_full_damage() {
    let mut terminal = GhosttyVt::new(20, 4).expect("ghostty terminal");
    // Fill the viewport so the next line feed scrolls. A scroll changes the viewport pin, so
    // the engine cannot report the touched rows as a partial delta.
    terminal.write(b"fill 1\r\nfill 2\r\nfill 3\r\nfill 4\r\n");
    let _ = terminal.dirty().expect("setup dirty report");

    terminal.write(b"last\r\n");
    let (dirty, _rows) = terminal.dirty().expect("scrolling dirty report");
    assert_eq!(
        dirty,
        VtDirty::Full,
        "a scroll must be reported as a full redraw; the live extent cannot trust damage rows"
    );
}

#[test]
fn in_place_multi_row_rewrite_reports_every_row() {
    let mut terminal = terminal();
    for row in 0..6 {
        terminal.write(format!("status {row}\r\n").as_bytes());
    }
    // The pane consumes the setup frame before the first progress frame arrives.
    let _ = terminal.dirty().expect("setup dirty report");

    // Homebrew's download queue: synchronized output, one rewritten row per line, and the
    // cursor parked back on the first row (`CSI 5 F`) before the frame closes.
    let mut frame = Vec::new();
    frame.extend_from_slice(b"\x1b[?2026h");
    for row in 0..6 {
        frame.extend_from_slice(format!("\rprogress {row} ##########\x1b[K").as_bytes());
        if row < 5 {
            frame.push(b'\n');
        }
    }
    frame.extend_from_slice(b"\x1b[5F\x1b[?2026l");
    terminal.write(&frame);

    let (dirty, rows) = terminal.dirty().expect("progress dirty report");
    assert_eq!(
        dirty,
        VtDirty::Partial,
        "an in-place redraw is partial damage, not a global redraw"
    );
    let distinct: BTreeSet<u16> = rows.iter().copied().collect();
    assert_eq!(
        distinct.len(),
        6,
        "all six rewritten rows must be reported, got {rows:?}"
    );
}
