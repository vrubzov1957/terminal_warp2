use crate::{BlockId, PaneId, SessionId, StyledLine};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use time::OffsetDateTime;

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
    Api,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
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
    pub output: Vec<StyledLine>,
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
            output: Vec::new(),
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
        self.status = BlockStatus::Completed;
        self.exit_code = exit_code;
        self.signal = exit_code.and_then(|code| (code > 128).then_some(code - 128));
        self.cwd_after = cwd_after;
        self.completed_at = Some(completed);
        let started = self.started_at.unwrap_or(self.created_at);
        self.duration_ms = (completed - started).whole_milliseconds().try_into().ok();
        self.plain_output_cache = Some(self.plain_output());
    }

    pub fn fail_submission(&mut self) {
        self.status = BlockStatus::FailedToSubmit;
        self.completed_at = Some(OffsetDateTime::now_utc());
        self.flags.metadata_unreliable = true;
    }

    pub fn interrupt(&mut self) {
        self.status = BlockStatus::Interrupted;
        self.flags.interrupted = true;
        self.completed_at = Some(OffsetDateTime::now_utc());
        let started = self.started_at.unwrap_or(self.created_at);
        self.duration_ms = self
            .completed_at
            .and_then(|completed| (completed - started).whole_milliseconds().try_into().ok());
    }

    #[must_use]
    pub fn cwd(&self) -> Option<&PathBuf> {
        self.cwd_before.as_ref()
    }

    #[must_use]
    pub fn plain_output(&self) -> String {
        if let Some(cached) = &self.plain_output_cache {
            return cached.clone();
        }
        self.output
            .iter()
            .map(StyledLine::plain_text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[must_use]
    pub fn is_running(&self) -> bool {
        matches!(
            self.status,
            BlockStatus::Submitted | BlockStatus::Running | BlockStatus::RunningUnconfirmed
        )
    }
}
