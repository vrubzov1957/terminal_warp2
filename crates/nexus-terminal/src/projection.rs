use crate::{TerminalWidthPolicy, TranscriptBuffer, TranscriptLimits};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use nexus_domain::{
    AgentState, AgentStatus, BlockId, BlockRecord, BlockStatus, CommandSource, IntegrationTrust,
    InteractionMode, MouseTracking, PaneId, PaneKind, PreparedCommand, ProjectionSnapshot,
    RemoteCwdConfidence, RemoteInteractionMode, SessionId, SessionStatus, StyledLine,
};
use percent_encoding::percent_decode_str;
use std::{collections::BTreeSet, path::PathBuf, sync::Arc};
use url::Url;
use vte::{Params, Parser, Perform};

const DEFAULT_OSC_LIMIT: usize = 32 * 1024;
const MAX_DIAGNOSTICS: usize = 100;
const MAX_CATALOG_ITEMS: usize = 10_000;
const MAX_STARTUP_SNAPSHOT_LINES: usize = 256;
/// A line report is one shell buffer, not a file. The encoded cap bounds a hostile or run-away
/// integration without ever materialising a huge base64 string in the snapshot.
const MAX_LINE_REPORT_ENCODED: usize = 16_384;
const MAX_LINE_REPORT_BYTES: usize = 8_192;
/// Fallback retention for callers that do not pass one (`with_defaults`, tests).
const DEFAULT_RETENTION: BlockRetention = BlockRetention {
    max_blocks: 500,
    max_output_bytes: 128 * 1024 * 1024,
};

/// Bounds on completed block output retained by one projection.
///
/// The snapshot used to only ever `push` blocks. "Delete block" and clear-history wrote a
/// `removed_from_timeline` flag, so the frozen `Arc<Vec<StyledLine>>` stayed reachable forever.
/// These two limits are what make the block side of the memory budget real.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BlockRetention {
    pub max_blocks: usize,
    pub max_output_bytes: usize,
}

impl Default for BlockRetention {
    fn default() -> Self {
        DEFAULT_RETENTION
    }
}

/// Rough retained size of one block: one `Cell`-equivalent per retained column plus the plain cache.
fn retained_block_bytes(block: &BlockRecord) -> usize {
    let columns = usize::from(block.output_terminal_columns.unwrap_or(80).max(1));
    block
        .output
        .len()
        .saturating_mul(columns)
        .saturating_mul(nexus_domain::TERMINAL_CELL_BYTES)
        .saturating_add(block.plain_output_cache.as_deref().map_or(0, str::len))
}

#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)] // Public API: boxing Snapshot would be a breaking type change.
pub enum ProjectionEvent {
    Snapshot(ProjectionSnapshot),
    ProtocolWarning(String),
}

/// Semantic projection of the same byte stream consumed by the authoritative
/// terminal emulator. It tracks command lifecycle and a bounded textual
/// transcript, but never replaces the terminal grid.
pub struct ProjectionEngine {
    parser: Parser,
    performer: SemanticPerformer,
    retention: BlockRetention,
}

impl std::fmt::Debug for ProjectionEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectionEngine")
            .field("session_id", &self.performer.session_id)
            .field("status", &self.performer.snapshot.status)
            .field("generation", &self.performer.snapshot.generation)
            .field("blocks", &self.performer.snapshot.blocks.len())
            .finish_non_exhaustive()
    }
}

impl ProjectionEngine {
    #[must_use]
    pub fn new(
        session_id: SessionId,
        pane_id: PaneId,
        max_live_lines: usize,
        max_osc_payload_bytes: usize,
        allow_file_links: bool,
    ) -> Self {
        Self {
            parser: Parser::new(),
            performer: SemanticPerformer::new(
                session_id,
                pane_id,
                TranscriptLimits {
                    max_lines: max_live_lines.clamp(1, 1_000),
                    ..TranscriptLimits::default()
                },
                max_osc_payload_bytes.clamp(1_024, 1_048_576),
                allow_file_links,
            ),
            retention: DEFAULT_RETENTION,
        }
    }

    /// Override the completed-block retention budget (from `blocks.*` config).
    pub fn set_retention(&mut self, retention: BlockRetention) -> &mut Self {
        self.retention = BlockRetention {
            max_blocks: retention.max_blocks.max(1),
            max_output_bytes: retention.max_output_bytes.max(1),
        };
        self
    }

    /// Enable fallback detection of a fullscreen program for terminals whose pseudo-console
    /// rewrites the byte stream (Windows `ConPTY`). The native `?1049` signal is preferred and
    /// remains authoritative when it arrives.
    pub fn set_screen_takeover_detection(&mut self, enabled: bool) {
        self.performer.detect_screen_takeover = enabled;
    }

    #[must_use]
    pub fn with_defaults(session_id: SessionId, pane_id: PaneId, max_live_lines: usize) -> Self {
        Self::new(session_id, pane_id, max_live_lines, DEFAULT_OSC_LIMIT, true)
    }

    #[must_use]
    pub fn session_id(&self) -> SessionId {
        self.performer.session_id
    }

