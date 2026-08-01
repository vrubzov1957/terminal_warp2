//! Reference-based activity timeline contracts.
//!
//! Terminal blocks, searches, Git reviews, AI messages and jobs retain their
//! own authoritative domain models. This crate only orders lightweight typed
//! references for a shared, virtualized timeline.

use directories::ProjectDirs;
use nexus_domain::{
    ActivityItemId, BlockId, ClosedSessionArchiveId, SearchActivityId, SessionId, TabLineageId,
};
use nexus_domain::{ProjectionSnapshot, TabId};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use thiserror::Error;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "id")]
pub enum ActivityItemRef {
    TerminalBlock(BlockId),
    Search(SearchActivityId),
    GitReview(String),
    AiMessage(String),
    BackgroundJob(String),
    SessionMarker(String),
    ArchivedSession(ClosedSessionArchiveId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityState {
    Draft,
    Running,
    Partial,
    Completed,
    Failed,
    Canceled,
    Stale,
    Archived,
    PermissionRequired,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityPersistence {
    MemoryOnly,
    Metadata,
    BoundedContent,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ActivityItemRecord {
    pub id: ActivityItemId,
    pub workspace_context_id: Option<String>,
    pub session_instance_id: Option<SessionId>,
    pub tab_lineage_id: Option<TabLineageId>,
    pub sequence_no: u64,
    pub created_at_ms: i64,
    pub state: ActivityState,
    pub persistence: ActivityPersistence,
    pub item: ActivityItemRef,
}

#[derive(Clone, Debug)]
pub struct ActivityTimeline {
    max_items: usize,
    next_sequence: u64,
    items: VecDeque<ActivityItemRecord>,
}

impl ActivityTimeline {
    #[must_use]
    pub fn new(max_items: usize) -> Self {
        Self {
            max_items: max_items.clamp(1, 100_000),
            next_sequence: 1,
            items: VecDeque::new(),
        }
    }

    pub fn push(&mut self, mut item: ActivityItemRecord) {
        item.sequence_no = self.next_sequence;
        self.next_sequence = self.next_sequence.saturating_add(1);
        self.items.push_back(item);
        while self.items.len() > self.max_items {
            self.items.pop_front();
        }
    }

    #[must_use]
    pub fn items(&self) -> &VecDeque<ActivityItemRecord> {
        &self.items
    }

    #[must_use]
    pub fn visible_window(&self, start: usize, count: usize) -> Vec<&ActivityItemRecord> {
        self.items.iter().skip(start).take(count).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(label: &str) -> ActivityItemRecord {
        ActivityItemRecord {
            id: ActivityItemId::new(),
            workspace_context_id: None,
            session_instance_id: None,
            tab_lineage_id: None,
            sequence_no: 0,
            created_at_ms: 0,
            state: ActivityState::Completed,
            persistence: ActivityPersistence::Metadata,
            item: ActivityItemRef::SessionMarker(label.to_owned()),
        }
    }

    #[test]
    fn timeline_assigns_monotonic_sequence_and_stays_bounded() {
        let mut timeline = ActivityTimeline::new(2);
        timeline.push(record("one"));
        timeline.push(record("two"));
        timeline.push(record("three"));
        let sequences = timeline
            .items()
            .iter()
            .map(|item| item.sequence_no)
            .collect::<Vec<_>>();
        assert_eq!(sequences, vec![2, 3]);
    }
}

const TOPOLOGY_SCHEMA_VERSION: u32 = 1;
const MAX_TOPOLOGY_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_PERSISTED_TABS: usize = 500;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum PersistedPaneKind {
    Local { cwd: PathBuf },
    Project { root: PathBuf },
    Ssh { host_id: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedTabState {
    pub tab_id: TabId,
    pub tab_lineage_id: TabLineageId,
    pub title: String,
    pub pinned: bool,
    pub color: String,
    pub pane_kind: PersistedPaneKind,
    pub draft: String,
    pub snapshot: ProjectionSnapshot,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedWorkspaceState {
    pub schema_version: u32,
    pub active_index: usize,
    pub tabs: Vec<PersistedTabState>,
}

impl Default for PersistedWorkspaceState {
    fn default() -> Self {
        Self {
            schema_version: TOPOLOGY_SCHEMA_VERSION,
            active_index: 0,
            tabs: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SessionTopologyStore {
    path: Option<PathBuf>,
    save_lock: Arc<Mutex<()>>,
}

#[derive(Debug, Error)]
pub enum SessionTopologyError {
    #[error("session topology storage directory is unavailable")]
    NoProjectDirectory,
    #[error("session topology I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("session topology is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported session topology schema version {0}")]
    UnsupportedSchema(u32),
}

impl Default for SessionTopologyStore {
    fn default() -> Self {
        Self::open_default()
    }
}

impl SessionTopologyStore {
    #[must_use]
    pub fn open_default() -> Self {
        let path = ProjectDirs::from("dev", "nexus", "NexusTerminal")
            .map(|dirs| dirs.data_local_dir().join("open-sessions.json"));
        Self {
            path,
            save_lock: Arc::new(Mutex::new(())),
        }
    }

    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    #[cfg(test)]
    fn at_path(path: PathBuf) -> Self {
        Self {
            path: Some(path),
            save_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn load(&self) -> Result<PersistedWorkspaceState, SessionTopologyError> {
        let path = self
            .path
            .as_ref()
            .ok_or(SessionTopologyError::NoProjectDirectory)?;
        if !path.exists() {
            return Ok(PersistedWorkspaceState::default());
        }
        if fs::metadata(path)?.len() > MAX_TOPOLOGY_FILE_BYTES {
            return Err(SessionTopologyError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "session topology exceeds the 128 MiB safety limit",
            )));
        }
        let bytes = fs::read(path)?;
        let state: PersistedWorkspaceState = serde_json::from_slice(&bytes)?;
        if state.schema_version != TOPOLOGY_SCHEMA_VERSION {
            return Err(SessionTopologyError::UnsupportedSchema(
                state.schema_version,
            ));
        }
        if state.tabs.len() > MAX_PERSISTED_TABS {
            return Err(SessionTopologyError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "session topology contains too many tabs",
            )));
        }
        Ok(state)
    }

    pub fn save(&self, state: &PersistedWorkspaceState) -> Result<(), SessionTopologyError> {
        // All clones share this lock. The UI may schedule a newer snapshot while a
        // previous atomic write is still flushing; serializing those writes avoids
        // races on the common temporary file and guarantees last-completed-write wins.
        let _save_guard = self
            .save_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let path = self
            .path
            .as_ref()
            .ok_or(SessionTopologyError::NoProjectDirectory)?;
        let parent = path
            .parent()
            .ok_or(SessionTopologyError::NoProjectDirectory)?;
        fs::create_dir_all(parent)?;
        secure_topology_directory(parent)?;
        let mut normalized = state.clone();
        normalized.schema_version = TOPOLOGY_SCHEMA_VERSION;
        normalized.tabs.truncate(MAX_PERSISTED_TABS);
        normalized.active_index = normalized
            .active_index
            .min(normalized.tabs.len().saturating_sub(1));
        let bytes = serde_json::to_vec(&normalized)?;
        if bytes.len() as u64 > MAX_TOPOLOGY_FILE_BYTES {
            return Err(SessionTopologyError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "session topology exceeds the 128 MiB safety limit",
            )));
        }
        let temporary = path.with_extension("json.tmp");
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&temporary)?;
        secure_topology_file(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)?;
        Ok(())
    }

    pub fn clear(&self) -> Result<(), SessionTopologyError> {
        let Some(path) = self.path.as_ref() else {
            return Err(SessionTopologyError::NoProjectDirectory);
        };
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(unix)]
fn secure_topology_directory(path: &Path) -> Result<(), std::io::Error> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn secure_topology_directory(_: &Path) -> Result<(), std::io::Error> {
    Ok(())
}

#[cfg(unix)]
fn secure_topology_file(path: &Path) -> Result<(), std::io::Error> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn secure_topology_file(_: &Path) -> Result<(), std::io::Error> {
    Ok(())
}

#[cfg(test)]
mod topology_tests {
    use super::*;

    #[test]
    fn empty_topology_round_trips() {
        let directory = tempfile::tempdir().expect("tempdir");
        let store = SessionTopologyStore::at_path(directory.path().join("open-sessions.json"));
        let value = PersistedWorkspaceState::default();
        store.save(&value).expect("save topology");
        let decoded = store.load().expect("load topology");
        assert_eq!(decoded.schema_version, TOPOLOGY_SCHEMA_VERSION);
        assert!(decoded.tabs.is_empty());
    }
}
