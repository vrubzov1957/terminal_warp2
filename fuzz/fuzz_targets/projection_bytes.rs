#![no_main]
use libfuzzer_sys::fuzz_target;
use nexus_domain::{PaneId, SessionId};
use nexus_terminal::ProjectionEngine;

fuzz_target!(|data: &[u8]| {
    let mut engine = ProjectionEngine::with_defaults(SessionId::new(), PaneId::new(), 2_000);
    engine.advance(data);
    let _ = engine.snapshot();
});