    pub fn advance(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.performer, bytes);
    }

    pub fn set_pane_kind(&mut self, pane_kind: PaneKind) {
        let remote = matches!(&pane_kind, PaneKind::Ssh { .. });
        let classic_remote = matches!(
            &pane_kind,
            PaneKind::Ssh {
                remote_mode: RemoteInteractionMode::Classic,
                ..
            }
        );
        self.performer.snapshot.pane_kind = pane_kind;
        // Pane identity is authoritative for whether the session is remote. OSC 7 can
        // refine the remote CWD later, but history/context scope must already be correct
        // before the first remote prompt marker arrives.
        self.performer.snapshot.cwd_is_remote = remote;
        if classic_remote {
            self.performer.snapshot.status = SessionStatus::Ready;
            self.performer.snapshot.interaction_mode = InteractionMode::ClassicTerminalFallback;
            self.performer.protocol_state = ProtocolState::AwaitingPrompt;
            self.performer.push_diagnostic(
                "Classic SSH session uses direct terminal capture; remote shell integration is not required"
                    .to_owned(),
            );
        }
        self.performer.bump_generation(true);
    }

    pub fn acknowledge_clipboard_request(&mut self, request_id: u64) {
        if self
            .performer
            .snapshot
            .clipboard_request
            .as_ref()
            .is_some_and(|request| request.id == request_id)
        {
            self.performer.snapshot.clipboard_request = None;
            self.performer.bump_generation(true);
        }
    }

    /// Completes startup when the shell did not emit a trusted integration
    /// marker. The terminal remains fully usable in classic mode.
    pub fn integration_timeout(&mut self) -> bool {
        if !matches!(
            self.performer.protocol_state,
            ProtocolState::WaitingForIntegration
        ) {
            return false;
        }
        self.performer.snapshot.status = SessionStatus::Ready;
        self.performer.snapshot.interaction_mode = InteractionMode::ClassicTerminalFallback;
        self.performer.protocol_state = ProtocolState::AwaitingPrompt;
        self.performer.push_diagnostic(
            "Shell integration handshake timed out; continuing in classic terminal mode".to_owned(),
        );
        self.performer.bump_generation(true);
        true
    }

    pub fn submit_command(&mut self, command: &PreparedCommand) -> BlockId {
        self.submit_command_with_history_policy(command, false)
    }

    pub fn submit_command_with_history_policy(
        &mut self,
        command: &PreparedCommand,
        private_submission: bool,
    ) -> BlockId {
        let mut block = BlockRecord::submitted(
            self.performer.session_id,
            self.performer.snapshot.pane_id,
            command.text().to_owned(),
            command.source(),
            self.performer.snapshot.cwd.clone(),
            self.performer.snapshot.visual_epoch,
        );
        block.flags.private_submission = private_submission;
        block.diagnostics.extend(
            command
                .warnings()
                .iter()
                .map(|warning| warning.message().to_owned()),
        );
        let id = block.id;
        self.performer.snapshot.blocks.push(block);
        self.performer.snapshot.active_block = Some(id);
        self.performer.protocol_state = ProtocolState::Submitted;
        self.performer.leave_synthetic_fullscreen();
        self.performer
            .set_lifecycle_mode(InteractionMode::InlinePassthrough);
        self.performer.bump_generation(true);
        id
    }

    pub fn record_empty_prompt(&mut self, source: CommandSource) -> BlockId {
        let mut block = BlockRecord::submitted(
            self.performer.session_id,
            self.performer.snapshot.pane_id,
            String::new(),
            source,
            self.performer.snapshot.cwd.clone(),
            self.performer.snapshot.visual_epoch,
        );
        block.mark_running(false);
        block.complete(Some(0), self.performer.snapshot.cwd.clone());
        let id = block.id;
        self.performer.snapshot.blocks.push(block);
        self.performer.snapshot.active_block = None;
        self.performer.protocol_state = ProtocolState::AwaitingPrompt;
        self.performer
            .set_lifecycle_mode(InteractionMode::NativePrompt);
        self.performer.bump_generation(true);
        id
    }

    pub fn fail_submission(&mut self, block_id: BlockId, reason: impl Into<String>) {
        if let Some(block) = self
            .performer
            .snapshot
            .blocks
            .iter_mut()
            .find(|block| block.id == block_id)
        {
            block.fail_submission();
        }
        if self.performer.snapshot.active_block == Some(block_id) {
            self.performer.snapshot.active_block = None;
            self.performer.protocol_state = ProtocolState::AwaitingPrompt;
        }
        self.performer.push_diagnostic(reason.into());
        self.performer.bump_generation(true);
    }

    pub fn mark_running_unconfirmed(&mut self, block_id: BlockId) -> bool {
        if self.performer.snapshot.active_block != Some(block_id) {
            return false;
        }
        let Some(block) = self
            .performer
            .snapshot
            .blocks
            .iter_mut()
            .find(|block| block.id == block_id)
        else {
            return false;
        };
        if !matches!(block.status, BlockStatus::Submitted) {
            return false;
        }
        block.mark_running(false);
        block.flags.metadata_unreliable = true;
        self.performer.protocol_state = ProtocolState::Running;
        self.performer.set_inline_mode_unless_alternate_capture();
        self.performer.push_diagnostic(
            "OSC 133;C was not received before the submit watchdog; execution continues with unconfirmed metadata"
                .to_owned(),
        );
        self.performer.bump_generation(true);
        true
    }

    /// Record that Ctrl+C was delivered to the foreground process, but keep
    /// the block and input-capture state alive until the shell reports the real
    /// lifecycle transition. This is essential for nested programs such as
    /// SSH, where Ctrl+C normally interrupts the remote foreground job without
    /// terminating the SSH client itself.
    pub fn note_interrupt_requested(&mut self) {
        if let Some(block) = self.performer.current_block_mut() {
            block.mark_interrupt_requested();
            self.performer.bump_generation(true);
        }
    }

    pub fn child_exited(&mut self, code: Option<i32>) {
        let cwd = self.performer.snapshot.cwd.clone();
        if let Some(block) = self.performer.current_block_mut()
            && !matches!(
                block.status,
                BlockStatus::Completed | BlockStatus::Interrupted
            )
        {
            block.complete(code, cwd);
        }
        self.performer.snapshot.status = SessionStatus::Exited;
        self.performer.snapshot.interaction_mode = InteractionMode::ClassicTerminalFallback;
        self.performer.snapshot.active_block = None;
        self.performer.clear_transient_agent_status();
        self.performer.protocol_state = ProtocolState::Disconnected;
        self.performer.bump_generation(true);
    }

    pub fn mark_failed(&mut self, message: impl Into<String>) {
        self.performer.snapshot.status = SessionStatus::Failed;
        self.performer.push_diagnostic(message.into());
        self.performer.bump_generation(true);
    }

    pub fn clear_visual_history(&mut self) {
        self.performer.clear_visual_history();
    }

    pub fn remove_block(&mut self, block_id: BlockId) {
        if let Some(block) = self
            .performer
            .snapshot
            .blocks
            .iter_mut()
            .find(|block| block.id == block_id)
        {
            block.flags.removed_from_timeline = true;
            // The flag hides the block; dropping the data is what actually frees memory. The UI
            // rebuilds its timeline from the visible snapshot on the same generation bump.
            block.output = Arc::new(Vec::new());
            block.plain_output_cache = None;
            block.output_start_line = block.output_total_lines;
            self.performer.bump_generation(true);
        }
    }

    /// Evict the oldest completed blocks until both retention limits hold.
    ///
    /// Returns how many blocks were dropped. Running blocks are never evicted: the active command
    /// still owns the cursor and its frozen output arrives at completion.
    pub fn enforce_retention(&mut self) -> usize {
        let mut total = self
            .performer
            .snapshot
            .blocks
            .iter()
            .map(retained_block_bytes)
            .sum::<usize>();
        let mut removed = 0usize;
        while self.performer.snapshot.blocks.len() > self.retention.max_blocks
            || total > self.retention.max_output_bytes
        {
            let Some(index) = self
                .performer
                .snapshot
                .blocks
                .iter()
                .position(|block| !block.is_running())
            else {
                break;
            };
            let freed = retained_block_bytes(&self.performer.snapshot.blocks[index]);
            self.performer.snapshot.blocks.remove(index);
            total = total.saturating_sub(freed);
            removed += 1;
        }
        if removed > 0 {
            self.performer.bump_generation(true);
        }
        removed
    }

    /// Bytes currently retained by completed-block output (diagnostics only).
    #[must_use]
    pub fn retained_output_bytes(&self) -> usize {
        self.performer
            .snapshot
            .blocks
            .iter()
            .map(retained_block_bytes)
            .sum()
    }

    #[must_use]
    pub fn retained_output_lines(&self) -> usize {
        self.performer
            .snapshot
            .blocks
            .iter()
            .map(|block| block.output.len())
            .sum::<usize>()
            .saturating_add(self.performer.startup_transcript.line_count())
    }

    /// The semantic parser intentionally has no live-output transcript in iteration 118.
    #[must_use]
    pub fn live_output_lines(&self) -> usize {
        if self.performer.snapshot.active_block.is_some() {
            0
        } else {
            self.performer.startup_transcript.line_count()
        }
    }

    /// Semantic/lifecycle snapshot. Ordinary running terminal cells intentionally do not flow
    /// through this object: the active block is painted from `TerminalSurfaceHandle`. A block's
    /// `output` becomes immutable only when the semantic lifecycle completes it.
    #[must_use]
    pub fn snapshot(&mut self) -> ProjectionSnapshot {
        if self.performer.snapshot.active_block.is_none() {
            self.performer.flush_startup_snapshot();
        }
        self.enforce_retention();
        self.performer
            .snapshot
            .bounded_clone(usize::MAX, usize::MAX)
    }

    /// Take terminal replies produced while parsing the last input bytes (for example the
    /// `OSC 7501` feature-detection answer). The session worker writes them back to the PTY.
    #[must_use]
    pub fn take_terminal_replies(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.performer.terminal_replies)
    }

    /// Apply an agent status reported out of band by the CLI (for example from an `OpenCode`
    /// plugin). `None` clears the current record. This shares the same snapshot field and
    /// lifecycle as `OSC 7501` reports from the PTY.
    pub fn apply_agent_status(&mut self, status: Option<AgentStatus>) {
        if self.performer.set_agent_status(status) {
            self.performer.bump_generation(true);
        }
    }

    #[must_use]
    pub fn active_block_id(&self) -> Option<BlockId> {
        self.performer.snapshot.active_block
    }

    /// Lifecycle status for the active semantic block. This is metadata only: terminal-cell
    /// coordinate boundaries are owned by the terminal-model worker and applied in PTY byte
    /// order, never inferred from this delayed semantic snapshot.
    #[must_use]
    pub fn active_block_status(&self) -> Option<BlockStatus> {
        let active = self.performer.snapshot.active_block?;
        self.performer
            .snapshot
            .blocks
            .iter()
            .find(|block| block.id == active)
            .map(|block| block.status)
    }

    /// Attach one immutable output snapshot captured from the authoritative terminal surface.
    /// This is the only normal running-block -> historical `StyledLine` materialization boundary.
    pub fn freeze_completed_output(
        &mut self,
        block_id: BlockId,
        output: Arc<Vec<StyledLine>>,
        output_start_line: usize,
        output_total_lines: usize,
        truncated_before: bool,
        terminal_columns: Option<u16>,
    ) -> bool {
        self.freeze_with(block_id, |block| {
            block.set_materialized_output(
                output,
                output_start_line,
                output_total_lines,
                truncated_before,
                terminal_columns,
            );
        })
    }

    /// Attach a bounded preview for a block whose complete body is in the durable output store.
    #[allow(clippy::too_many_arguments)]
    pub fn freeze_durable_output(
        &mut self,
        block_id: BlockId,
        preview: Arc<Vec<StyledLine>>,
        durable_start_line: usize,
        preview_start_line: usize,
        output_total_lines: usize,
        truncated_before: bool,
        terminal_columns: Option<u16>,
    ) -> bool {
        self.freeze_with(block_id, |block| {
            block.set_durable_output(
                preview,
                durable_start_line,
                preview_start_line,
                output_total_lines,
                truncated_before,
                terminal_columns,
            );
        })
    }

    fn freeze_with(&mut self, block_id: BlockId, update: impl FnOnce(&mut BlockRecord)) -> bool {
        let Some(block) = self
            .performer
            .snapshot
            .blocks
            .iter_mut()
            .find(|block| block.id == block_id)
        else {
            return false;
        };
        update(block);
        self.enforce_retention();
        self.performer.bump_generation(true);
        true
    }

    /// Clone one block record (output is `Arc`-backed) for metadata writes.
    #[must_use]
    pub fn block_record(&self, block_id: BlockId) -> Option<BlockRecord> {
        self.performer
            .snapshot
            .blocks
            .iter()
            .find(|block| block.id == block_id)
            .cloned()
    }

    /// Re-wrap every completed block's frozen output to `columns`, the way Warp eagerly
    /// reflows finished blocks when the window geometry changes. Returns how many blocks
    /// changed shape; blocks already at `columns`, legacy records without captured
    /// geometry, and empty/running blocks are skipped in constant time. When anything
    /// changed the projection generation moves so the UI resyncs its timeline.
    pub fn reflow_completed_outputs(&mut self, columns: u16) -> usize {
        let mut changed = 0usize;
        for block in &mut self.performer.snapshot.blocks {
            if block.is_running() || block.output.is_empty() {
                continue;
            }
            match block.output_terminal_columns {
                None => continue,
                Some(previous) if previous == columns => continue,
                Some(_) => {}
            }
            if block.reflow_output_to_columns(columns) {
                changed += 1;
            }
        }
        if changed > 0 {
            self.performer.bump_generation(true);
        }
        changed
    }

    /// Whether the verified shell integration advertises the private line-editor
    /// reset binding used before native-composer submissions. Classic/third-party
    /// shells must never receive that private key sequence.
    #[must_use]
    pub fn native_line_clear_supported(&self) -> bool {
        matches!(
            self.performer.snapshot.shell_integration.trust,
            IntegrationTrust::NexusVerified
        ) && self.performer.snapshot.shell_integration.session_matches
            && self
                .performer
                .snapshot
                .shell_integration
                .capabilities
                .contains("line-clear")
            && self
                .performer
                .snapshot
                .shell_integration
                .shell
                .as_deref()
                .is_some_and(|shell| matches!(shell, "zsh" | "bash"))
    }

    #[must_use]
    pub fn bracketed_paste_enabled(&self) -> bool {
        self.performer.snapshot.modes.bracketed_paste
    }

    /// Semantic observation of DEC synchronized-output mode (CSI ? 2026 h/l). The session
    /// performs raw-byte framing before this observer and applies released bytes to the single
    /// authoritative terminal surface; this flag is metadata only.
    #[must_use]
    pub fn synchronized_output_active(&self) -> bool {
        self.performer.snapshot.modes.synchronized_output
    }

    pub fn take_critical_dirty(&mut self) -> bool {
        std::mem::take(&mut self.performer.critical_dirty)
    }

    /// Printable cells emitted since the most recent trusted OSC 133;A marker.
    /// Reset only by a trusted prompt start, so a batch that completes a block
    /// without a fresh A still reports a stale accumulation that cannot match the
    /// live cursor column — keeping the freeze-time clamp inert exactly where it
    /// must not fire (e.g. commands whose output lacks a trailing newline).
    #[must_use]
    pub fn prompt_cells_since_marker(&self) -> usize {
        self.performer.prompt_cells_since_marker
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum ProtocolState {
    #[default]
    WaitingForIntegration,
    AwaitingPrompt,
    Prompt,
    Submitted,
    Running,
    Disconnected,
    Desynchronized,
}

#[allow(clippy::struct_excessive_bools)]
struct SemanticPerformer {
    session_id: SessionId,
    snapshot: ProjectionSnapshot,
    startup_transcript: TranscriptBuffer,
    protocol_state: ProtocolState,
    in_prompt: bool,
    in_command_echo: bool,
    max_osc_payload_bytes: usize,
    allow_file_links: bool,
    authorized_standard_marker: Option<String>,
    critical_dirty: bool,
    prompt_cells_since_marker: usize,
    /// Windows `ConPTY` consumes a fullscreen program's `DECSET ?1049` and repaints the visible
    /// rows instead. The client therefore never receives the alternate-screen signal even though
    /// the program owns the display. When enabled, a hidden cursor followed by absolute row
    /// addressing is treated as a screen takeover and the pane switches to capture mode until
    /// the next prompt marker.
    detect_screen_takeover: bool,
    terminal_replies: Vec<Vec<u8>>,
    synthetic_fullscreen_active: bool,
    saw_hidden_cursor: bool,
    absolute_cursor_moves: u32,
    saw_full_screen_erase: bool,
}

impl SemanticPerformer {
    fn new(
        session_id: SessionId,
        pane_id: PaneId,
        limits: TranscriptLimits,
        max_osc_payload_bytes: usize,
        allow_file_links: bool,
    ) -> Self {
        Self {
            session_id,
            snapshot: ProjectionSnapshot::empty(pane_id),
            startup_transcript: TranscriptBuffer::new(TranscriptLimits {
                max_lines: 1_000,
                ..limits
            }),
            protocol_state: ProtocolState::WaitingForIntegration,
            in_prompt: false,
            in_command_echo: false,
            max_osc_payload_bytes,
            allow_file_links,
            authorized_standard_marker: None,
            critical_dirty: true,
            prompt_cells_since_marker: 0,
            detect_screen_takeover: false,
            terminal_replies: Vec::new(),
            synthetic_fullscreen_active: false,
            saw_hidden_cursor: false,
            absolute_cursor_moves: 0,
            saw_full_screen_erase: false,
        }
    }

    fn bump_generation(&mut self, critical: bool) {
        self.snapshot.generation = self.snapshot.generation.wrapping_add(1);
        self.critical_dirty |= critical;
    }

    fn push_diagnostic(&mut self, message: String) {
        if self.snapshot.diagnostics.len() >= MAX_DIAGNOSTICS {
            self.snapshot.diagnostics.remove(0);
        }
        self.snapshot.diagnostics.push(message);
    }

    fn current_block_mut(&mut self) -> Option<&mut BlockRecord> {
        let id = self.snapshot.active_block?;
        self.snapshot.blocks.iter_mut().find(|block| block.id == id)
    }

    /// Apply a shell-lifecycle mode change without destroying an active alternate screen.
    ///
    /// `ConPTY` delivers the trusted `OSC 133` markers ahead of the screen rows they describe.
    /// A TUI startup sequence is therefore `C` (command started) → `ESC[?1049h` on a normal
    /// stream, but `ESC[?1049h` → `C` on Windows. Letting `C` write `InlinePassthrough`
    /// unconditionally demoted the just-entered alternate screen and left a fullscreen program
    /// painted as a scrolling block. Lifecycle markers may select a prompt mode only while no
    /// alternate screen owns the display; the explicit `?1049l` is what leaves it.
    fn set_lifecycle_mode(&mut self, mode: InteractionMode) {
        if matches!(
            self.snapshot.interaction_mode,
            InteractionMode::AlternateScreenCapture
        ) {
            // A real alternate screen is left only by its explicit `?1049l`; prompt and command
            // markers must not demote it. A synthetic Windows capture has no such sequence, so
            // the next prompt marker is what ends it.
            if self.synthetic_fullscreen_active && matches!(mode, InteractionMode::NativePrompt) {
                self.leave_synthetic_fullscreen();
                self.snapshot.interaction_mode = mode;
            }
            return;
        }
        self.snapshot.interaction_mode = mode;
    }

    fn reset_screen_takeover_evidence(&mut self) {
        self.saw_hidden_cursor = false;
        self.absolute_cursor_moves = 0;
        self.saw_full_screen_erase = false;
    }

    fn leave_synthetic_fullscreen(&mut self) {
        if self.synthetic_fullscreen_active {
            self.synthetic_fullscreen_active = false;
            self.snapshot.modes.alternate_screen = false;
            self.snapshot.interaction_mode = InteractionMode::InlinePassthrough;
            self.reset_screen_takeover_evidence();
        }
    }

    /// Windows `ConPTY` never forwards `?1049`, but it does forward the repaint of the program's
    /// screen: a hidden cursor, a home/absolute cursor move and line erases. Those three
    /// together mean the program took over the display rather than appending rows, which is the
    /// exact presentation contract of the alternate screen.
    fn maybe_detect_screen_takeover(&mut self) {
        if !self.detect_screen_takeover
            || self.synthetic_fullscreen_active
            || self.snapshot.modes.alternate_screen
            || self.snapshot.active_block.is_none()
            || !matches!(self.protocol_state, ProtocolState::Running)
        {
            return;
        }
        if self.saw_hidden_cursor && (self.absolute_cursor_moves >= 1 || self.saw_full_screen_erase)
        {
            self.synthetic_fullscreen_active = true;
            self.snapshot.modes.alternate_screen = true;
            self.snapshot.interaction_mode = InteractionMode::AlternateScreenCapture;
            if let Some(block) = self.current_block_mut() {
                block.flags.used_alternate_screen = true;
                block.flags.interactive = true;
            }
            self.push_diagnostic(
                "Detected a fullscreen program from the screen-takeover stream (ConPTY strips ?1049)"
                    .to_owned(),
            );
            self.bump_generation(true);
        }
    }

    fn startup_output_buffer(&mut self) -> Option<&mut TranscriptBuffer> {
        self.snapshot
            .active_block
            .is_none()
            .then_some(&mut self.startup_transcript)
    }

    fn flush_startup_snapshot(&mut self) {
        self.snapshot.startup_lines = self
            .startup_transcript
            .styled_tail_lines(MAX_STARTUP_SNAPSHOT_LINES);
    }

    fn apply_verified_shell_width_policy(&mut self, shell: Option<&str>) {
        let Some(shell) = shell else {
            return;
        };
        let policy = if shell.eq_ignore_ascii_case("zsh") {
            TerminalWidthPolicy::ZshCompatible
        } else {
            TerminalWidthPolicy::StandardEmojiPresentation
        };
        self.startup_transcript.set_width_policy(policy);
    }

    fn handle_osc(&mut self, params: &[&[u8]]) {
        let total = params.iter().map(|value| value.len()).sum::<usize>();
        if total > self.max_osc_payload_bytes {
            self.push_diagnostic(format!(
                "OSC payload rejected: {total} bytes exceeds {} byte policy",
                self.max_osc_payload_bytes
            ));
            self.bump_generation(false);
            return;
        }
        let Some(command) = params
            .first()
            .and_then(|value| std::str::from_utf8(value).ok())
        else {
            return;
        };
        match command {
            "133" => self.handle_osc_133(params),
            "633" => self.handle_osc_633(params),
            "7501" => self.handle_osc_7501(params),
            "7" => self.handle_osc_7(params),
            "8" => self.handle_osc_8(params),
            "0" | "1" | "2" => {
                if let Some(value) = params
                    .get(1)
                    .and_then(|value| std::str::from_utf8(value).ok())
                {
                    self.snapshot.title = Some(value.chars().take(512).collect());
                    self.bump_generation(true);
                }
            }
            "52" => self.handle_osc_52(params),
            _ => {}
        }
    }

    fn handle_osc_633(&mut self, params: &[&[u8]]) {
        let fields = params
            .iter()
            .skip(1)
            .filter_map(|value| std::str::from_utf8(value).ok())
            .collect::<Vec<_>>();
        if fields.first().copied() != Some("Nexus") {
            return;
        }
        let mut session = None;
        let mut version = None;
        let mut shell = None;
        let mut remote_platform = None;
        let mut event = None;
        let mut capabilities = BTreeSet::new();
        let mut capabilities_present = false;
        let mut catalog_kind = None;
        let mut catalog_mode = None;
        let mut catalog_final = None;
        let mut catalog_batch = None;
        let mut catalog_batch_final = None;
        let mut catalog_values = Vec::new();
        let mut line = None;
        for field in fields.iter().skip(1) {
            let Some((key, value)) = field.split_once('=') else {
                continue;
            };
            match key {
                "session" => session = Some(value),
                "version" => version = Some(value),
                "shell" => shell = Some(value),
                "platform" => remote_platform = sanitize_remote_platform(value),
                "event" => event = Some(value),
                "caps" => {
                    capabilities_present = true;
                    capabilities.extend(value.split(',').filter_map(sanitize_catalog_value));
                }
                "catalog" => catalog_kind = Some(value),
                "mode" if matches!(value, "replace" | "append") => catalog_mode = Some(value),
                "final" => catalog_final = Some(value != "0"),
                "batch" => catalog_batch = Some(value != "0"),
                "batch_final" => catalog_batch_final = Some(value != "0"),
                "line" => line = Some(value),
                "values" => {
                    catalog_values.extend(
                        value
                            .split(',')
                            .filter_map(sanitize_catalog_value)
                            .take(MAX_CATALOG_ITEMS),
                    );
                }
                _ => {}
            }
        }
        let expected_session = self.session_id.to_string();
        let matches = session.is_some_and(|value| value == expected_session);
        if !matches {
            self.push_diagnostic(
                "Ignored Nexus private marker for a different or missing session identifier"
                    .to_owned(),
            );
            if let Some(block) = self.current_block_mut() {
                block.flags.metadata_unreliable = true;
            }
            self.bump_generation(false);
            return;
        }
        // A session-matched Nexus private marker is the first trusted point at which shell
        // compatibility may affect terminal cell geometry. Apply the policy immediately for
        // subsequent bytes, including bootstrap output, but never reflow already retained rows.
        self.apply_verified_shell_width_policy(shell);
        // A line report is the remote Readline buffer answered only after a completion request.
        // It is accepted only from the verified session; it never influences command metadata
        // and never grants trust on its own.
        if event == Some("line") {
            if matches!(
                self.snapshot.shell_integration.trust,
                IntegrationTrust::NexusVerified
            ) && let Some(decoded) = line.and_then(decode_line_report)
            {
                self.snapshot.shell_integration.line_report = Some(decoded);
                self.snapshot.shell_integration.line_report_generation = self
                    .snapshot
                    .shell_integration
                    .line_report_generation
                    .wrapping_add(1);
                self.bump_generation(true);
            }
            return;
        }
        if let Some(stage) = event.filter(|value| value.starts_with("bootstrap-")) {
            tracing::info!(
                %self.session_id,
                stage,
                shell = shell.unwrap_or("unknown"),
                integration_version = version.unwrap_or("unknown"),
                "shell bootstrap stage reached"
            );
            return;
        }

        let protocol_event = event.filter(|value| matches!(*value, "A" | "B" | "C" | "D"));
        if protocol_event.is_some() || catalog_kind.is_some() {
            self.snapshot.shell_integration.detected = true;
            self.snapshot.shell_integration.session_matches = true;
            self.snapshot.shell_integration.version = version.map(ToOwned::to_owned);
            self.snapshot.shell_integration.shell = shell.map(ToOwned::to_owned);
            if remote_platform.is_some() {
                self.snapshot.shell_integration.remote_platform = remote_platform;
            }
            if capabilities_present {
                self.snapshot.shell_integration.capabilities = capabilities;
            }
            self.snapshot.shell_integration.trust = IntegrationTrust::NexusVerified;
            self.snapshot.status = SessionStatus::Ready;
        }
        if let Some(event) = protocol_event {
            self.authorized_standard_marker = Some(event.to_owned());
        }
        if let Some(kind) = catalog_kind {
            let mode = catalog_mode.unwrap_or("replace");
            let target = match kind {
                "aliases" => Some(&mut self.snapshot.shell_catalog.aliases),
                "functions" => Some(&mut self.snapshot.shell_catalog.functions),
                "builtins" => Some(&mut self.snapshot.shell_catalog.builtins),
                "env" => Some(&mut self.snapshot.shell_catalog.environment_names),
                _ => None,
            };
            if let Some(target) = target {
                if mode == "replace" {
                    target.clear();
                }
                target.extend(catalog_values);
                if catalog_final != Some(false) {
                    target.sort();
                    target.dedup();
                    target.truncate(MAX_CATALOG_ITEMS);
                }
            }

            // Chunked frames stay projection-local. Nexus v2 may additionally mark the four
            // catalog kinds as one batch: aliases/functions/builtins are finalized in place but
            // do not publish UI generations; the final env frame atomically exposes the complete
            // catalog. Legacy integrations without batch markers keep the historical per-kind
            // commit behavior.
            if catalog_final == Some(false) {
                return;
            }
            if catalog_batch == Some(true) && catalog_batch_final != Some(true) {
                return;
            }
            self.snapshot.shell_integration.catalog_generation = self
                .snapshot
                .shell_integration
                .catalog_generation
                .wrapping_add(1);
            tracing::debug!(
                target: "nexus::composer_semantics",
                catalog_kind = kind,
                alias_count = self.snapshot.shell_catalog.aliases.len(),
                function_count = self.snapshot.shell_catalog.functions.len(),
                builtin_count = self.snapshot.shell_catalog.builtins.len(),
                environment_count = self.snapshot.shell_catalog.environment_names.len(),
                catalog_generation = self.snapshot.shell_integration.catalog_generation,
                batched = catalog_batch == Some(true),
                "shell catalog generation committed"
            );
        }
        self.bump_generation(true);
    }

    fn set_agent_status(&mut self, status: Option<AgentStatus>) -> bool {
        if self.snapshot.agent_status == status {
            return false;
        }
        self.snapshot.agent_status = status;
        true
    }

    fn clear_transient_agent_status(&mut self) {
        if self
            .snapshot
            .agent_status
            .as_ref()
            .is_some_and(|status| matches!(status.state, AgentState::Working | AgentState::Blocked))
        {
            self.snapshot.agent_status = None;
        }
    }

    /// `OSC 7501; pairs ST` — Program Status (Rex compatible). Supported keys: `state`, `app`,
    /// `kind`, `progress`, `title` (base64 UTF-8), `msg` (base64 UTF-8), `session_id`. `state=clear`
    /// removes the record. `OSC 7501;?` answers the feature query. Unknown states are ignored
    /// instead of being treated as `idle`.
    fn handle_osc_7501(&mut self, params: &[&[u8]]) {
        let raw = params
            .iter()
            .skip(1)
            .filter_map(|value| std::str::from_utf8(value).ok())
            .collect::<Vec<_>>()
            .join(";");
        let raw = raw.trim();
        if raw == "?" {
            self.terminal_replies.push(
                b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\"
                    .to_vec(),
            );
            return;
        }
        if raw.is_empty() {
            return;
        }
        let mut next = self.snapshot.agent_status.clone().unwrap_or_default();
        let mut clear = false;
        let mut changed = false;
        for pair in raw.split(':') {
            let Some((key, value)) = pair.split_once('=') else {
                continue;
            };
            match key {
                "state" => match value {
                    "clear" => clear = true,
                    other => match AgentState::parse(other) {
                        Some(state) => {
                            next.state = state;
                            changed = true;
                        }
                        None => return,
                    },
                },
                "app" => {
                    next.app = non_empty_limited(value, 64);
                    changed = true;
                }
                "kind" => {
                    next.kind = non_empty_limited(value, 32);
                    changed = true;
                }
                "progress" => {
                    next.progress = value.parse::<u8>().ok().map(|value| value.min(100));
                    changed = true;
                }
                "title" => {
                    next.title = decode_7501_text(value, 256);
                    changed = true;
                }
                "msg" => {
                    next.message = decode_7501_text(value, 512);
                    changed = true;
                }
                "session_id" | "session" => {
                    next.session_id = non_empty_limited(value, 128);
                    changed = true;
                }
                _ => {}
            }
        }
        if clear {
            if self.set_agent_status(None) {
                self.bump_generation(true);
            }
            return;
        }
        if changed {
            self.snapshot.agent_status = Some(next);
            self.bump_generation(true);
        }
    }

    fn handle_osc_133(&mut self, params: &[&[u8]]) {
        let marker = params
            .get(1)
            .and_then(|value| std::str::from_utf8(value).ok())
            .unwrap_or_default();
        if !matches!(marker, "A" | "B" | "C" | "D") {
            self.push_diagnostic(format!("Unknown OSC 133 marker: {marker:?}"));
            self.bump_generation(false);
            return;
        }

        if matches!(
            self.snapshot.shell_integration.trust,
            IntegrationTrust::NexusVerified
        ) {
            if self.authorized_standard_marker.as_deref() != Some(marker) {
                // Ignore likely nested/forged markers while preserving terminal correctness.
                self.push_diagnostic(format!(
                    "Ignored OSC 133 {marker}: missing matching Nexus session marker"
                ));
                if self.snapshot.active_block.is_some()
                    && let Some(block) = self.current_block_mut()
                {
                    block.flags.metadata_unreliable = true;
                }
                self.bump_generation(false);
                return;
            }
            self.authorized_standard_marker = None;
        } else {
            // Third-party OSC 133 may provide visual marks, but it cannot grant
            // native-editor authority. This is especially important for SSH,
            // tmux and nested shells where the byte stream is untrusted.
            self.snapshot.shell_integration.detected = true;
            self.snapshot.shell_integration.trust = IntegrationTrust::ThirdPartyOsc133;
            self.snapshot.status = SessionStatus::Ready;
            self.snapshot.interaction_mode = InteractionMode::ClassicTerminalFallback;
            self.push_diagnostic(format!(
                "Observed advisory OSC 133 {marker}; native prompt remains disabled until a matching Nexus session marker is received"
            ));
            self.bump_generation(false);
            return;
        }
        self.snapshot.status = SessionStatus::Ready;

        match marker {
            "A" => self.prompt_start(),
            "B" => self.prompt_ready(),
            "C" => self.command_started(),
            "D" => {
                let exit_code = params
                    .get(2)
                    .and_then(|value| std::str::from_utf8(value).ok())
                    .and_then(|value| value.parse::<i32>().ok());
                self.command_finished(exit_code);
            }
            _ => unreachable!(),
        }
        self.bump_generation(true);
    }

    fn prompt_start(&mut self) {
        // A trusted prompt start defines a fresh cell-counting window. The surface
        // compares this count with the live cursor column at freeze time to decide
        // whether the row under the cursor is purely the new prompt's text.
        self.prompt_cells_since_marker = 0;
        if matches!(
            self.protocol_state,
            ProtocolState::Running | ProtocolState::Submitted
        ) {
            self.finish_active_block(None, true);
        }
        self.in_prompt = true;
        self.in_command_echo = false;
        self.clear_transient_agent_status();
        self.protocol_state = ProtocolState::Prompt;
        self.set_lifecycle_mode(InteractionMode::NativePrompt);
    }

    fn prompt_ready(&mut self) {
        if !matches!(
            self.protocol_state,
            ProtocolState::Prompt
                | ProtocolState::AwaitingPrompt
                | ProtocolState::WaitingForIntegration
        ) {
            self.mark_desynchronized("OSC 133 B arrived outside prompt state");
        }
        self.in_prompt = false;
        self.in_command_echo = true;
        self.protocol_state = ProtocolState::Prompt;
        self.set_lifecycle_mode(InteractionMode::NativePrompt);
    }

    fn command_started(&mut self) {
        if !matches!(
            self.protocol_state,
            ProtocolState::Submitted | ProtocolState::Prompt
        ) {
            self.mark_desynchronized("OSC 133 C arrived without a submitted command");
        }
        self.in_prompt = false;
        self.in_command_echo = false;
        self.reset_screen_takeover_evidence();
        if let Some(block) = self.current_block_mut() {
            block.mark_running(true);
        }
        self.protocol_state = ProtocolState::Running;
        self.set_lifecycle_mode(InteractionMode::InlinePassthrough);
    }

    fn command_finished(&mut self, exit_code: Option<i32>) {
        if !matches!(
            self.protocol_state,
            ProtocolState::Running | ProtocolState::Submitted | ProtocolState::Desynchronized
        ) {
            self.mark_desynchronized("OSC 133 D arrived without an active command");
        }
        self.finish_active_block(exit_code, false);
        self.leave_synthetic_fullscreen();
        self.protocol_state = ProtocolState::AwaitingPrompt;
    }

    fn finish_active_block(&mut self, exit_code: Option<i32>, unreliable: bool) {
        let cwd = self.snapshot.cwd.clone();
        if let Some(block) = self.current_block_mut()
            && !matches!(
                block.status,
                BlockStatus::Completed | BlockStatus::Interrupted
            )
        {
            block.flags.metadata_unreliable |= unreliable;
            block.complete(exit_code, cwd);
        }
        self.snapshot.active_block = None;
    }

    fn mark_desynchronized(&mut self, message: &str) {
        self.protocol_state = ProtocolState::Desynchronized;
        self.snapshot.shell_integration.trust = IntegrationTrust::Desynchronized;
        if let Some(block) = self.current_block_mut() {
            block.flags.metadata_unreliable = true;
            block.flags.desynchronized = true;
        }
        self.push_diagnostic(message.to_owned());
    }

    fn handle_osc_52(&mut self, params: &[&[u8]]) {
        let selection = params
            .get(1)
            .and_then(|value| std::str::from_utf8(value).ok())
            .unwrap_or("c")
            .chars()
            .take(16)
            .collect::<String>();
        let Some(encoded) = params
            .get(2)
            .and_then(|value| std::str::from_utf8(value).ok())
        else {
            self.push_diagnostic("Rejected malformed OSC 52 request".to_owned());
            return;
        };
        if encoded == "?" {
            self.push_diagnostic("OSC 52 clipboard reads are not supported".to_owned());
            return;
        }
        let Ok(decoded) = BASE64.decode(encoded.as_bytes()) else {
            self.push_diagnostic("Rejected invalid OSC 52 base64 payload".to_owned());
            return;
        };
        if decoded.len() > self.max_osc_payload_bytes {
            self.push_diagnostic("Rejected oversized OSC 52 clipboard payload".to_owned());
            return;
        }
        let Ok(text) = String::from_utf8(decoded) else {
            self.push_diagnostic("Rejected non-UTF-8 OSC 52 clipboard payload".to_owned());
            return;
        };
        let id = self.snapshot.generation.wrapping_add(1);
        self.snapshot.clipboard_request = Some(nexus_domain::ClipboardRequest {
            id,
            selection,
            text,
        });
        self.bump_generation(true);
    }

    fn handle_osc_8(&mut self, params: &[&[u8]]) {
        let uri = params
            .get(2)
            .and_then(|value| std::str::from_utf8(value).ok())
            .unwrap_or_default();
        if uri.is_empty() {
            if let Some(buffer) = self.startup_output_buffer() {
                buffer.set_hyperlink(None);
            }
            return;
        }
        let accepted = Url::parse(uri).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https" | "mailto")
                || (url.scheme() == "file" && self.allow_file_links)
        });
        if accepted {
            if let Some(buffer) = self.startup_output_buffer() {
                buffer.set_hyperlink(Some(uri.chars().take(2_048).collect()));
            }
        } else {
            self.push_diagnostic("Rejected unsupported OSC 8 hyperlink".to_owned());
        }
        self.bump_generation(false);
    }

    fn handle_osc_7(&mut self, params: &[&[u8]]) {
        let Some(raw) = params
            .get(1)
            .and_then(|value| std::str::from_utf8(value).ok())
        else {
            return;
        };
        let Some((path, _uri_looks_remote)) = decode_file_uri(raw) else {
            self.push_diagnostic("Rejected malformed OSC 7 working directory".to_owned());
            self.bump_generation(false);
            return;
        };
        // A local zsh commonly emits `$HOST`, while the GUI process may not have a
        // matching HOSTNAME environment variable. Pane identity is authoritative here:
        // local panes must not be misclassified as remote merely because hostnames differ.
        let remote = matches!(self.snapshot.pane_kind, PaneKind::Ssh { .. });
        self.snapshot.cwd_is_remote = remote;
        self.snapshot.cwd = Some(path.clone());
        self.snapshot.remote_cwd_confidence = if remote {
            if matches!(
                self.snapshot.shell_integration.trust,
                IntegrationTrust::NexusVerified
            ) {
                RemoteCwdConfidence::VerifiedByNexusIntegration
            } else {
                RemoteCwdConfidence::Osc7Advisory
            }
        } else {
            RemoteCwdConfidence::Unknown
        };
        if let Some(block) = self.current_block_mut() {
            block.cwd_after = Some(path);
            block.flags.remote_context = remote;
        }
        self.bump_generation(true);
    }

    fn set_private_mode(&mut self, params: &[u16], enabled: bool) {
        for param in params {
            match *param {
                1 => self.snapshot.modes.application_cursor = enabled,
                47 | 1047 | 1049 => {
                    if !enabled {
                        self.leave_synthetic_fullscreen();
                    }
                    self.synthetic_fullscreen_active = false;
                    self.snapshot.modes.alternate_screen = enabled;
                    self.snapshot.interaction_mode = if enabled {
                        InteractionMode::AlternateScreenCapture
                    } else if self.snapshot.active_block.is_some() {
                        InteractionMode::InlinePassthrough
                    } else if self.snapshot.shell_integration.detected {
                        InteractionMode::NativePrompt
                    } else {
                        InteractionMode::ClassicTerminalFallback
                    };
                    if let Some(block) = self.current_block_mut() {
                        block.flags.used_alternate_screen = true;
                        block.flags.interactive = true;
                    }
                }
                25 => {
                    self.snapshot.modes.cursor_visible = enabled;
                    if !enabled
                        && self.detect_screen_takeover
                        && self.snapshot.active_block.is_some()
                        && matches!(self.protocol_state, ProtocolState::Running)
                    {
                        self.saw_hidden_cursor = true;
                    }
                }
                66 => self.snapshot.modes.application_keypad = enabled,
                1000 | 1002 | 1003 | 1006 => {
                    if *param == 1006 {
                        self.snapshot.modes.mouse_sgr = enabled;
                    } else {
                        let requested = match *param {
                            1003 => MouseTracking::Motion,
                            1002 => MouseTracking::Drag,
                            _ => MouseTracking::Click,
                        };
                        if enabled {
                            self.snapshot.modes.mouse_tracking = requested;
                        } else if self.snapshot.modes.mouse_tracking == requested {
                            // Only the mode the program actually asked for can turn reporting
                            // off; a broader reset it never used leaves the narrow one alone.
                            self.snapshot.modes.mouse_tracking = MouseTracking::Off;
                        }
                        self.snapshot.modes.mouse_reporting =
                            self.snapshot.modes.mouse_tracking.reports();
                    }
                }
                1004 => self.snapshot.modes.focus_reporting = enabled,
                2004 => self.snapshot.modes.bracketed_paste = enabled,
                2026 => self.snapshot.modes.synchronized_output = enabled,
                _ => {}
            }
        }
        self.bump_generation(true);
    }

    fn clear_visual_history(&mut self) {
        for block in &mut self.snapshot.blocks {
            block.flags.removed_from_timeline = true;
            // Clearing history has to release the frozen output, not just hide it: the old flag
            // kept every byte reachable for the lifetime of the session.
            block.output = Arc::new(Vec::new());
            block.plain_output_cache = None;
            block.output_start_line = block.output_total_lines;
        }
        self.snapshot.visual_epoch = self.snapshot.visual_epoch.wrapping_add(1);
        self.bump_generation(true);
    }

    /// An unconfirmed-running transition downgrades the trusted prompt flow to inline
    /// passthrough, but an alternate-screen app owns the display regardless of command
    /// metadata: TUIs emit ordinary output (including full-screen erases) immediately
    /// after DECSET ?47/?1047/?1049, and that output must not demote the capture mode.
    fn set_inline_mode_unless_alternate_capture(&mut self) {
        if !matches!(
            self.snapshot.interaction_mode,
            InteractionMode::AlternateScreenCapture
        ) {
            self.snapshot.interaction_mode = InteractionMode::InlinePassthrough;
        }
    }

    fn ensure_unconfirmed_running_for_output(&mut self) {
        if matches!(self.protocol_state, ProtocolState::Submitted) {
            if let Some(block) = self.current_block_mut() {
                block.mark_running(false);
                block.flags.metadata_unreliable = true;
            }
            self.protocol_state = ProtocolState::Running;
            self.in_command_echo = false;
            self.set_inline_mode_unless_alternate_capture();
            self.bump_generation(true);
        }
    }
}

