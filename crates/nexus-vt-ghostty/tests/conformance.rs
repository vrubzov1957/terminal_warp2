//! Cross-engine differential conformance.
//!
//! This is the single corpus both engines run. It is intentionally kept outside the application:
//! CI (once the repository has GitHub Actions beyond the manual macOS job) stages the library for
//! each target and runs exactly this test. A future engine must pass it on macOS, Linux and Windows
//! before it can be selected, which is what prevents platform-specific drift.

#![cfg(feature = "libghostty-vt")]

use nexus_session::SurfaceVtEngine;
use nexus_vt_engine::conformance::{cases, record};
use nexus_vt_ghostty::GhosttyVt;

#[test]
fn shared_corpus_matches_the_shipping_surface() {
    for case in cases() {
        let ghostty = record(
            &case,
            GhosttyVt::new(case.cols, case.rows).expect("ghostty terminal"),
        );
        let surface = record(&case, SurfaceVtEngine::new(case.cols, case.rows, 1_000));
        assert_eq!(ghostty, surface, "case `{}` diverged", case.name);
    }
}
