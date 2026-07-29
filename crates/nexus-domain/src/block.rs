use crate::{BlockId, StyledLine};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use time::OffsetDateTime;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockStatus {
    Submitted,
    Running,
    RunningUnconfirmed,
    Completed,
    Cancelled,
    FailedToSubmit,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BlockFlags {
    pub metadata_unreliable: bool,
    pub output_truncated_before: bool,
    pub output_truncated_after: bool,
    pub used_alternate_screen: bool,
    pub interactive: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BlockRecord {
    pub id: BlockId,
    pub command: String,
    pub cwd: Option<PathBuf>,
    pub status: BlockStatus,
    pub created_at: OffsetDateTime,
    pub started_at: Option<OffsetDateTime>,
    pub completed_at: Option<OffsetDateTime>,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
    pub output: Vec<StyledLine>,
    pub plain_output_cache: Option<String>,
    pub flags: BlockFlags,
    pub collapsed: bool,
}

impl BlockRecord {
    #[must_use]
    pub fn submitted(command: String, cwd: Option<PathBuf>) -> Self {
        Self {
            id: BlockId::new(),
            command,
            cwd,
            status: BlockStatus::Submitted,
            created_at: OffsetDateTime::now_utc(),
            started_at: None,
            completed_at: None,
            exit_code: None,
            duration_ms: None,
            output: Vec::new(),
            plain_output_cache: None,
            flags: BlockFlags::default(),
            collapsed: false,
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

    pub fn complete(&mut self, exit_code: Option<i32>) {
        let completed = OffsetDateTime::now_utc();
        self.status = BlockStatus::Completed;
        self.exit_code = exit_code;
        self.completed_at = Some(completed);
        let started = self.started_at.unwrap_or(self.created_at);
        self.duration_ms = (completed - started).whole_milliseconds().try_into().ok();
        self.plain_output_cache = Some(self.plain_output());
    }

    #[must_use]
    pub fn plain_output(&self) -> String {
        self.output
            .iter()
            .map(StyledLine::plain_text)
            .collect::<Vec<_>>()
            .join("\n")
    }
}
