use crate::reflow::reflow_styled_lines;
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
    ///
    /// For a durable block (see [`Self::output_durable`]) this holds only a bounded preview tail;
    /// the rest lives in `nexus-output-store` and is loaded on demand by the timeline.
    pub output: Arc<Vec<StyledLine>>,
    /// First logical line that is still available. It is zero for a complete archive and greater
    /// than zero for a legacy/restored block whose prefix was dropped.
    #[serde(default)]
    pub output_start_line: usize,
    #[serde(default)]
    pub output_total_lines: usize,
    /// The complete output body is in the durable store. `output` then holds a preview only and
    /// `output_start_line` is the first durable logical line.
    #[serde(default)]
    pub output_durable: bool,
    /// Logical line offset of `output[0]` when [`Self::output_durable`] is true. For legacy blocks
    /// it mirrors `output_start_line`.
    #[serde(default)]
    pub output_preview_start: usize,
    /// Terminal column geometry captured when immutable output was frozen directly from the
    /// authoritative terminal grid. `Some` means every `StyledLine` is already one physical
    /// terminal row and must not be hard-wrapped again by the UI. Legacy/restored synthetic
    /// records deserialize as `None` and retain the adaptive history layout.
    #[serde(default)]
    pub output_terminal_columns: Option<u16>,
    /// Derivative of `output`: keeping it in the archive duplicated the whole block text next to
    /// the styled runs, and cloning a `String` per snapshot duplicated it again in memory. It is
    /// rebuilt on demand after restore and is never serialized.
    #[serde(skip)]
    pub plain_output_cache: Option<Arc<str>>,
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
            output_durable: false,
            output_preview_start: 0,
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
        self.output_preview_start = output_start_line;
        self.output_durable = false;
        self.output_total_lines =
            output_total_lines.max(self.output_start_line.saturating_add(self.output.len()));
        self.output_terminal_columns = terminal_columns.filter(|columns| *columns > 0);
        self.flags.output_truncated_before = truncated_before || self.output_start_line > 0;
        self.refresh_plain_output_cache();
    }

    /// Install a bounded preview while the authoritative body lives in the durable store.
    ///
    /// `durable_start` is the first logical line the store can serve. `preview_start` is the
    /// logical line of `preview[0]`; both are zero-based from the block's original anchor. The
    /// preview is never treated as a truncation: it is an in-memory convenience, not missing data.
    pub fn set_durable_output(
        &mut self,
        preview: Arc<Vec<StyledLine>>,
        durable_start: usize,
        preview_start: usize,
        output_total_lines: usize,
        truncated_before: bool,
        terminal_columns: Option<u16>,
    ) {
        self.output = preview;
        self.output_start_line = durable_start;
        self.output_preview_start = preview_start.max(durable_start);
        self.output_durable = true;
        self.output_total_lines = output_total_lines
            .max(self.output_preview_start.saturating_add(self.output.len()))
            .max(durable_start);
        self.output_terminal_columns = terminal_columns.filter(|columns| *columns > 0);
        self.flags.output_truncated_before = truncated_before || durable_start > 0;
        self.refresh_plain_output_cache();
    }

    /// Re-flow immutable frozen output to `columns` physical terminal columns — the
    /// Warp-style eager reflow applied when the window (and with it the PTY/grid geometry)
    /// is resized. Rows chained by the wrap flag join into their logical line and re-wrap at
    /// `columns`; styles, hyperlinks, and cell-width metadata survive the new boundaries.
    ///
    /// Returns `true` when the stored rows changed shape. Records without captured geometry
    /// (`output_terminal_columns == None`) keep their adaptive layout and are never touched.
    /// The plain-output cache intentionally keeps its completion-time text: soft re-wrapping
    /// never changes which characters the output contains, so copy semantics stay stable
    /// across resizes without re-building megabyte-sized strings on every drag step.
    pub fn reflow_output_to_columns(&mut self, columns: u16) -> bool {
        if self.output_durable {
            // Durable rows are stored with their physical width; reflowing the preview would
            // desynchronize it from the body in SQLite.
            return false;
        }
        let Some(previous) = self.output_terminal_columns else {
            return false;
        };
        if previous == columns || columns == 0 || self.output.is_empty() {
            return false;
        }
        let reflowed = reflow_styled_lines(&self.output, columns);
        let rows_changed = reflowed.is_some();
        if let Some(reflowed) = reflowed {
            self.output_total_lines = self
                .output_total_lines
                .max(self.output_start_line.saturating_add(reflowed.len()));
            self.output = Arc::new(reflowed);
        }
        self.output_terminal_columns = Some(columns);
        rows_changed
    }

    fn refresh_plain_output_cache(&mut self) {
        let estimated_bytes = self.plain_output_len();
        self.plain_output_cache = (self.output.len() <= MAX_PLAIN_OUTPUT_CACHE_LINES
            && estimated_bytes <= MAX_PLAIN_OUTPUT_CACHE_BYTES)
            .then(|| Arc::<str>::from(self.render_plain_output()));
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
            .as_deref()
            .map_or_else(|| self.render_plain_output(), str::to_owned)
    }

    /// Byte length of [`Self::plain_output`] without materializing it.
    ///
    /// The plain-output cache is deliberately skipped for large blocks (>5000 lines or >1 MiB), so
    /// those are exactly the blocks whose size cannot be answered from the cache. Measuring them
    /// with `plain_output().len()` re-rendered the entire output — one allocation per line plus the
    /// join — for every block of every tab on every session-topology poll.
    #[must_use]
    pub fn plain_output_len(&self) -> usize {
        self.output
            .iter()
            .map(StyledLine::plain_text_len)
            .sum::<usize>()
            .saturating_add(self.output.len().saturating_sub(1))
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
            output_start_line: if self.output_durable {
                self.output_start_line
            } else {
                self.output_start_line.saturating_add(start)
            },
            output_total_lines: self
                .output_total_lines
                .max(self.output_start_line.saturating_add(self.output.len())),
            output_durable: self.output_durable,
            output_preview_start: self.output_preview_start.saturating_add(start),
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
        if self.output_durable {
            self.output_total_lines
        } else {
            self.output_start_line.saturating_add(self.output.len())
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CommandSource, PaneId, SessionId, StyledRun, TextStyle};

    fn grid_run(text: &str) -> StyledRun {
        StyledRun {
            text: text.to_owned(),
            style: TextStyle::default(),
            hyperlink: None,
            cell_widths: vec![1; text.chars().count()],
        }
    }

    fn frozen_record(lines: Vec<StyledLine>, columns: Option<u16>) -> BlockRecord {
        let mut record = BlockRecord::submitted(
            SessionId::new(),
            PaneId::new(),
            "seq 1 10".to_owned(),
            CommandSource::Typed,
            None,
            7,
        );
        record.complete(Some(0), None);
        let total = lines.len();
        record.set_materialized_output(Arc::new(lines), 0, total, false, columns);
        record
    }

    #[test]
    fn durable_record_keeps_preview_separate_from_the_stored_start() {
        let mut record = BlockRecord::submitted(
            SessionId::new(),
            PaneId::new(),
            "seq 1 600".to_owned(),
            CommandSource::Typed,
            None,
            1,
        );
        record.complete(Some(0), None);
        let preview = Arc::new(vec![
            StyledLine {
                runs: vec![grid_run("line 598")],
                wrapped: false,
            },
            StyledLine {
                runs: vec![grid_run("line 599")],
                wrapped: false,
            },
        ]);
        record.set_durable_output(Arc::clone(&preview), 0, 598, 600, false, Some(80));
        assert!(record.output_durable);
        assert_eq!(record.output_start_line, 0);
        assert_eq!(record.output_preview_start, 598);
        assert_eq!(record.output_total_lines, 600);
        assert_eq!(record.output_end_line(), 600);
        assert_eq!(record.output.len(), 2);
        // The preview is not a truncation: the body is durable and pageable from line zero.
        assert!(!record.flags.output_truncated_before);
        assert!(!record.reflow_output_to_columns(120));

        let json = serde_json::to_string(&record).expect("serialize");
        assert!(json.contains("\"output_durable\":true"));
        assert!(json.contains("\"output_preview_start\":598"));
        let restored: BlockRecord = serde_json::from_str(&json).expect("deserialize");
        assert!(restored.output_durable);
        assert_eq!(restored.output_preview_start, 598);

        let tail = record.clone_with_output_tail(1);
        assert_eq!(tail.output_start_line, 0);
        assert_eq!(tail.output_preview_start, 599);
        assert_eq!(tail.output.len(), 1);
        assert_eq!(tail.output_end_line(), 600);
    }

    #[test]
    fn durable_record_can_start_at_a_later_line_after_quota_loss() {
        let mut record = frozen_record(
            vec![StyledLine {
                runs: vec![grid_run("kept")],
                wrapped: false,
            }],
            Some(80),
        );
        record.set_durable_output(
            Arc::new(vec![StyledLine {
                runs: vec![grid_run("kept")],
                wrapped: false,
            }]),
            40,
            40,
            41,
            true,
            Some(80),
        );
        assert_eq!(record.output_start_line, 40);
        assert_eq!(record.output_preview_start, 40);
        assert_eq!(record.output_total_lines, 41);
        assert!(record.flags.output_truncated_before);
    }

    #[test]
    fn plain_output_len_matches_the_materialized_output_without_a_cache() {
        let small = frozen_record(
            vec![
                StyledLine {
                    runs: vec![grid_run("alpha")],
                    wrapped: false,
                },
                StyledLine {
                    runs: vec![grid_run("beta"), grid_run("gamma")],
                    wrapped: true,
                },
            ],
            None,
        );
        assert_eq!(small.plain_output_len(), small.plain_output().len());
        assert_eq!(small.plain_output_len(), "alpha\nbetagamma".len());

        // Blocks above the cache thresholds deliberately keep `plain_output_cache` empty, which is
        // exactly the case that used to re-render the whole output just to read its length.
        let oversized = (0..=MAX_PLAIN_OUTPUT_CACHE_LINES)
            .map(|index| StyledLine {
                runs: vec![grid_run(&format!("line {index:06}"))],
                wrapped: false,
            })
            .collect::<Vec<_>>();
        let large = frozen_record(oversized, None);
        assert!(large.plain_output_cache.is_none());
        assert_eq!(large.plain_output_len(), large.plain_output().len());

        // An empty block contributes nothing rather than underflowing the separator count.
        assert_eq!(frozen_record(Vec::new(), None).plain_output_len(), 0);
    }

    #[test]
    fn plain_output_cache_is_derived_and_never_serialized() {
        let record = frozen_record(
            vec![StyledLine {
                runs: vec![grid_run("hello")],
                wrapped: false,
            }],
            Some(5),
        );
        assert!(record.plain_output_cache.is_some());
        let json = serde_json::to_string(&record).expect("serialize record");
        assert!(!json.contains("plain_output_cache"));
        let restored: BlockRecord = serde_json::from_str(&json).expect("deserialize record");
        assert!(restored.plain_output_cache.is_none());
        assert_eq!(restored.plain_output(), record.plain_output());
    }

    #[test]
    fn record_reflow_updates_metadata_and_skips_legacy_same_width_and_empty() {
        // Legacy/restored records without captured geometry keep their adaptive layout.
        let mut legacy = frozen_record(
            vec![StyledLine {
                runs: vec![grid_run("hi")],
                wrapped: false,
            }],
            None,
        );
        assert!(!legacy.reflow_output_to_columns(80));
        assert_eq!(legacy.output_terminal_columns, None);

        // Same-width requests are a no-op.
        let mut same = frozen_record(
            vec![
                StyledLine {
                    runs: vec![grid_run("aaaa")],
                    wrapped: true,
                },
                StyledLine {
                    runs: vec![grid_run("bbbb")],
                    wrapped: false,
                },
            ],
            Some(4),
        );
        assert!(!same.reflow_output_to_columns(4));
        assert_eq!(same.output_terminal_columns, Some(4));

        // Empty output never reflows.
        let mut empty = frozen_record(Vec::new(), Some(40));
        assert!(!empty.reflow_output_to_columns(80));

        // A wrapped chain widens into one row and updates the geometry metadata.
        let mut wrapped = frozen_record(
            vec![
                StyledLine {
                    runs: vec![grid_run("aaaa")],
                    wrapped: true,
                },
                StyledLine {
                    runs: vec![grid_run("bbbb")],
                    wrapped: false,
                },
            ],
            Some(4),
        );
        let plain_before = wrapped.plain_output();
        assert!(wrapped.reflow_output_to_columns(80));
        assert_eq!(wrapped.output.len(), 1);
        assert!(!wrapped.output[0].wrapped);
        assert_eq!(wrapped.output_terminal_columns, Some(80));
        assert!(wrapped.effective_output_total_lines() >= wrapped.output_end_line());
        assert_eq!(wrapped.plain_output(), plain_before);

        // Unchanged content still records the new geometry so later resizes compare
        // against it, but reports no row change.
        let mut metadata_only = frozen_record(
            vec![StyledLine {
                runs: vec![grid_run("short")],
                wrapped: false,
            }],
            Some(4),
        );
        assert!(!metadata_only.reflow_output_to_columns(80));
        assert_eq!(metadata_only.output_terminal_columns, Some(80));
        assert_eq!(metadata_only.output.len(), 1);
    }
}
