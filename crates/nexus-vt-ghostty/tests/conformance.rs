//! Cross-engine differential conformance.
//!
//! This is the single corpus both engines run. It is intentionally kept outside the application:
//! CI (once the repository has GitHub Actions beyond the manual macOS job) stages the library for
//! each target and runs exactly this test. A future engine must pass it on macOS, Linux and Windows
//! before it can be selected, which is what prevents platform-specific drift.

#![cfg(feature = "libghostty-vt")]

use nexus_domain::TerminalPalette;
use nexus_session::SurfaceVtEngine;
use nexus_vt_engine::VtEngine;
use nexus_vt_engine::conformance::{cases, difference, record};
use nexus_vt_ghostty::{GhosttyPalette, GhosttyRgb, GhosttyVt};

fn product_palette() -> GhosttyPalette {
    let mut ansi = [GhosttyRgb::default(); 16];
    for (index, slot) in ansi.iter_mut().enumerate() {
        let color = TerminalPalette::ansi(u8::try_from(index).expect("ansi index"));
        *slot = GhosttyRgb {
            r: color.r,
            g: color.g,
            b: color.b,
        };
    }
    let foreground = TerminalPalette::foreground();
    let background = TerminalPalette::background();
    GhosttyPalette {
        ansi,
        foreground: GhosttyRgb {
            r: foreground.r,
            g: foreground.g,
            b: foreground.b,
        },
        background: GhosttyRgb {
            r: background.r,
            g: background.g,
            b: background.b,
        },
    }
}

#[test]
fn shared_corpus_matches_the_shipping_surface() {
    for case in cases() {
        let mut terminal = GhosttyVt::new(case.cols, case.rows).expect("ghostty terminal");
        terminal.set_palette(product_palette());
        let ghostty = record(&case, terminal);
        let surface = record(&case, SurfaceVtEngine::new(case.cols, case.rows, 1_000));
        if let Some(diff) = difference(&surface, &ghostty) {
            panic!("case `{}` diverged: {diff}", case.name);
        }
    }
}

/// ZWJ and regional-indicator clusters are a documented width divergence: `alacritty_terminal`
/// advances each codepoint, while `libghostty-vt` keeps the cluster (or, with mode 2027, the whole
/// emoji as one two-cell glyph). The glyph text still has to be identical, and the UI already pins
/// clusters to whole cells in `terminal_grid_fragments`, so this test asserts the text contract.
#[test]
fn emoji_cluster_text_matches_even_when_widths_differ() {
    let text = "👩‍👩‍👧‍👦 🇺🇦 ⚡";
    let mut terminal = GhosttyVt::new(20, 2).expect("ghostty terminal");
    terminal.set_palette(product_palette());
    terminal.write(text.as_bytes());
    let ghostty = terminal.snapshot().expect("snapshot");
    let mut surface = SurfaceVtEngine::new(20, 2, 1_000);
    surface.write(text.as_bytes());
    let surface = surface.snapshot().expect("snapshot");
    let ghostty_text: String = ghostty
        .viewport
        .iter()
        .map(nexus_vt_engine::VtRow::plain_text)
        .collect();
    let surface_text: String = surface
        .viewport
        .iter()
        .map(nexus_vt_engine::VtRow::plain_text)
        .collect();
    assert_eq!(ghostty_text.trim_end(), surface_text.trim_end());
}
