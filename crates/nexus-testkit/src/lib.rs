//! Deterministic PTY/VT fixtures shared by unit tests, benchmarks and manual QA.

use nexus_domain::{PaneId, ProjectionSnapshot, SessionId};
use nexus_terminal::ProjectionEngine;

pub const OSC_ST: &str = "\x1b\\";

#[must_use]
pub fn semantic_command(command: &str, output: &str, exit_code: i32) -> Vec<u8> {
    format!(
        "\x1b]133;A{st}\x1b]7;file://localhost/tmp{st}\x1b]133;B{st}{command}\r\n\x1b]133;C{st}{output}\x1b]133;D;{exit_code}{st}\x1b]133;A{st}\x1b]133;B{st}",
        st = OSC_ST,
    )
    .into_bytes()
}

#[must_use]
pub fn progress_fixture(iterations: usize) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(iterations.saturating_mul(40));
    for index in 0..iterations {
        bytes.extend_from_slice(format!("\r\x1b[2Kbuilding {index}/{iterations}").as_bytes());
    }
    bytes.extend_from_slice(b"\r\x1b[2Kdone\r\n");
    bytes
}

#[must_use]
pub fn alternate_screen_fixture() -> Vec<u8> {
    b"\x1b[?1049h\x1b[2J\x1b[Hinteractive screen\x1b[?1049l".to_vec()
}

#[must_use]
pub fn project(bytes: &[u8]) -> ProjectionSnapshot {
    let mut engine = ProjectionEngine::with_defaults(SessionId::new(), PaneId::new(), 20_000);
    engine.advance(bytes);
    engine.snapshot()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_domain::{BlockStatus, CommandSource, InteractionMode, PreparedCommand};

    fn trusted_marker(session_id: SessionId, marker: &str) -> Vec<u8> {
        format!(
            "\x1b]633;Nexus;session={};version=2;shell=zsh;event={};caps=osc133,osc7,catalog{OSC_ST}",
            session_id, marker
        )
        .into_bytes()
    }

    fn advance_trusted_marker(engine: &mut ProjectionEngine, marker: &str) {
        let session_id = engine.session_id();
        engine.advance(&trusted_marker(session_id, marker));
        engine.advance(format!("\x1b]133;{marker}{OSC_ST}").as_bytes());
    }

    fn advance_trusted_marker_with_exit(
        engine: &mut ProjectionEngine,
        marker: &str,
        exit_code: i32,
    ) {
        let session_id = engine.session_id();
        engine.advance(&trusted_marker(session_id, marker));
        engine.advance(format!("\x1b]133;{marker};{exit_code}{OSC_ST}").as_bytes());
    }

    #[test]
    fn semantic_fixture_closes_block() {
        let mut engine = ProjectionEngine::with_defaults(SessionId::new(), PaneId::new(), 20_000);
        advance_trusted_marker(&mut engine, "A");
        advance_trusted_marker(&mut engine, "B");
        engine
            .submit_command(&PreparedCommand::prepare("printf ok", CommandSource::Typed).unwrap());
        advance_trusted_marker(&mut engine, "C");
        engine.advance(b"ok\r\n");
        advance_trusted_marker_with_exit(&mut engine, "D", 0);
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.blocks.len(), 1);
        assert_eq!(snapshot.blocks[0].status, BlockStatus::Completed);
        assert_eq!(snapshot.blocks[0].exit_code, Some(0));
    }

    #[test]
    fn alternate_screen_returns_to_prompt_projection() {
        let mut engine = ProjectionEngine::with_defaults(SessionId::new(), PaneId::new(), 20_000);
        engine.submit_command(&PreparedCommand::prepare("htop", CommandSource::Typed).unwrap());
        engine.advance(&alternate_screen_fixture());
        let snapshot = engine.snapshot();
        assert_ne!(
            snapshot.interaction_mode,
            InteractionMode::AlternateScreenCapture
        );
        assert!(snapshot.blocks[0].flags.used_alternate_screen);
    }
}