impl Perform for SemanticPerformer {
    fn print(&mut self, character: char) {
        // Counted before the prompt/echo early return: the freeze-time prompt-row
        // clamp needs cells from every context, including prompt redraws after a
        // trusted A marker.
        self.prompt_cells_since_marker += 1;
        if self.in_prompt || self.in_command_echo {
            return;
        }
        self.ensure_unconfirmed_running_for_output();
        // Running cells belong exclusively to the authoritative alacritty terminal surface.
        // Only pre-block/startup output is retained by this metadata parser.
        if let Some(buffer) = self.startup_output_buffer() {
            buffer.print(character);
            self.bump_generation(false);
        }
    }

    fn execute(&mut self, byte: u8) {
        if self.in_prompt || self.in_command_echo {
            return;
        }
        self.ensure_unconfirmed_running_for_output();
        let Some(buffer) = self.startup_output_buffer() else {
            return;
        };
        match byte {
            b'\n' | 0x0b | 0x0c => buffer.line_feed(),
            b'\r' => buffer.carriage_return(),
            0x08 => buffer.backspace(),
            b'\t' => buffer.tab(),
            _ => return,
        }
        self.bump_generation(false);
    }

    fn hook(&mut self, _params: &Params, _intermediates: &[u8], _ignore: bool, _action: char) {}
    fn put(&mut self, _byte: u8) {}
    fn unhook(&mut self) {}

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        self.handle_osc(params);
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], _ignore: bool, action: char) {
        let values = param_values(params);
        let private = intermediates.contains(&b'?');
        if private && matches!(action, 'h' | 'l') {
            self.set_private_mode(&values, action == 'h');
            return;
        }
        if self.in_prompt || self.in_command_echo {
            return;
        }
        self.ensure_unconfirmed_running_for_output();

        if matches!(action, 'H' | 'f') && self.detect_screen_takeover {
            self.absolute_cursor_moves = self.absolute_cursor_moves.saturating_add(1);
            self.maybe_detect_screen_takeover();
        }

        // Full-display clear is semantic because Nexus intentionally mirrors the terminal's
        // visual-history clear into block visibility. All other active cursor/style operations
        // are already represented by the authoritative terminal model and are ignored here.
        if self.snapshot.active_block.is_some() {
            if action == 'J' {
                let mode = values.first().copied().unwrap_or(0);
                if matches!(mode, 2 | 3) && !self.snapshot.modes.alternate_screen {
                    if self.detect_screen_takeover {
                        self.saw_full_screen_erase = true;
                        self.maybe_detect_screen_takeover();
                    }
                    if !self.snapshot.modes.alternate_screen {
                        self.clear_visual_history();
                    }
                }
            }
            return;
        }

        let first = values.first().copied().unwrap_or(1).max(1) as usize;
        let Some(buffer) = self.startup_output_buffer() else {
            return;
        };
        match action {
            'A' => buffer.cursor_up(first),
            'B' => buffer.cursor_down(first),
            'C' => buffer.cursor_forward(first),
            'D' => buffer.cursor_back(first),
            'E' => {
                buffer.cursor_down(first);
                buffer.carriage_return();
            }
            'F' => {
                buffer.cursor_up(first);
                buffer.carriage_return();
            }
            'G' => buffer.cursor_position(1, first),
            'H' | 'f' => {
                let row = values.first().copied().unwrap_or(1).max(1) as usize;
                let col = values.get(1).copied().unwrap_or(1).max(1) as usize;
                buffer.cursor_position(row, col);
            }
            'J' => buffer.erase_in_display(values.first().copied().unwrap_or(0)),
            'K' => buffer.erase_in_line(values.first().copied().unwrap_or(0)),
            'm' => buffer.apply_sgr(&values),
            's' => buffer.save_cursor(),
            'u' => buffer.restore_cursor(),
            'n' => {}
            _ => return,
        }
        self.bump_generation(false);
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], _ignore: bool, byte: u8) {
        if self.in_prompt || self.in_command_echo || self.snapshot.active_block.is_some() {
            return;
        }
        let Some(buffer) = self.startup_output_buffer() else {
            return;
        };
        match (intermediates, byte) {
            (_, b'7') => buffer.save_cursor(),
            (_, b'8') => buffer.restore_cursor(),
            (_, b'c') => buffer.reset_style(),
            _ => return,
        }
        self.bump_generation(false);
    }
}

