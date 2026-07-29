use crate::{TranscriptBuffer, TranscriptLimits};
use nexus_domain::{
    BlockId, BlockRecord, BlockStatus, InteractionMode, PaneId, ProjectionSnapshot, SessionStatus,
    StyledLine, TerminalModes,
};
use std::{borrow::Cow, path::PathBuf};
use vte::{Params, Parser, Perform};

#[derive(Clone, Debug)]
pub enum ProjectionEvent {
    Snapshot(ProjectionSnapshot),
    TerminalReply(Vec<u8>),
    ProtocolWarning(String),
}

/// Parses a duplicate of the PTY stream and projects OSC semantics into blocks.
/// It never replaces the authoritative terminal emulator.
pub struct ProjectionEngine {
    parser: Parser,
    performer: SemanticPerformer,
}

impl ProjectionEngine {
    #[must_use]
    pub fn new(pane_id: PaneId, max_live_lines: usize) -> Self {
        Self {
            parser: Parser::new(),
            performer: SemanticPerformer::new(
                pane_id,
                TranscriptLimits {
                    max_lines: max_live_lines,
                    ..TranscriptLimits::default()
                },
            ),
        }
    }

    pub fn advance(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.performer, bytes);
    }

    pub fn submit_command(&mut self, command: String) -> BlockId {
        self.performer.flush_active_output();
        let cwd = self.performer.snapshot.cwd.clone();
        let block = BlockRecord::submitted(command, cwd);
        let id = block.id;
        self.performer.snapshot.blocks.push(block);
        self.performer.snapshot.active_block = Some(id);
        self.performer.active_transcript.clear();
        self.performer.active_transcript.set_suppressed(false);
        self.performer.bump_generation();
        id
    }

    pub fn child_exited(&mut self, code: Option<i32>) {
        self.performer.flush_active_output();
        if let Some(block) = self.performer.current_block_mut() {
            if !matches!(block.status, BlockStatus::Completed) {
                block.complete(code);
            }
        }
        self.performer.snapshot.status = SessionStatus::Exited;
        self.performer.snapshot.interaction_mode = InteractionMode::ClassicTerminalFallback;
        self.performer.snapshot.active_block = None;
        self.performer.bump_generation();
    }

    pub fn mark_failed(&mut self, message: impl Into<String>) {
        self.performer.snapshot.status = SessionStatus::Failed;
        self.performer.snapshot.diagnostics.push(message.into());
        self.performer.bump_generation();
    }

    #[must_use]
    pub fn snapshot(&mut self) -> ProjectionSnapshot {
        self.performer.flush_active_output();
        self.performer.snapshot.clone()
    }

    pub fn take_replies(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.performer.replies)
    }
}

struct SemanticPerformer {
    snapshot: ProjectionSnapshot,
    active_transcript: TranscriptBuffer,
    startup_transcript: TranscriptBuffer,
    in_prompt: bool,
    in_command_echo: bool,
    replies: Vec<Vec<u8>>,
}

impl SemanticPerformer {
    fn new(pane_id: PaneId, limits: TranscriptLimits) -> Self {
        Self {
            snapshot: ProjectionSnapshot::empty(pane_id),
            active_transcript: TranscriptBuffer::new(limits),
            startup_transcript: TranscriptBuffer::new(TranscriptLimits {
                max_lines: 1_000,
                ..limits
            }),
            in_prompt: false,
            in_command_echo: false,
            replies: Vec::new(),
        }
    }

    fn bump_generation(&mut self) {
        self.snapshot.generation = self.snapshot.generation.wrapping_add(1);
    }

    fn current_block_mut(&mut self) -> Option<&mut BlockRecord> {
        let id = self.snapshot.active_block?;
        self.snapshot.blocks.iter_mut().find(|block| block.id == id)
    }

    fn output_buffer(&mut self) -> &mut TranscriptBuffer {
        if self.snapshot.active_block.is_some() {
            &mut self.active_transcript
        } else {
            &mut self.startup_transcript
        }
    }

    fn flush_active_output(&mut self) {
        let output = self.active_transcript.styled_lines();
        let truncated = self.active_transcript.truncated_before();
        if let Some(block) = self.current_block_mut() {
            block.output = output;
            block.flags.output_truncated_before = truncated;
            block.plain_output_cache = None;
        }
        self.snapshot.startup_lines = self.startup_transcript.styled_lines();
    }

