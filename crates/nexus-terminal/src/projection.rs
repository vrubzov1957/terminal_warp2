use crate::{TerminalWidthPolicy, TranscriptBuffer, TranscriptLimits};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use nexus_domain::{
    BlockId, BlockRecord, BlockStatus, CommandSource, IntegrationTrust, InteractionMode, PaneId,
    PaneKind, PreparedCommand, ProjectionSnapshot, RemoteCwdConfidence, RemoteInteractionMode,
    SessionId, SessionStatus,
};
use percent_encoding::percent_decode_str;
use std::{collections::BTreeSet, path::PathBuf, sync::Arc};
use url::Url;
use vte::{Params, Parser, Perform};

const DEFAULT_OSC_LIMIT: usize = 32 * 1024;
const MAX_DIAGNOSTICS: usize = 100;
const MAX_CATALOG_ITEMS: usize = 10_000;
const MAX_STARTUP_SNAPSHOT_LINES: usize = 256;

#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)] // Public API: boxing Snapshot would be a breaking type change.
pub enum ProjectionEvent {
    Snapshot(ProjectionSnapshot),
    TerminalReply(Vec<u8>),
    ProtocolWarning(String),
}

/// Semantic projection of the same byte stream consumed by the authoritative
/// terminal emulator. It tracks command lifecycle and a bounded textual
/// transcript, but never replaces the terminal grid.
pub struct ProjectionEngine {
    parser: Parser,
    performer: SemanticPerformer,
    snapshot_active_block: Option<BlockId>,
    snapshot_output_cursor: usize,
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
                    max_lines: max_live_lines,
                    ..TranscriptLimits::default()
                },
                max_osc_payload_bytes.clamp(1_024, 1_048_576),
                allow_file_links,
            ),
            snapshot_active_block: None,
            snapshot_output_cursor: 0,
        }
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
        self.performer.flush_active_output();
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
        self.performer.active_transcript.clear();
        self.performer.active_transcript.set_suppressed(false);
        self.performer.protocol_state = ProtocolState::Submitted;
        self.performer.snapshot.interaction_mode = InteractionMode::InlinePassthrough;
        self.performer.bump_generation(true);
        id
    }

    pub fn record_empty_prompt(&mut self, source: CommandSource) -> BlockId {
        self.performer.flush_active_output();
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
        self.performer.snapshot.interaction_mode = InteractionMode::NativePrompt;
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
        self.performer.snapshot.interaction_mode = InteractionMode::InlinePassthrough;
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
        self.performer.flush_active_output();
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
            self.performer.bump_generation(true);
        }
    }

    #[must_use]
    pub fn retained_output_lines(&self) -> usize {
        let active = self.performer.snapshot.active_block;
        self.performer
            .snapshot
            .blocks
            .iter()
            .filter(|block| Some(block.id) != active)
            .map(|block| block.output.len())
            .sum::<usize>()
            .saturating_add(if active.is_some() {
                self.performer.active_transcript.line_count()
            } else {
                0
            })
            .saturating_add(self.performer.startup_transcript.line_count())
    }

    /// Number of logical rows currently changing on the live publication path.
    /// Completed history is Arc-backed and virtualized, so it must not permanently force
    /// later short commands onto the slowest snapshot cadence.
    #[must_use]
    pub fn live_output_lines(&self) -> usize {
        if self.performer.snapshot.active_block.is_some() {
            self.performer.active_transcript.line_count()
        } else {
            self.performer.startup_transcript.line_count()
        }
    }

    #[must_use]
    pub fn snapshot(&mut self) -> ProjectionSnapshot {
        let active_block = self.performer.snapshot.active_block;
        if active_block != self.snapshot_active_block {
            self.snapshot_active_block = active_block;
            self.snapshot_output_cursor = self.performer.active_transcript.first_retained_line();
        }

        if active_block.is_some() {
            self.snapshot_output_cursor = self
                .performer
                .flush_snapshot_output_from(self.snapshot_output_cursor);
        } else {
            self.snapshot_output_cursor = 0;
            self.performer.flush_startup_snapshot();
        }

        // Running output is already an ordered incremental slice and completed output is
        // shared through Arc. The clone therefore duplicates metadata, not transcript data.
        self.performer
            .snapshot
            .bounded_clone(usize::MAX, usize::MAX)
    }

    #[must_use]
    pub fn bracketed_paste_enabled(&self) -> bool {
        self.performer.snapshot.modes.bracketed_paste
    }

    /// DEC synchronized-output mode (CSI ? 2026 h/l). PTY bytes keep mutating the
    /// authoritative terminal projection while the session layer may defer presentation
    /// snapshots until the batch closes or its watchdog expires.
    #[must_use]
    pub fn synchronized_output_active(&self) -> bool {
        self.performer.snapshot.modes.synchronized_output
    }

    pub fn take_replies(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.performer.replies)
    }

    pub fn take_critical_dirty(&mut self) -> bool {
        std::mem::take(&mut self.performer.critical_dirty)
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
    active_transcript: TranscriptBuffer,
    startup_transcript: TranscriptBuffer,
    protocol_state: ProtocolState,
    in_prompt: bool,
    in_command_echo: bool,
    replies: Vec<Vec<u8>>,
    max_osc_payload_bytes: usize,
    allow_file_links: bool,
    authorized_standard_marker: Option<String>,
    critical_dirty: bool,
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
            active_transcript: TranscriptBuffer::new(limits),
            startup_transcript: TranscriptBuffer::new(TranscriptLimits {
                max_lines: 1_000,
                ..limits
            }),
            protocol_state: ProtocolState::WaitingForIntegration,
            in_prompt: false,
            in_command_echo: false,
            replies: Vec::new(),
            max_osc_payload_bytes,
            allow_file_links,
            authorized_standard_marker: None,
            critical_dirty: true,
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

    fn output_buffer(&mut self) -> &mut TranscriptBuffer {
        if self.snapshot.active_block.is_some() {
            &mut self.active_transcript
        } else {
            &mut self.startup_transcript
        }
    }

    fn flush_active_output(&mut self) {
        let output = self.active_transcript.styled_lines();
        let output_start_line = self.active_transcript.first_retained_line();
        let output_total_lines = self.active_transcript.total_line_count();
        let truncated = self.active_transcript.truncated_before();
        if let Some(block) = self.current_block_mut() {
            block.output = Arc::new(output);
            block.output_start_line = output_start_line;
            block.output_total_lines = output_total_lines;
            block.flags.output_truncated_before = truncated;
            block.plain_output_cache = None;
        }
        self.snapshot.startup_lines = self.startup_transcript.styled_lines();
    }

    fn flush_snapshot_output_from(&mut self, cursor: usize) -> usize {
        let first_retained = self.active_transcript.first_retained_line();
        let output_total_lines = self.active_transcript.total_line_count();
        let dirty = self.active_transcript.dirty_absolute_range();
        let (output_start_line, output_end_line) = match dirty {
            Some(range) => {
                let start = cursor
                    .min(range.start)
                    .max(first_retained)
                    .min(output_total_lines);
                let end = if cursor < output_total_lines {
                    output_total_lines
                } else {
                    range.end.min(output_total_lines)
                };
                (start, end.max(start))
            }
            None if cursor < output_total_lines => (
                cursor.max(first_retained).min(output_total_lines),
                output_total_lines,
            ),
            None => (output_total_lines, output_total_lines),
        };
        let output = self
            .active_transcript
            .styled_lines_absolute_range(output_start_line, output_end_line);
        self.active_transcript.mark_snapshot_clean();
        let truncated = self.active_transcript.truncated_before();
        if let Some(block) = self.current_block_mut() {
            block.output = Arc::new(output);
            block.output_start_line = output_start_line;
            block.output_total_lines = output_total_lines;
            block.flags.output_truncated_before = truncated;
            block.plain_output_cache = None;
        }
        self.flush_startup_snapshot();
        output_total_lines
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
        self.active_transcript.set_width_policy(policy);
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
        if matches!(
            self.protocol_state,
            ProtocolState::Running | ProtocolState::Submitted
        ) {
            self.finish_active_block(None, true);
        }
        self.in_prompt = true;
        self.in_command_echo = false;
        self.protocol_state = ProtocolState::Prompt;
        self.snapshot.interaction_mode = InteractionMode::NativePrompt;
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
        self.snapshot.interaction_mode = InteractionMode::NativePrompt;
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
        if let Some(block) = self.current_block_mut() {
            block.mark_running(true);
        }
        self.active_transcript.clear();
        self.protocol_state = ProtocolState::Running;
        self.snapshot.interaction_mode = InteractionMode::InlinePassthrough;
    }

    fn command_finished(&mut self, exit_code: Option<i32>) {
        if !matches!(
            self.protocol_state,
            ProtocolState::Running | ProtocolState::Submitted | ProtocolState::Desynchronized
        ) {
            self.mark_desynchronized("OSC 133 D arrived without an active command");
        }
        self.finish_active_block(exit_code, false);
        self.protocol_state = ProtocolState::AwaitingPrompt;
    }

    fn finish_active_block(&mut self, exit_code: Option<i32>, unreliable: bool) {
        self.flush_active_output();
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
        self.active_transcript.clear();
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
            self.output_buffer().set_hyperlink(None);
            return;
        }
        let accepted = Url::parse(uri).ok().is_some_and(|url| {
            matches!(url.scheme(), "http" | "https" | "mailto")
                || (url.scheme() == "file" && self.allow_file_links)
        });
        if accepted {
            self.output_buffer()
                .set_hyperlink(Some(uri.chars().take(2_048).collect()));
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
                    self.active_transcript.set_suppressed(enabled);
                    if let Some(block) = self.current_block_mut() {
                        block.flags.used_alternate_screen = true;
                        block.flags.interactive = true;
                    }
                }
                66 => self.snapshot.modes.application_keypad = enabled,
                1000 | 1002 | 1003 | 1006 => self.snapshot.modes.mouse_reporting = enabled,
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
        }
        self.snapshot.visual_epoch = self.snapshot.visual_epoch.wrapping_add(1);
        self.bump_generation(true);
    }

    fn ensure_unconfirmed_running_for_output(&mut self) {
        if matches!(self.protocol_state, ProtocolState::Submitted) {
            if let Some(block) = self.current_block_mut() {
                block.mark_running(false);
                block.flags.metadata_unreliable = true;
            }
            self.protocol_state = ProtocolState::Running;
            self.in_command_echo = false;
            self.snapshot.interaction_mode = InteractionMode::InlinePassthrough;
            self.bump_generation(true);
        }
    }
}