fn param_values(params: &Params) -> Vec<u16> {
    params
        .iter()
        .map(|subparams| subparams.first().copied().unwrap_or(0))
        .collect()
}

fn non_empty_limited(value: &str, limit: usize) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        None
    } else {
        Some(value.chars().take(limit).collect())
    }
}

fn decode_7501_text(value: &str, limit: usize) -> Option<String> {
    let decoded = BASE64
        .decode(value)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_else(|| value.to_owned());
    let clean: String = decoded
        .chars()
        .filter(|character| !character.is_control())
        .take(limit)
        .collect();
    let clean = clean.trim();
    if clean.is_empty() {
        None
    } else {
        Some(clean.to_owned())
    }
}

fn decode_file_uri(raw: &str) -> Option<(PathBuf, bool)> {
    let url = Url::parse(raw).ok()?;
    if url.scheme() != "file" {
        return None;
    }
    let host = url.host_str().unwrap_or_default();
    let local_host = std::env::var("HOSTNAME").unwrap_or_default();
    let remote = !host.is_empty()
        && host != "localhost"
        && host != "127.0.0.1"
        && (local_host.is_empty() || host != local_host);
    // A path reported by a remote shell belongs to that host, not to this machine. Keeping the
    // URI's own path text (percent-decoded) preserves its POSIX form; letting the platform
    // URL->path conversion run would turn `file://host/Users/x` into the Windows UNC path
    // `\\host\Users\x` and lose the remote shell's real cwd. On Unix the conversion already
    // ignores the host, so this is identical there.
    let decoded_path = || {
        let decoded = percent_decode_str(url.path()).decode_utf8_lossy();
        PathBuf::from(decoded.as_ref())
    };
    let path = if remote {
        decoded_path()
    } else {
        url.to_file_path().ok().unwrap_or_else(decoded_path)
    };
    Some((path, remote))
}