    fn handle_osc(&mut self, params: &[&[u8]]) {
        let Some(command) = params.first().and_then(|p| std::str::from_utf8(p).ok()) else {
            return;
        };
        match command {
            "133" => self.handle_osc_133(params),
            "7" => self.handle_osc_7(params),
            "0" | "2" => {
                if let Some(value) = params.get(1).and_then(|p| std::str::from_utf8(p).ok()) {
                    self.snapshot.title = Some(value.chars().take(512).collect());
                    self.bump_generation();
                }
            }
            "52" => {
                self.snapshot
                    .diagnostics
                    .push("OSC 52 clipboard request blocked by projection layer".to_owned());
                self.bump_generation();
            }
            _ => {}
        }
    }

    fn handle_osc_133(&mut self, params: &[&[u8]]) {
        let marker = params
            .get(1)
            .and_then(|p| std::str::from_utf8(p).ok())
            .unwrap_or_default();
        self.snapshot.shell_integration_detected = true;
        self.snapshot.status = SessionStatus::Ready;
        match marker {
            "A" => {
                self.finish_active_block(None);
                self.in_prompt = true;
                self.in_command_echo = false;
                self.snapshot.interaction_mode = InteractionMode::NativePrompt;
            }
            "B" => {
                self.in_prompt = false;
                self.in_command_echo = true;
                self.snapshot.interaction_mode = InteractionMode::NativePrompt;
            }
            "C" => {
                self.in_prompt = false;
                self.in_command_echo = false;
                if let Some(block) = self.current_block_mut() {
                    block.mark_running(true);
                }
                self.active_transcript.clear();
                self.snapshot.interaction_mode = InteractionMode::InlinePassthrough;
            }
            "D" => {
                let exit_code = params
                    .get(2)
                    .and_then(|p| std::str::from_utf8(p).ok())
                    .and_then(|value| value.parse::<i32>().ok());
                self.finish_active_block(exit_code);
            }
            _ => self.snapshot.diagnostics.push(format!(
                "Unknown OSC 133 marker: {marker:?}"
            )),
        }
        self.bump_generation();
    }

    fn finish_active_block(&mut self, exit_code: Option<i32>) {
        self.flush_active_output();
        if let Some(block) = self.current_block_mut() {
            if !matches!(block.status, BlockStatus::Completed) {
                block.complete(exit_code);
            }
        }
        self.snapshot.active_block = None;
        self.active_transcript.clear();
    }

    fn handle_osc_7(&mut self, params: &[&[u8]]) {
        let Some(raw) = params.get(1).and_then(|p| std::str::from_utf8(p).ok()) else {
            return;
        };
        if let Some(path) = decode_file_uri_path(raw) {
            self.snapshot.cwd = Some(path);
            self.bump_generation();
        }
    }

    fn set_private_mode(&mut self, params: &[u16], enabled: bool) {
        for param in params {
            match *param {
                1 => self.snapshot.modes.application_cursor = enabled,
                66 => self.snapshot.modes.application_keypad = enabled,
                1000 | 1002 | 1003 | 1006 => self.snapshot.modes.mouse_reporting = enabled,
                1047 | 1048 | 1049 => {
                    self.snapshot.modes.alternate_screen = enabled;
                    self.snapshot.interaction_mode = if enabled {
                        InteractionMode::AlternateScreenCapture
                    } else if self.snapshot.shell_integration_detected {
                        InteractionMode::InlinePassthrough
                    } else {
                        InteractionMode::ClassicTerminalFallback
                    };
                    self.active_transcript.set_suppressed(enabled);
                    if let Some(block) = self.current_block_mut() {
                        block.flags.used_alternate_screen = true;
                        block.flags.interactive = true;
                    }
                }
                2004 => self.snapshot.modes.bracketed_paste = enabled,
                2026 => self.snapshot.modes.synchronized_output = enabled,
                _ => {}
            }
        }
        self.bump_generation();
    }
}

impl Perform for SemanticPerformer {
    fn print(&mut self, c: char) {
        if self.in_prompt || self.in_command_echo {
            return;
        }
        self.output_buffer().print(c);
    }

    fn execute(&mut self, byte: u8) {
        if self.in_prompt || self.in_command_echo {
            return;
        }
        match byte {
            b'\n' | 0x0b | 0x0c => self.output_buffer().line_feed(),
            b'\r' => self.output_buffer().carriage_return(),
            0x08 => self.output_buffer().backspace(),
            b'\t' => self.output_buffer().tab(),
            _ => {}
        }
    }

    fn hook(&mut self, _params: &Params, _intermediates: &[u8], _ignore: bool, _action: char) {}

    fn put(&mut self, _byte: u8) {}

