use crate::{BlockId, PaneId, SessionId, StyledLine};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Arc};
use time::OffsetDateTime;

const MAX_PLAIN_OUTPUT_CACHE_BYTES: usize = 1024 * 1024;
const MAX_PLAIN_OUTPUT_CACHE_LINES: usize = 5_000;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandSource {
    #[default]
    Typed,
    History,
    Completion,
    FilePicker,
    Suggestion,
    Rerun,
    Paste,
    WorkspaceBootstrap,
    Api,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockStatus {
    Submitted,
    Running,
    RunningUnconfirmed,
    Completed,
    Cancelled,
    Interrupted,
    FailedToSubmit,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct BlockFlags {
    pub metadata_unreliable: bool,
    pub output_truncated_before: bool,
    pub output_truncated_after: bool,
    pub used_alternate_screen: bool,
    pub interactive: bool,
    pub interrupted: bool,
    pub remote_context: bool,
    pub removed_from_timeline: bool,
    pub desynchronized: bool,
    /// Submission-time privacy policy. Private blocks remain visible in the current
    /// transcript but are never persisted to Nexus history or reused by prompt history.
    pub private_submission: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BlockRecord {
    pub id: BlockId,
    pub session_id: SessionId,
    pub pane_id: PaneId,
    pub command: String,
    pub source: CommandSource,
    pub cwd_before: Option<PathBuf>,
    pub cwd_after: Option<PathBuf>,
    pub status: BlockStatus,
    pub created_at: OffsetDateTime,
    pub started_at: Option<OffsetDateTime>,
    pub completed_at: Option<OffsetDateTime>,
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub duration_ms: Option<u64>,
    /// Immutable output for completed/restored history. While a block is running this stays
    /// empty; the UI reads live cells from the authoritative terminal surface for that pane.
    pub output: Arc<Vec<StyledLine>>,
    #[serde(default)]
    pub output_start_line: usize,
    #[serde(default)]
    pub output_total_lines: usize,
    /// Terminal column geometry captured when immutable output was frozen directly from the
    /// authoritative terminal grid. `Some` means every `StyledLine` is already one physical
    /// terminal row and must not be hard-wrapped again by the UI. Legacy/restored synthetic
    /// records deserialize as `None` and retain the adaptive history layout.
    #[serde(default)]
    pub output_terminal_columns: Option<u16>,
    pub plain_output_cache: Option<String>,
    pub flags: BlockFlags,
    pub collapsed: bool,
    pub visual_epoch: u64,
    #[serde(default)]
    pub diagnostics: Vec<String>,
}

impl BlockRecord {
    #[must_use]
    pub fn submitted(
        session_id: SessionId,
        pane_id: PaneId,
        command: String,
        source: CommandSource,
        cwd: Option<PathBuf>,
        visual_epoch: u64,
    ) -> Self {
        Self {
            id: BlockId::new(),
            session_id,
            pane_id,
            command,
            source,
            cwd_before: cwd,
            cwd_after: None,
            status: BlockStatus::Submitted,
            created_at: OffsetDateTime::now_utc(),
            started_at: None,
            completed_at: None,
            exit_code: None,
            signal: None,
            duration_ms: None,
            output: Arc::new(Vec::new()),
            output_start_line: 0,
            output_total_lines: 0,
            output_terminal_columns: None,
            plain_output_cache: None,
            flags: BlockFlags::default(),
            collapsed: false,
            visual_epoch,
            diagnostics: Vec::new(),
        }
    }

    pub fn mark_running(&mut self, confirmed: bool) {
        self.status = if confirmed {
            BlockStatus::Running
        } else {
            BlockStatus::RunningUnconfirmed
        };
        self.started_at.get_or_insert_with(OffsetDateTime::now_utc);
    }

    pub fn complete(&mut self, exit_code: Option<i32>, cwd_after: Option<PathBuf>) {
        let completed = OffsetDateTime::now_utc();
        self.status = if self.flags.interrupted && exit_code.is_some_and(|code| code != 0) {
            BlockStatus::Interrupted
        } else {
            BlockStatus::Completed
        };
        self.exit_code = exit_code;
        self.signal = exit_code.and_then(|code| (code > 128).then_some(code - 128));
        self.cwd_after = cwd_after;
        self.completed_at = Some(completed);
        let started = self.started_at.unwrap_or(self.created_at);
        self.duration_ms = (completed - started).whole_milliseconds().try_into().ok();
        self.refresh_plain_output_cache();
    }

    /// Install the immutable output frozen from the authoritative terminal surface. Running
    /// blocks intentionally keep `output` empty; this method is called only at a lifecycle
    /// materialization boundary or while restoring persisted history.
    pub fn set_materialized_output(
        &mut self,
        output: Arc<Vec<StyledLine>>,
        output_start_line: usize,
        output_total_lines: usize,
        truncated_before: bool,
        terminal_columns: Option<u16>,
    ) {
        self.output = output;
        self.output_start_line = output_start_line;
        self.output_total_lines =
            output_total_lines.max(self.output_start_line.saturating_add(self.output.len()));
        self.output_terminal_columns = terminal_columns.filter(|columns| *columns > 0);
        self.flags.output_truncated_before = truncated_before || self.output_start_line > 0;
        self.refresh_plain_output_cache();
    }

    fn refresh_plain_output_cache(&mut self) {
        let estimated_bytes = self
            .output
            .iter()
            .flat_map(|line| line.runs.iter())
            .map(|run| run.text.len())
            .sum::<usize>()
            .saturating_add(self.output.len().saturating_sub(1));
        self.plain_output_cache = (self.output.len() <= MAX_PLAIN_OUTPUT_CACHE_LINES
            && estimated_bytes <= MAX_PLAIN_OUTPUT_CACHE_BYTES)
            .then(|| self.render_plain_output());
    }

    pub fn fail_submission(&mut self) {
        self.status = BlockStatus::FailedToSubmit;
        self.completed_at = Some(OffsetDateTime::now_utc());
        self.flags.metadata_unreliable = true;
    }

    pub fn mark_interrupt_requested(&mut self) {
        self.flags.interrupted = true;
    }

    #[must_use]
    pub fn cwd(&self) -> Option<&PathBuf> {
        self.cwd_before.as_ref()
    }

    fn render_plain_output(&self) -> String {
        self.output
            .iter()
            .map(StyledLine::plain_text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[must_use]
    pub fn plain_output(&self) -> String {
        self.plain_output_cache
            .clone()
            .unwrap_or_else(|| self.render_plain_output())
    }

    #[must_use]
    pub fn clone_with_output_tail(&self, max_lines: usize) -> Self {
        let retain = self.output.len().min(max_lines);
        let start = self.output.len().saturating_sub(retain);
        let mut flags = self.flags.clone();
        if start > 0 {
            flags.output_truncated_before = true;
        }
        Self {
            id: self.id,
            session_id: self.session_id,
            pane_id: self.pane_id,
            command: self.command.clone(),
            source: self.source,
            cwd_before: self.cwd_before.clone(),
            cwd_after: self.cwd_after.clone(),
            status: self.status,
            created_at: self.created_at,
            started_at: self.started_at,
            completed_at: self.completed_at,
            exit_code: self.exit_code,
            signal: self.signal,
            duration_ms: self.duration_ms,
            output: if start == 0 {
                Arc::clone(&self.output)
            } else {
                Arc::new(self.output[start..].to_vec())
            },
            output_start_line: self.output_start_line.saturating_add(start),
            output_total_lines: self
                .output_total_lines
                .max(self.output_start_line.saturating_add(self.output.len())),
            output_terminal_columns: self.output_terminal_columns,
            plain_output_cache: if start == 0 {
                self.plain_output_cache.clone()
            } else {
                None
            },
            flags,
            collapsed: self.collapsed,
            visual_epoch: self.visual_epoch,
            diagnostics: self.diagnostics.clone(),
        }
    }

    #[must_use]
    pub fn output_end_line(&self) -> usize {
        self.output_start_line.saturating_add(self.output.len())
    }

    #[must_use]
    pub fn effective_output_total_lines(&self) -> usize {
        self.output_total_lines.max(self.output_end_line())
    }

    #[must_use]
    pub fn is_running(&self) -> bool {
        matches!(
            self.status,
            BlockStatus::Submitted | BlockStatus::Running | BlockStatus::RunningUnconfirmed
        )
    }
}