fn sanitize_remote_platform(value: &str) -> Option<String> {
    let normalized = value.trim().to_ascii_lowercase();
    if normalized.is_empty()
        || normalized.len() > 64
        || !normalized
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return None;
    }
    Some(normalized)
}

/// Decode the base64 Readline buffer from a `line` report. Reject anything that cannot be shown
/// safely as composer text: oversized payloads, invalid UTF-8 and C0 controls other than tab and
/// newline. The remote shell, not the UI, owns the buffer contents; this is a transport boundary.
fn decode_line_report(encoded: &str) -> Option<String> {
    if encoded.len() > MAX_LINE_REPORT_ENCODED {
        return None;
    }
    let bytes = BASE64.decode(encoded).ok()?;
    if bytes.len() > MAX_LINE_REPORT_BYTES {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    if text
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\t' | '\n'))
    {
        return None;
    }
    Some(text)
}

fn sanitize_catalog_value(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 256 {
        return None;
    }
    if value
        .bytes()
        .any(|byte| byte.is_ascii_control() || matches!(byte, b';' | b',' | b'='))
    {
        return None;
    }
    Some(value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_domain::{CommandSource, PaneKind, RemoteInteractionMode, StyledRun, TextStyle};
    use std::path::Path;

    fn command(value: &str) -> PreparedCommand {
        PreparedCommand::prepare(value, CommandSource::Typed).expect("valid command")
    }

    fn plain_line(text: impl Into<String>) -> StyledLine {
        let text = text.into();
        StyledLine {
            runs: vec![StyledRun {
                cell_widths: vec![1; text.chars().count()],
                text,
                style: TextStyle::default(),
                hyperlink: None,
            }],
            wrapped: false,
        }
    }

    fn osc(value: &str) -> Vec<u8> {
        format!("\x1b]{value}\x1b\\").into_bytes()
    }

    fn engine() -> ProjectionEngine {
        ProjectionEngine::with_defaults(SessionId::new(), PaneId::new(), 100)
    }

    fn trusted_marker(engine: &ProjectionEngine, marker: &str) -> Vec<u8> {
        osc(&format!(
            "633;Nexus;session={};version=2;shell=zsh;event={marker};caps=osc133,osc7,catalog",
            engine.performer.session_id
        ))
    }

    fn advance_trusted_marker(engine: &mut ProjectionEngine, marker: &str) {
        let private = trusted_marker(engine, marker);
        engine.advance(&private);
        engine.advance(&osc(&format!("133;{marker}")));
    }

    #[test]
    fn dec_2026_synchronized_output_state_survives_split_parser_chunks() {
        let mut engine = engine();
        engine.advance(b"before\x1b[?20");
        assert!(!engine.synchronized_output_active());
        engine.advance(b"26hsync");
        assert!(engine.synchronized_output_active());
        engine.advance(b"hronized\x1b[?202");
        assert!(engine.synchronized_output_active());
        engine.advance(b"6lafter");
        assert!(!engine.synchronized_output_active());
        let snapshot = engine.snapshot();
        let startup = snapshot
            .startup_lines
            .iter()
            .map(StyledLine::plain_text)
            .collect::<String>();
        assert!(startup.contains("beforesynchronizedafter"));
    }

    #[test]
    fn dec_private_mode_25_tracks_cursor_visibility() {
        let mut engine = engine();
        assert!(engine.snapshot().modes.cursor_visible);
        engine.advance(b"\x1b[?25l");
        assert!(!engine.snapshot().modes.cursor_visible);
        // Split across parser chunks like a real PTY stream can deliver it.
        engine.advance(b"vim\x1b[?2");
        assert!(!engine.snapshot().modes.cursor_visible);
        engine.advance(b"5h");
        assert!(engine.snapshot().modes.cursor_visible);
    }

    #[test]
    fn representative_rich_synchronized_fixture_publishes_final_emoji_frame() {
        let mut engine =
            ProjectionEngine::new(SessionId::new(), PaneId::new(), 10_000, 32 * 1024, true);
        let fixture = include_bytes!("../../../tests/fixtures/rich-synchronized-emoji.ans");
        engine.advance(fixture);
        assert!(!engine.synchronized_output_active());
        let text = engine
            .snapshot()
            .startup_lines
            .iter()
            .map(StyledLine::plain_text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("☁️ ✅ phase 2"));
        assert!(!text.contains("phase 1"));
    }

    #[test]
    fn ssh_prelude_is_projected_as_startup_lines_before_first_block() {
        let mut engine = engine();
        engine.set_pane_kind(PaneKind::Ssh {
            host_id: "host-1".to_owned(),
            connection_id: "connection-1".to_owned(),
            remote_mode: RemoteInteractionMode::Enhanced,
        });
        engine.advance(b"Welcome to Ubuntu 24.04 LTS\r\nAuthorized access only\r\n");

        let snapshot = engine.snapshot();
        assert!(snapshot.blocks.is_empty());
        assert_eq!(snapshot.startup_lines.len(), 2);
        assert_eq!(
            snapshot.startup_lines[0].plain_text(),
            "Welcome to Ubuntu 24.04 LTS"
        );
        assert_eq!(
            snapshot.startup_lines[1].plain_text(),
            "Authorized access only"
        );
    }

    #[test]
    fn bootstrap_diagnostics_do_not_authorize_standard_markers() {
        let mut engine = engine();
        let marker = trusted_marker(&engine, "bootstrap-wrapper-start");
        engine.advance(&marker);
        engine.advance(&osc("133;B"));
        let snapshot = engine.snapshot();
        assert!(snapshot.shell_integration_detected());
        assert_eq!(
            snapshot.shell_integration.trust,
            IntegrationTrust::ThirdPartyOsc133
        );
        assert_eq!(
            snapshot.interaction_mode,
            InteractionMode::ClassicTerminalFallback
        );
    }

    #[test]
    fn submitted_block_preserves_utf8_command_exactly() {
        let mut engine = engine();
        let raw = "uv run summaries /Users/example/Desktop/subtitles/ --label=тест-😀";
        engine.submit_command(&command(raw));
        let snapshot = engine.snapshot();
        let block = snapshot.blocks.last().expect("submitted block");
        assert_eq!(block.command, raw);
        assert_eq!(block.command.as_bytes(), raw.as_bytes());
    }

    #[test]
    fn catalog_chunks_preserve_previously_announced_capabilities() {
        let mut engine = engine();
        let session = engine.performer.session_id;
        engine.advance(&osc(&format!(
            "633;Nexus;session={session};version=2;shell=zsh;event=A;caps=osc133,osc7,catalog"
        )));
        let before = engine.snapshot().shell_integration.capabilities.clone();
        assert!(before.contains("catalog"));

        engine.advance(&osc(&format!(
            "633;Nexus;session={session};version=2;shell=zsh;catalog=aliases;mode=replace;final=1;values=github-backup"
        )));
        assert_eq!(engine.snapshot().shell_integration.capabilities, before);
    }

    #[test]
    fn chunked_shell_catalog_accumulates_aliases_and_commits_once() {
        let mut engine = engine();
        let session = engine.performer.session_id;
        let first = osc(&format!(
            "633;Nexus;session={session};version=2;shell=zsh;catalog=aliases;mode=replace;final=0;values=ga,gb"
        ));
        engine.advance(&first);
        assert_eq!(engine.snapshot().shell_integration.catalog_generation, 0);
        assert_eq!(engine.snapshot().shell_catalog.aliases, vec!["ga", "gb"]);

        let final_chunk = osc(&format!(
            "633;Nexus;session={session};version=2;shell=zsh;catalog=aliases;mode=append;final=1;values=github-backup,ga"
        ));
        engine.advance(&final_chunk);
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.shell_integration.catalog_generation, 1);
        assert_eq!(
            snapshot.shell_catalog.aliases,
            vec!["ga", "gb", "github-backup"]
        );
    }

    #[test]
    fn batched_shell_catalog_publishes_one_atomic_generation() {
        let mut engine = engine();
        let session = engine.performer.session_id;
        for (kind, values) in [
            ("aliases", "github-backup,g"),
            ("functions", "mkcd,extract"),
            ("builtins", "cd,alias"),
        ] {
            engine.advance(&osc(&format!(
                "633;Nexus;session={session};version=2;shell=zsh;catalog={kind};mode=replace;final=1;batch=1;batch_final=0;values={values}"
            )));
            assert_eq!(engine.snapshot().shell_integration.catalog_generation, 0);
        }

        engine.advance(&osc(&format!(
            "633;Nexus;session={session};version=2;shell=zsh;catalog=env;mode=replace;final=1;batch=1;batch_final=1;values=PATH,HOME"
        )));
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.shell_integration.catalog_generation, 1);
        assert_eq!(snapshot.shell_catalog.aliases, vec!["g", "github-backup"]);
        assert_eq!(snapshot.shell_catalog.functions, vec!["extract", "mkcd"]);
        assert_eq!(snapshot.shell_catalog.builtins, vec!["alias", "cd"]);
        assert_eq!(
            snapshot.shell_catalog.environment_names,
            vec!["HOME", "PATH"]
        );
    }

    #[test]
    fn legacy_single_frame_catalog_still_replaces_and_commits() {
        let mut engine = engine();
        let session = engine.performer.session_id;
        engine.advance(&osc(&format!(
            "633;Nexus;session={session};version=2;shell=zsh;catalog=aliases;values=old"
        )));
        engine.advance(&osc(&format!(
            "633;Nexus;session={session};version=2;shell=zsh;catalog=aliases;values=new"
        )));
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.shell_integration.catalog_generation, 2);
        assert_eq!(snapshot.shell_catalog.aliases, vec!["new"]);
    }

    #[test]
    fn semantic_markers_create_and_finish_block() {
        let mut engine = engine();
        advance_trusted_marker(&mut engine, "A");
        advance_trusted_marker(&mut engine, "B");
        engine.submit_command(&command("printf hello"));
        advance_trusted_marker(&mut engine, "C");
        engine.advance(b"hello\r\n");
        let private_done = trusted_marker(&engine, "D");
        engine.advance(&private_done);
        engine.advance(&osc("133;D;0"));
        let snapshot = engine.snapshot();
        assert!(snapshot.shell_integration_detected());
        assert_eq!(snapshot.blocks.len(), 1);
        assert_eq!(snapshot.blocks[0].exit_code, Some(0));
        assert!(snapshot.blocks[0].output.is_empty());
        let block_id = snapshot.blocks[0].id;
        assert!(engine.freeze_completed_output(
            block_id,
            Arc::new(vec![plain_line("hello")]),
            0,
            1,
            false,
            Some(80),
        ));
        assert_eq!(engine.snapshot().blocks[0].plain_output(), "hello");
        assert_eq!(
            engine.snapshot().blocks[0].output_terminal_columns,
            Some(80)
        );
    }

    #[test]
    fn private_submission_policy_is_attached_to_the_semantic_block() {
        let mut engine = engine();
        let block_id = engine.submit_command_with_history_policy(&command("echo secret"), true);
        let snapshot = engine.snapshot();
        let block = snapshot
            .blocks
            .iter()
            .find(|block| block.id == block_id)
            .expect("private block");
        assert!(block.flags.private_submission);
        assert_eq!(block.command, "echo secret");
    }

    #[test]
    fn native_line_clear_requires_verified_matching_shell_capability() {
        let mut verified = engine();
        assert!(!verified.native_line_clear_supported());

        let marker = osc(&format!(
            "633;Nexus;session={};version=2;shell=zsh;event=A;caps=osc133,osc7,line-clear",
            verified.performer.session_id
        ));
        verified.advance(&marker);
        assert!(verified.native_line_clear_supported());

        let mut third_party = engine();
        third_party.advance(&osc("133;A"));
        assert!(!third_party.native_line_clear_supported());

        let mut old_integration = engine();
        let marker = osc(&format!(
            "633;Nexus;session={};version=2;shell=bash;event=A;caps=osc133,osc7",
            old_integration.performer.session_id
        ));
        old_integration.advance(&marker);
        assert!(!old_integration.native_line_clear_supported());
    }

    #[test]
    fn remote_line_report_updates_from_a_verified_session_only() {
        let mut engine = engine();
        let session = engine.performer.session_id;
        let verified = osc(&format!(
            "633;Nexus;session={session};version=2;shell=bash;event=A;\
             caps=osc133,osc7,line-clear,line-report"
        ));
        engine.advance(&verified);

        let completed = BASE64.encode("cat README");
        engine.advance(&osc(&format!(
            "633;Nexus;session={session};version=2;shell=bash;event=line;line={completed}"
        )));
        let info = &engine.snapshot().shell_integration;
        assert_eq!(info.line_report.as_deref(), Some("cat README"));
        let generation = info.line_report_generation;

        // A forged session id must not replace a trusted buffer.
        engine.advance(&osc(
            "633;Nexus;session=forged;version=2;shell=bash;event=line;line=Zm9v",
        ));
        assert_eq!(
            engine.snapshot().shell_integration.line_report.as_deref(),
            Some("cat README")
        );

        // Invalid base64 and an oversized payload are transport errors, not drafts.
        engine.advance(&osc(&format!(
            "633;Nexus;session={session};version=2;shell=bash;event=line;line=%%%"
        )));
        assert_eq!(
            engine.snapshot().shell_integration.line_report_generation,
            generation
        );

        // The next valid report is applied and advances the generation.
        engine.advance(&osc(&format!(
            "633;Nexus;session={session};version=2;shell=bash;event=line;line={}",
            BASE64.encode("cat RE")
        )));
        let info = &engine.snapshot().shell_integration;
        assert_eq!(info.line_report.as_deref(), Some("cat RE"));
        assert!(info.line_report_generation > generation);
    }

    #[test]
    fn unverified_line_report_never_reaches_the_snapshot() {
        let mut engine = engine();
        engine.advance(&osc(&format!(
            "633;Nexus;session={};version=2;shell=bash;event=line;line={}",
            engine.performer.session_id,
            BASE64.encode("id")
        )));
        assert!(engine.snapshot().shell_integration.line_report.is_none());
    }

    #[test]
    fn trusted_remote_marker_records_bounded_platform_identity() {
        let mut engine = engine();
        let marker = osc(&format!(
            "633;Nexus;session={};version=2;shell=bash;platform=ubuntu;event=A;caps=osc133,osc7",
            engine.performer.session_id
        ));
        engine.advance(&marker);
        engine.advance(&osc("133;A"));
        assert_eq!(
            engine
                .snapshot()
                .shell_integration
                .remote_platform
                .as_deref(),
            Some("ubuntu")
        );

        let marker_without_platform = trusted_marker(&engine, "B");
        engine.advance(&marker_without_platform);
        engine.advance(&osc("133;B"));
        assert_eq!(
            engine
                .snapshot()
                .shell_integration
                .remote_platform
                .as_deref(),
            Some("ubuntu")
        );
    }

    #[test]
    fn output_before_c_marks_running_unconfirmed() {
        let mut engine = engine();
        engine.submit_command(&command("echo hello"));
        engine.advance(b"hello\r\n");
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.blocks[0].status, BlockStatus::RunningUnconfirmed);
    }

    #[test]
    fn submit_watchdog_marks_silent_command_unconfirmed() {
        let mut engine = engine();
        let block_id = engine.submit_command(&command("sleep 1"));
        assert!(engine.mark_running_unconfirmed(block_id));
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.blocks[0].status, BlockStatus::RunningUnconfirmed);
        assert_eq!(
            snapshot.interaction_mode,
            InteractionMode::InlinePassthrough
        );
    }

    #[test]
    fn alternate_screen_capture_survives_the_submit_watchdog() {
        let mut engine = engine();
        let block_id = engine.submit_command(&command("htop"));
        engine.advance(b"\x1b[?1049h");
        assert!(engine.mark_running_unconfirmed(block_id));
        assert_eq!(
            engine.snapshot().interaction_mode,
            InteractionMode::AlternateScreenCapture
        );
    }

    #[test]
    fn interrupt_request_keeps_nested_interactive_block_active() {
        let mut engine = engine();
        advance_trusted_marker(&mut engine, "A");
        advance_trusted_marker(&mut engine, "B");
        engine.submit_command(&command("ssh example"));
        advance_trusted_marker(&mut engine, "C");

        engine.note_interrupt_requested();
        let snapshot = engine.snapshot();
        assert!(snapshot.blocks[0].flags.interrupted);
        assert_eq!(snapshot.blocks[0].status, BlockStatus::Running);
        assert!(snapshot.active_block.is_some());
        assert_eq!(
            snapshot.interaction_mode,
            InteractionMode::InlinePassthrough
        );
    }

    #[test]
    fn full_display_erase_clears_semantic_block_history_from_pty_signal() {
        let mut engine = engine();
        advance_trusted_marker(&mut engine, "A");
        advance_trusted_marker(&mut engine, "B");
        engine.submit_command(&command("echo before-clear"));
        advance_trusted_marker(&mut engine, "C");
        engine.advance(b"before-clear\r\n");
        advance_trusted_marker(&mut engine, "D");
        advance_trusted_marker(&mut engine, "A");
        advance_trusted_marker(&mut engine, "B");
        engine.submit_command(&command("clear"));
        advance_trusted_marker(&mut engine, "C");

        engine.advance(b"\x1b[H\x1b[2J");

        let snapshot = engine.snapshot();
        assert_eq!(snapshot.visual_epoch, 1);
        assert!(
            snapshot
                .blocks
                .iter()
                .all(|block| block.flags.removed_from_timeline)
        );
    }

    #[test]
    fn alternate_screen_erase_does_not_clear_semantic_history() {
        let mut engine = engine();
        engine.submit_command(&command("htop"));
        engine.advance(b"\x1b[?1049h");
        engine.advance(b"\x1b[2J");

        let snapshot = engine.snapshot();
        assert_eq!(snapshot.visual_epoch, 0);
        assert!(!snapshot.blocks[0].flags.removed_from_timeline);
        assert_eq!(
            snapshot.interaction_mode,
            InteractionMode::AlternateScreenCapture
        );
    }

    #[test]
    fn alternate_screen_variants_switch_capture_mode() {
        for mode in [47, 1047, 1049] {
            let mut engine = engine();
            engine.submit_command(&command("htop"));
            engine.advance(format!("\x1b[?{mode}h").as_bytes());
            let snapshot = engine.snapshot();
            assert_eq!(
                snapshot.interaction_mode,
                InteractionMode::AlternateScreenCapture
            );
            assert!(snapshot.blocks[0].flags.used_alternate_screen);
        }
    }

    #[test]
    fn conpty_screen_takeover_enters_capture_without_a_1049_sequence() {
        // ConPTY consumes ?1049 and repaints the screen as `?25l` + home + rows. A hidden cursor
        // followed by absolute addressing is the takeover signal the Windows client can observe.
        let mut engine = engine();
        engine.set_screen_takeover_detection(true);
        engine.submit_command(&command("opencode"));
        advance_trusted_marker(&mut engine, "C");
        engine.advance(b"\x1b[?25l\x1b[Hrow one\x1b[2;1Hrow two");
        assert_eq!(
            engine.snapshot().interaction_mode,
            InteractionMode::AlternateScreenCapture
        );
        assert!(engine.snapshot().modes.alternate_screen);

        // The prompt marker, not a 1049l that ConPTY never sends, leaves the synthetic capture.
        advance_trusted_marker(&mut engine, "D");
        advance_trusted_marker(&mut engine, "A");
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.interaction_mode, InteractionMode::NativePrompt);
        assert!(!snapshot.modes.alternate_screen);
    }

    #[test]
    fn screen_takeover_detection_stays_off_without_the_windows_opt_in() {
        let mut engine = engine();
        engine.submit_command(&command("opencode"));
        advance_trusted_marker(&mut engine, "C");
        engine.advance(b"\x1b[?25l\x1b[Hrow one\x1b[2;1Hrow two");
        assert_eq!(
            engine.snapshot().interaction_mode,
            InteractionMode::InlinePassthrough
        );
        assert!(!engine.snapshot().modes.alternate_screen);
    }

    #[test]
    fn conpty_late_c_marker_never_demotes_alternate_screen() {
        // Windows ConPTY may deliver the trusted `C` marker after the TUI's `?1049h` row.
        // `command_started` used to write InlinePassthrough unconditionally, which turned a
        // fullscreen program back into a scrolling block.
        let mut engine = engine();
        engine.submit_command(&command("opencode"));
        engine.advance(b"\x1b[?1049h");
        advance_trusted_marker(&mut engine, "C");
        let snapshot = engine.snapshot();
        assert_eq!(
            snapshot.interaction_mode,
            InteractionMode::AlternateScreenCapture
        );
        assert!(snapshot.modes.alternate_screen);
    }

    #[test]
    fn third_party_osc133_is_advisory_and_does_not_enable_native_input() {
        let mut engine = engine();
        engine.advance(&osc("133;A"));
        engine.advance(&osc("133;B"));
        let snapshot = engine.snapshot();
        assert_eq!(
            snapshot.interaction_mode,
            InteractionMode::ClassicTerminalFallback
        );
        assert_eq!(
            snapshot.shell_integration.trust,
            IntegrationTrust::ThirdPartyOsc133
        );
    }

    #[test]
    fn private_marker_for_another_session_is_ignored() {
        let mut engine = engine();
        engine.advance(&osc(
            "633;Nexus;session=00000000-0000-0000-0000-000000000000;version=2;shell=zsh;event=A",
        ));
        let snapshot = engine.snapshot();
        assert!(!snapshot.shell_integration.detected);
    }

    #[test]
    fn parses_percent_encoded_cwd() {
        let (path, remote) = decode_file_uri("file://localhost/Users/dev/My%20Project").unwrap();
        assert_eq!(path, PathBuf::from("/Users/dev/My Project"));
        assert!(!remote);
    }

    #[test]
    fn decodes_non_local_hostname_cwd_with_cyrillic_path() {
        let (path, remote) =
            decode_file_uri("file://developer-mac/Users/dev/%D0%9F%D1%80%D0%BE%D0%B5%D0%BA%D1%82")
                .unwrap();
        assert_eq!(path, PathBuf::from("/Users/dev/Проект"));
        assert!(remote);
    }

    #[test]
    fn local_pane_does_not_treat_shell_hostname_as_remote() {
        let mut engine = engine();
        engine.advance(&osc("7;file://developer-mac/Users/dev/project"));
        let snapshot = engine.snapshot();
        assert_eq!(
            snapshot.cwd.as_deref(),
            Some(Path::new("/Users/dev/project"))
        );
        assert!(!snapshot.cwd_is_remote);
    }

    #[test]
    fn running_snapshot_keeps_live_cells_out_of_semantic_payload() {
        let mut engine = ProjectionEngine::new(
            SessionId::new(),
            PaneId::new(),
            10_000,
            DEFAULT_OSC_LIMIT,
            true,
        );
        engine.submit_command(&command("generate output"));
        for index in 0..150 {
            engine.advance(format!("line {index}\r\n").as_bytes());
        }

        let first = engine.snapshot();
        let second = engine.snapshot();
        assert!(first.blocks[0].is_running());
        assert!(first.blocks[0].output.is_empty());
        assert_eq!(first.blocks[0].output_total_lines, 0);
        assert!(second.blocks[0].output.is_empty());
        assert_eq!(engine.live_output_lines(), 0);

        // The semantic parser never materializes running terminal cells. The session freezes one
        // authoritative terminal-surface snapshot at completion and injects it exactly once.
        let block_id = first.blocks[0].id;
        engine.child_exited(Some(0));
        let lines = (0..150)
            .map(|index| plain_line(format!("line {index}")))
            .collect::<Vec<_>>();
        assert!(
            engine.freeze_completed_output(block_id, Arc::new(lines), 0, 150, false, Some(80),)
        );
        let completed = engine.snapshot();
        assert!(!completed.blocks[0].is_running());
        assert_eq!(completed.blocks[0].output.len(), 150);
        assert_eq!(completed.blocks[0].output[0].plain_text(), "line 0");
        assert_eq!(completed.blocks[0].output[149].plain_text(), "line 149");
    }

    #[test]
    fn active_plain_text_does_not_publish_running_output_generations() {
        let mut engine = engine();
        engine.submit_command(&command("stream"));
        engine.advance(b"x");
        let running_generation = engine.snapshot().generation;
        engine.advance(&vec![b'x'; 16 * 1024]);
        let after = engine.snapshot();
        assert_eq!(after.generation, running_generation);
        assert!(after.blocks[0].output.is_empty());
        assert_eq!(after.blocks[0].output_total_lines, 0);
        assert_eq!(engine.live_output_lines(), 0);
    }

    #[test]
    fn completed_snapshot_reuses_authoritative_frozen_output_arc() {
        let mut engine = ProjectionEngine::new(
            SessionId::new(),
            PaneId::new(),
            10_000,
            DEFAULT_OSC_LIMIT,
            true,
        );
        advance_trusted_marker(&mut engine, "A");
        advance_trusted_marker(&mut engine, "B");
        let block_id = engine.submit_command(&command("generate output"));
        advance_trusted_marker(&mut engine, "C");
        for index in 0..1_000 {
            engine.advance(format!("line {index}\r\n").as_bytes());
        }
        let private_done = trusted_marker(&engine, "D");
        engine.advance(&private_done);
        engine.advance(&osc("133;D;0"));
        let lines = (0..1_000)
            .map(|index| plain_line(format!("line {index}")))
            .collect::<Vec<_>>();
        assert!(engine.freeze_completed_output(
            block_id,
            Arc::new(lines),
            0,
            1_000,
            false,
            Some(80),
        ));

        let first = engine.snapshot();
        let second = engine.snapshot();
        assert_eq!(first.blocks[0].output.len(), 1_000);
        assert_eq!(first.blocks[0].output_start_line, 0);
        assert_eq!(first.blocks[0].output_total_lines, 1_000);
        assert!(Arc::ptr_eq(
            &first.blocks[0].output,
            &second.blocks[0].output
        ));
    }

    #[test]
    fn reflow_completed_outputs_rewraps_frozen_blocks_once() {
        let mut engine = ProjectionEngine::new(
            SessionId::new(),
            PaneId::new(),
            10_000,
            DEFAULT_OSC_LIMIT,
            true,
        );
        advance_trusted_marker(&mut engine, "A");
        advance_trusted_marker(&mut engine, "B");
        let block_id = engine.submit_command(&command("generate wrapped output"));
        advance_trusted_marker(&mut engine, "C");
        engine.advance(b"ok\r\n");
        let private_done = trusted_marker(&engine, "D");
        engine.advance(&private_done);
        engine.advance(&osc("133;D;0"));

        // Two physical rows chained by the wrap flag, frozen at 40 columns.
        let lines = vec![
            StyledLine {
                runs: vec![StyledRun {
                    cell_widths: vec![1; 40],
                    text: "x".repeat(40),
                    style: TextStyle::default(),
                    hyperlink: None,
                }],
                wrapped: true,
            },
            StyledLine {
                runs: vec![StyledRun {
                    cell_widths: vec![1; 20],
                    text: "y".repeat(20),
                    style: TextStyle::default(),
                    hyperlink: None,
                }],
                wrapped: false,
            },
        ];
        assert!(engine.freeze_completed_output(block_id, Arc::new(lines), 0, 2, false, Some(40)));

        let generation_before = engine.snapshot().generation;
        let plain_before = engine.snapshot().blocks[0].plain_output();
        assert!(plain_before.contains('x') && plain_before.contains('y'));

        // Widening to 80 merges the chain into one row and republishes the snapshot.
        assert_eq!(engine.reflow_completed_outputs(80), 1);
        let reflowed = engine.snapshot();
        assert_eq!(reflowed.blocks[0].output.len(), 1);
        assert!(!reflowed.blocks[0].output[0].wrapped);
        assert_eq!(reflowed.blocks[0].output[0].plain_text().len(), 60);
        assert_eq!(reflowed.blocks[0].output_terminal_columns, Some(80));
        assert_eq!(reflowed.blocks[0].plain_output(), plain_before);
        assert_ne!(reflowed.generation, generation_before);

        // The second pass at the same width is a no-op that leaves the state untouched.
        let settled = engine.snapshot();
        assert_eq!(engine.reflow_completed_outputs(80), 0);
        let after_noop = engine.snapshot();
        assert_eq!(after_noop.generation, settled.generation);
        assert!(Arc::ptr_eq(
            &settled.blocks[0].output,
            &after_noop.blocks[0].output
        ));
    }

    #[test]
    fn empty_prompt_creates_completed_zero_exit_block() {
        let mut engine = engine();
        let id = engine.record_empty_prompt(CommandSource::Typed);
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.blocks.len(), 1);
        assert_eq!(snapshot.blocks[0].id, id);
        assert!(snapshot.blocks[0].command.is_empty());
        assert_eq!(snapshot.blocks[0].exit_code, Some(0));
        assert_eq!(snapshot.interaction_mode, InteractionMode::NativePrompt);
    }

    #[test]
    fn verified_zsh_marker_switches_subsequent_vs16_width_without_reflow() {
        let session_id = SessionId::new();
        let pane_id = PaneId::new();
        let mut engine = ProjectionEngine::new(session_id, pane_id, 128, DEFAULT_OSC_LIMIT, true);
        engine.advance("☁️ before\r\n".as_bytes());
        let marker = osc(&format!(
            "633;Nexus;session={session_id};version=2;shell=zsh;event=bootstrap-integration-loaded"
        ));
        engine.advance(&marker);
        engine.advance("☁️ after\r\n".as_bytes());
        assert_eq!(
            engine.performer.startup_transcript.width_policy(),
            TerminalWidthPolicy::ZshCompatible
        );
        let lines = engine.performer.startup_transcript.styled_lines();
        assert_eq!(lines[0].runs[0].cell_widths.first().copied(), Some(2));
        assert!(lines[1].runs[0].cell_widths.is_empty());
    }

    #[test]
    fn classic_ssh_is_ready_without_waiting_for_shell_integration() {
        let mut engine = engine();
        engine.set_pane_kind(PaneKind::Ssh {
            host_id: "host-1".to_owned(),
            connection_id: "connection-1".to_owned(),
            remote_mode: RemoteInteractionMode::Classic,
        });
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.status, SessionStatus::Ready);
        assert_eq!(
            snapshot.interaction_mode,
            InteractionMode::ClassicTerminalFallback
        );
        assert!(!engine.integration_timeout());
    }

    #[test]
    fn remove_block_releases_frozen_output_instead_of_only_hiding_it() {
        let mut engine = engine();
        advance_trusted_marker(&mut engine, "A");
        advance_trusted_marker(&mut engine, "B");
        let block_id = engine.submit_command(&command("seq 1 10"));
        advance_trusted_marker(&mut engine, "C");
        let lines = (0..10)
            .map(|index| plain_line(format!("line {index}")))
            .collect();
        assert!(engine.freeze_completed_output(block_id, Arc::new(lines), 0, 10, false, Some(80),));
        assert!(!engine.snapshot().blocks[0].output.is_empty());
        engine.remove_block(block_id);
        let snapshot = engine.snapshot();
        assert!(snapshot.blocks[0].flags.removed_from_timeline);
        assert!(snapshot.blocks[0].output.is_empty());
        assert!(snapshot.blocks[0].plain_output_cache.is_none());
    }

    #[test]
    fn completed_blocks_are_evicted_at_the_retention_count() {
        let mut engine = engine();
        engine.set_retention(BlockRetention {
            max_blocks: 2,
            max_output_bytes: 1024 * 1024,
        });
        for _ in 0..5 {
            engine.record_empty_prompt(CommandSource::Typed);
        }
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.blocks.len(), 2);
    }

    #[test]
    fn osc_7501_updates_agent_status_and_decodes_title_and_message() {
        let mut engine = engine();
        let title = BASE64.encode("Fix login flow");
        let message = BASE64.encode("Waiting for approval");
        engine.advance(
            &osc(&format!(
                "7501;state=blocked:app=opencode:kind=permission:progress=40:title={title}:msg={message}:session_id=ses_1"
            )),
        );
        let status = engine.snapshot().agent_status.expect("agent status");
        assert_eq!(status.state, AgentState::Blocked);
        assert_eq!(status.app.as_deref(), Some("opencode"));
        assert_eq!(status.kind.as_deref(), Some("permission"));
        assert_eq!(status.progress, Some(40));
        assert_eq!(status.title.as_deref(), Some("Fix login flow"));
        assert_eq!(status.message.as_deref(), Some("Waiting for approval"));
        assert_eq!(status.session_id.as_deref(), Some("ses_1"));
    }

    #[test]
    fn osc_7501_clear_removes_the_record_and_unknown_state_is_ignored() {
        let mut engine = engine();
        engine.advance(&osc("7501;state=working:app=claude-code"));
        assert!(engine.snapshot().agent_status.is_some());
        engine.advance(&osc("7501;state=unknown:app=claude-code"));
        assert_eq!(
            engine
                .snapshot()
                .agent_status
                .as_ref()
                .map(|status| status.state),
            Some(AgentState::Working)
        );
        engine.advance(&osc("7501;state=clear"));
        assert!(engine.snapshot().agent_status.is_none());
    }

    #[test]
    fn osc_7501_query_returns_supported_states_and_kinds() {
        let mut engine = engine();
        engine.advance(&osc("7501;?"));
        let replies = engine.take_terminal_replies();
        assert_eq!(replies.len(), 1);
        let reply = std::str::from_utf8(&replies[0]).expect("utf8 reply");
        assert!(reply.contains("states=idle,working,done,blocked,error"));
        assert!(reply.contains("kinds=permission,question,auth"));
    }

    #[test]
    fn prompt_start_clears_transient_agent_state_but_keeps_done() {
        let mut engine = engine();
        advance_trusted_marker(&mut engine, "A");
        advance_trusted_marker(&mut engine, "B");
        engine.advance(&osc("7501;state=blocked:app=claude-code"));
        advance_trusted_marker(&mut engine, "A");
        assert!(engine.snapshot().agent_status.is_none());

        engine.advance(&osc("7501;state=done:app=claude-code:title=Report"));
        advance_trusted_marker(&mut engine, "A");
        let status = engine
            .snapshot()
            .agent_status
            .expect("done survives prompt");
        assert_eq!(status.state, AgentState::Done);
        assert_eq!(status.title.as_deref(), Some("Report"));
    }

    #[test]
    fn apply_agent_status_updates_snapshot_for_cli_reports() {
        let mut engine = engine();
        let generation = engine.snapshot().generation;
        engine.apply_agent_status(Some(AgentStatus {
            state: AgentState::Working,
            app: Some("opencode".to_owned()),
            title: Some("Refactor parser".to_owned()),
            ..AgentStatus::default()
        }));
        let snapshot = engine.snapshot();
        assert!(snapshot.generation > generation);
        assert_eq!(
            snapshot.agent_status.as_ref().map(|status| status.state),
            Some(AgentState::Working)
        );
        engine.apply_agent_status(None);
        assert!(engine.snapshot().agent_status.is_none());
    }

    #[test]
    fn completed_blocks_are_evicted_at_the_retention_byte_budget() {
        let mut engine = engine();
        engine.set_retention(BlockRetention {
            max_blocks: 100,
            max_output_bytes: 1,
        });
        advance_trusted_marker(&mut engine, "A");
        advance_trusted_marker(&mut engine, "B");
        let block_id = engine.submit_command(&command("generate"));
        advance_trusted_marker(&mut engine, "C");
        advance_trusted_marker(&mut engine, "D");
        let lines = (0..10)
            .map(|index| plain_line(format!("line {index}")))
            .collect();
        assert!(engine.freeze_completed_output(block_id, Arc::new(lines), 0, 10, false, Some(80),));
        assert!(engine.snapshot().blocks.is_empty());
    }
}