    fn unhook(&mut self) {}

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        self.handle_osc(params);
    }

    fn csi_dispatch(
        &mut self,
        params: &Params,
        intermediates: &[u8],
        _ignore: bool,
        action: char,
    ) {
        let values = param_values(params);
        let private = intermediates.contains(&b'?');
        if private && matches!(action, 'h' | 'l') {
            self.set_private_mode(&values, action == 'h');
            return;
        }
        if self.in_prompt || self.in_command_echo {
            return;
        }
        let first = values.first().copied().unwrap_or(1).max(1) as usize;
        match action {
            'A' => self.output_buffer().cursor_up(first),
            'B' => self.output_buffer().cursor_down(first),
            'C' => self.output_buffer().cursor_forward(first),
            'D' => self.output_buffer().cursor_back(first),
            'E' => {
                self.output_buffer().cursor_down(first);
                self.output_buffer().carriage_return();
            }
            'F' => {
                self.output_buffer().cursor_up(first);
                self.output_buffer().carriage_return();
            }
            'G' => {
                let row = self.output_buffer_cursor_row().saturating_add(1);
                self.output_buffer().cursor_position(row, first);
            }
            'H' | 'f' => {
                let row = values.first().copied().unwrap_or(1).max(1) as usize;
                let col = values.get(1).copied().unwrap_or(1).max(1) as usize;
                self.output_buffer().cursor_position(row, col);
            }
            'J' => self
                .output_buffer()
                .erase_in_display(values.first().copied().unwrap_or(0)),
            'K' => self
                .output_buffer()
                .erase_in_line(values.first().copied().unwrap_or(0)),
            'm' => self.output_buffer().apply_sgr(&values),
            's' => self.output_buffer().save_cursor(),
            'u' => self.output_buffer().restore_cursor(),
            'n' => {
                // Device status reports belong to the authoritative terminal core.
                // We intentionally do not synthesize a duplicate reply here.
            }
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], _ignore: bool, byte: u8) {
        match (intermediates, byte) {
            (_, b'7') => self.output_buffer().save_cursor(),
            (_, b'8') => self.output_buffer().restore_cursor(),
            (_, b'c') => self.output_buffer().reset_style(),
            _ => {}
        }
    }
}

impl SemanticPerformer {
    fn output_buffer_cursor_row(&self) -> usize {
        // CSI G is rare in block output; positioning to row 1 is a safe
        // projection fallback. The authoritative terminal remains exact.
        0
    }
}

fn param_values(params: &Params) -> Vec<u16> {
    params
        .iter()
        .map(|subparams| subparams.first().copied().unwrap_or(0))
        .collect()
}

fn decode_file_uri_path(raw: &str) -> Option<PathBuf> {
    let value = raw.strip_prefix("file://")?;
    let slash = value.find('/')?;
    let encoded = &value[slash..];
    let decoded = percent_decode(encoded.as_bytes());
    Some(PathBuf::from(decoded.into_owned()))
}

fn percent_decode(input: &[u8]) -> Cow<'_, str> {
    let mut output = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        if input[index] == b'%' && index + 2 < input.len() {
            if let (Some(high), Some(low)) = (hex(input[index + 1]), hex(input[index + 2])) {
                output.push((high << 4) | low);
                index += 3;
                continue;
            }
        }
        output.push(input[index]);
        index += 1;
    }
    String::from_utf8_lossy(&output)
}

fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn osc(value: &str) -> Vec<u8> {
        format!("\x1b]{value}\x1b\\").into_bytes()
    }

    #[test]
    fn semantic_markers_create_and_finish_block() {
        let pane = PaneId::new();
        let mut engine = ProjectionEngine::new(pane, 100);
        engine.advance(&osc("133;A"));
        engine.advance(&osc("133;B"));
        engine.submit_command("printf hello".to_owned());
        engine.advance(&osc("133;C"));
        engine.advance(b"hello\r\n");
        engine.advance(&osc("133;D;0"));
        let snapshot = engine.snapshot();
        assert!(snapshot.shell_integration_detected);
        assert_eq!(snapshot.blocks.len(), 1);
        assert_eq!(snapshot.blocks[0].exit_code, Some(0));
        assert_eq!(snapshot.blocks[0].plain_output(), "hello");
    }

    #[test]
    fn alternate_screen_switches_capture_mode() {
        let mut engine = ProjectionEngine::new(PaneId::new(), 100);
        engine.submit_command("htop".to_owned());
        engine.advance(b"\x1b[?1049h");
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.interaction_mode, InteractionMode::AlternateScreenCapture);
        assert!(snapshot.blocks[0].flags.used_alternate_screen);
    }

    #[test]
    fn parses_percent_encoded_cwd() {
        let path = decode_file_uri_path("file://host/Users/dev/My%20Project").unwrap();
        assert_eq!(path, PathBuf::from("/Users/dev/My Project"));
    }
}