impl Perform for SemanticPerformer {
    fn print(&mut self, character: char) {
        if self.in_prompt || self.in_command_echo {
            return;
        }
        self.ensure_unconfirmed_running_for_output();
        self.output_buffer().print(character);
        self.bump_generation(false);
    }

    fn execute(&mut self, byte: u8) {
        if self.in_prompt || self.in_command_echo {
            return;
        }
        self.ensure_unconfirmed_running_for_output();
        match byte {
            b'\n' | 0x0b | 0x0c => self.output_buffer().line_feed(),
            b'\r' => self.output_buffer().carriage_return(),
            0x08 => self.output_buffer().backspace(),
            b'\t' => self.output_buffer().tab(),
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
            'G' => self.output_buffer().cursor_position(1, first),
            'H' | 'f' => {
                let row = values.first().copied().unwrap_or(1).max(1) as usize;
                let col = values.get(1).copied().unwrap_or(1).max(1) as usize;
                self.output_buffer().cursor_position(row, col);
            }
            'J' => {
                let mode = values.first().copied().unwrap_or(0);
                self.output_buffer().erase_in_display(mode);
                if matches!(mode, 2 | 3) && !self.snapshot.modes.alternate_screen {
                    // Treat the terminal's own full-display erase sequence as the authoritative
                    // visual-history clear signal. This covers `clear` without parsing command
                    // text and leaves alternate-screen applications isolated from block history.
                    self.clear_visual_history();
                }
            }
            'K' => self
                .output_buffer()
                .erase_in_line(values.first().copied().unwrap_or(0)),
            'm' => self.output_buffer().apply_sgr(&values),
            's' => self.output_buffer().save_cursor(),
            'u' => self.output_buffer().restore_cursor(),
            'n' => {}
            _ => return,
        }
        self.bump_generation(false);
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], _ignore: bool, byte: u8) {
        if self.in_prompt || self.in_command_echo {
            return;
        }
        match (intermediates, byte) {
            (_, b'7') => self.output_buffer().save_cursor(),
            (_, b'8') => self.output_buffer().restore_cursor(),
            (_, b'c') => self.output_buffer().reset_style(),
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
    let path = url.to_file_path().ok().unwrap_or_else(|| {
        let decoded = percent_decode_str(url.path()).decode_utf8_lossy();
        PathBuf::from(decoded.as_ref())
    });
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
    use nexus_domain::{CommandSource, PaneKind, RemoteInteractionMode};
    use std::path::Path;

    fn command(value: &str) -> PreparedCommand {
        PreparedCommand::prepare(value, CommandSource::Typed).expect("valid command")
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
        let raw = "uv run summaries /Users/user/Desktop/Валом/subtitles/ --label=тест-😀";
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
        assert_eq!(snapshot.blocks[0].plain_output(), "hello");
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
    fn published_snapshot_materializes_only_incremental_running_output() {
        let mut engine = ProjectionEngine::new(
            SessionId::new(),
            PaneId::new(),
            10_000,
            DEFAULT_OSC_LIMIT,
            true,
        );
        engine.submit_command(&command("generate output"));
        let initial = engine.snapshot();
        assert!(initial.blocks[0].output.is_empty());

        for index in 0..100 {
            engine.advance(format!("line {index}\r\n").as_bytes());
        }
        let first = engine.snapshot();
        assert_eq!(first.blocks[0].output_start_line, 0);
        assert_eq!(first.blocks[0].output_total_lines, 100);
        assert_eq!(first.blocks[0].output.len(), 100);
        assert!(!first.blocks[0].flags.output_truncated_before);

        for index in 100..150 {
            engine.advance(format!("line {index}\r\n").as_bytes());
        }
        let second = engine.snapshot();
        assert_eq!(second.blocks[0].output_start_line, 100);
        assert_eq!(second.blocks[0].output_total_lines, 150);
        assert_eq!(second.blocks[0].output.len(), 50);
        assert_eq!(second.blocks[0].output[0].plain_text(), "line 100");
        assert_eq!(second.blocks[0].output[49].plain_text(), "line 149");
        assert!(engine.retained_output_lines() >= 150);

        engine.advance(b"\x1b[3A\r\x1b[2Krewritten 147");
        let multi_line_rewrite = engine.snapshot();
        assert_eq!(multi_line_rewrite.blocks[0].output_start_line, 147);
        assert_eq!(multi_line_rewrite.blocks[0].output_total_lines, 150);
        assert_eq!(multi_line_rewrite.blocks[0].output.len(), 1);
        assert_eq!(
            multi_line_rewrite.blocks[0].output[0].plain_text(),
            "rewritten 147"
        );

        engine.advance(b"\x1b[149;1H\x1b[2K");
        let erased_middle_row = engine.snapshot();
        assert_eq!(erased_middle_row.blocks[0].output_start_line, 148);
        assert_eq!(erased_middle_row.blocks[0].output_total_lines, 150);
        assert_eq!(erased_middle_row.blocks[0].output.len(), 1);
        assert!(erased_middle_row.blocks[0].output[0].runs.is_empty());

        engine.advance(b"\x1b[151;1Hprogress 0%");
        let progress = engine.snapshot();
        assert_eq!(progress.blocks[0].output_start_line, 150);
        assert_eq!(progress.blocks[0].output_total_lines, 151);
        assert_eq!(progress.blocks[0].output.len(), 1);
        engine.advance(b"\rprogress 100%");
        let rewritten = engine.snapshot();
        assert_eq!(rewritten.blocks[0].output_start_line, 150);
        assert_eq!(rewritten.blocks[0].output_total_lines, 151);
        assert_eq!(rewritten.blocks[0].output.len(), 1);
        assert_eq!(rewritten.blocks[0].output[0].plain_text(), "progress 100%");
    }

    #[test]
    fn completed_snapshot_reuses_full_retained_output() {
        let mut engine = ProjectionEngine::new(
            SessionId::new(),
            PaneId::new(),
            10_000,
            DEFAULT_OSC_LIMIT,
            true,
        );
        advance_trusted_marker(&mut engine, "A");
        advance_trusted_marker(&mut engine, "B");
        engine.submit_command(&command("generate output"));
        advance_trusted_marker(&mut engine, "C");
        for index in 0..1_000 {
            engine.advance(format!("line {index}\r\n").as_bytes());
        }
        let private_done = trusted_marker(&engine, "D");
        engine.advance(&private_done);
        engine.advance(&osc("133;D;0"));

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
        assert_eq!(lines[1].runs[0].cell_widths.first().copied(), Some(1));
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
}
