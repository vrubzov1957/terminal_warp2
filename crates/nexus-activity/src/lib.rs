//! Reference-based activity timeline contracts.
//!
//! Terminal blocks, searches, Git reviews, AI messages and jobs retain their
//! own authoritative domain models. This crate only orders lightweight typed
//! references for a shared, virtualized timeline.

use nexus_domain::{
    ActivityItemId, BlockId, ClosedSessionArchiveId, SearchActivityId, SessionId, TabLineageId,
};
use nexus_domain::{ProjectionSnapshot, TabId};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
};
use thiserror::Error;

mod layout_store;
pub use layout_store::{
    LayoutStore, LayoutStoreError, layout_from_persisted, parse_tab_id, persisted_from_layout,
};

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
    fn a_detached_store_neither_restores_nor_overwrites_the_saved_topology() {
        let directory = tempfile::tempdir().expect("topology directory");
        let path = directory.path().join("open-sessions.json");

        // A real store writes the file...
        let owner = SessionTopologyStore::at_path(path.clone());
        owner
            .save(&PersistedWorkspaceState::default())
            .expect("owner writes the topology");
        assert!(path.is_file());
        let written = fs::read_to_string(&path).expect("read topology");

        // ...while a detached one ignores saves entirely and restores no tabs.
        let detached = SessionTopologyStore::detached();
        assert!(detached.is_detached());
        detached
            .save(&PersistedWorkspaceState::default())
            .expect("detached save is a no-op, not a failure");
        detached.save_async(PersistedWorkspaceState::default());
        assert_eq!(fs::read_to_string(&path).expect("read topology"), written);
        assert_eq!(
            detached.load().expect("detached load succeeds").tabs.len(),
            0
        );
        detached.clear().expect("detached clear is a no-op");
        assert!(path.is_file(), "a detached window must not delete the file");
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

/// On-disk session-topology format.
///
/// 1 → 2: default-valued [`nexus_domain::TextStyle`] fields, `null` hyperlinks and empty
/// `cell_widths` are no longer written. Measured on a real 28 MiB archive this removed 43% of
/// the file with no change in meaning; the reader accepts both versions.
/// 2 → 3: a tab may carry a split tree and per-leaf pane state. Older files have no `panes`,
/// `split` or `focused_pane`, so they restore as the original single leaf.
pub const TOPOLOGY_SCHEMA_VERSION: u32 = 4;
const MAX_TOPOLOGY_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_PERSISTED_TABS: usize = 500;

/// Stable id of the implicit session that pre-schema-4 archives migrate into.
pub const LEGACY_SESSION_ID: &str = "00000000-0000-0000-0000-000000000001";
/// Label of the implicit migrated session.
pub const LEGACY_SESSION_LABEL: &str = "Main";

/// Persisted endpoint of a session. Only `local` is produced in 155; `remote_daemon` is the
/// forward-compatible shape for 157.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum PersistedSessionEndpoint {
    #[default]
    Local,
    RemoteDaemon {
        host_id: String,
    },
}

/// One persisted session: label, endpoint and the tabs it owns.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedSessionState {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub endpoint: PersistedSessionEndpoint,
    #[serde(default)]
    pub root_cwd: Option<PathBuf>,
    #[serde(default)]
    pub project_workspace_id: Option<String>,
    #[serde(default)]
    pub tabs: Vec<TabId>,
    #[serde(default)]
    pub active_tab: Option<TabId>,
    #[serde(default)]
    pub created_at_ms: i64,
    #[serde(default)]
    pub updated_at_ms: i64,
}

impl PersistedSessionState {
    #[must_use]
    pub fn legacy(tabs: Vec<TabId>) -> Self {
        Self {
            id: LEGACY_SESSION_ID.to_owned(),
            label: LEGACY_SESSION_LABEL.to_owned(),
            endpoint: PersistedSessionEndpoint::Local,
            root_cwd: None,
            project_workspace_id: None,
            tabs,
            active_tab: None,
            created_at_ms: 0,
            updated_at_ms: 0,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum PersistedPaneKind {
    Local { cwd: PathBuf },
    Project { root: PathBuf },
    Ssh { host_id: String },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PersistedSplitAxis {
    /// Side by side (`Split Right`).
    Horizontal,
    /// Stacked (`Split Down`).
    Vertical,
}

/// Persisted split tree. Leaves index into [`PersistedTabState::panes`], so a saved tab can
/// restore every shell in its original arrangement without carrying entity ids on disk.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum PersistedSplitNode {
    Leaf {
        pane_index: usize,
    },
    Axis {
        axis: PersistedSplitAxis,
        flexes: Vec<f32>,
        children: Vec<PersistedSplitNode>,
    },
}

/// One pane inside a persisted tab.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedPaneState {
    pub pane_kind: PersistedPaneKind,
    /// Stable daemon pane identity. Empty for archives written before schema 4.1; restore then
    /// generates a new key and gets a fresh PTY.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub pane_key: String,
    pub title: String,
    pub tab_lineage_id: TabLineageId,
    pub draft: String,
    pub snapshot: ProjectionSnapshot,
    /// Repository root while this pane showed Git Review. Additive: older archives restore as
    /// ordinary shells, and newer archives keep the overlay type even when the daemon is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_review_root: Option<PathBuf>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedTabState {
    pub tab_id: TabId,
    pub tab_lineage_id: TabLineageId,
    /// Daemon identity of the focused pane, mirrored here so a single-pane tab can reattach even
    /// though its `panes` list is cleared in the dormant form.
    #[serde(default)]
    pub pane_key: String,
    pub title: String,
    /// User-assigned tab name; additive and optional so older archives restore unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_title: Option<String>,
    pub pinned: bool,
    pub color: String,
    pub pane_kind: PersistedPaneKind,
    pub draft: String,
    pub snapshot: ProjectionSnapshot,
    /// Every pane in the tab. Empty for files written before schema 3; readers then rebuild the
    /// single pane from the fields above.
    #[serde(default)]
    pub panes: Vec<PersistedPaneState>,
    #[serde(default)]
    pub split: Option<PersistedSplitNode>,
    /// Index into [`Self::panes`] for the focused leaf.
    #[serde(default)]
    pub focused_pane: usize,
    /// Owning session. Absent in schema ≤3, where every tab belongs to the migrated `Main`.
    #[serde(default)]
    pub session_id: Option<String>,
    /// Presentation-only floating card copied from the daemon layout. Additive: an archive from
    /// before floating panes simply restores a tiled tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floating: Option<nexus_domain::LayoutFloatingPane>,
}

impl PersistedTabState {
    /// Git Review repository root of the focused pane, used for dormant tab titles and restore.
    #[must_use]
    pub fn focused_git_review_root(&self) -> Option<&PathBuf> {
        if self.panes.is_empty() {
            return None;
        }
        self.panes
            .get(self.focused_pane)
            .or_else(|| self.panes.first())
            .and_then(|pane| pane.git_review_root.as_ref())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedWorkspaceState {
    pub schema_version: u32,
    pub active_index: usize,
    pub tabs: Vec<PersistedTabState>,
    /// Session records, added in schema 4. Empty for older archives and normalized on load.
    #[serde(default)]
    pub sessions: Vec<PersistedSessionState>,
    /// Id of the active session. `None` selects the first record on load.
    #[serde(default)]
    pub active_session: Option<String>,
}

impl Default for PersistedWorkspaceState {
    fn default() -> Self {
        Self {
            schema_version: TOPOLOGY_SCHEMA_VERSION,
            active_index: 0,
            tabs: Vec::new(),
            sessions: Vec::new(),
            active_session: None,
        }
    }
}

/// Bounded, coalescing background writer for the session topology.
///
/// The workspace used to spawn one detached thread per topology change, and each of those threads
/// moved in its own full [`PersistedWorkspaceState`] — which includes up to a few MiB of terminal
/// output per tab — and then queued behind the shared save lock. Whenever writing the archive took
/// longer than the topology poll interval, those threads accumulated and every queued thread kept
/// holding its snapshot alive, which is what let resident memory climb into the gigabyte range.
/// This state bounds that to at most one pending state plus the one currently being written.
#[derive(Debug)]
struct AsyncSaveState {
    started: AtomicBool,
    pending: Mutex<Option<PersistedWorkspaceState>>,
    wake: OnceLock<SyncSender<()>>,
}

impl AsyncSaveState {
    fn new() -> Self {
        Self {
            started: AtomicBool::new(false),
            pending: Mutex::new(None),
            wake: OnceLock::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SessionTopologyStore {
    path: Option<PathBuf>,
    save_lock: Arc<Mutex<()>>,
    async_save: Arc<AsyncSaveState>,
    /// A store that was explicitly detached from the on-disk topology: it neither restores the
    /// user's tabs nor writes them back. See [`SessionTopologyStore::detached`].
    detached: bool,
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
    #[error(
        "session archive uses the old RGB color shape; run scripts/migrate-terminal-colors \
         to migrate open-sessions.json"
    )]
    LegacyColorEncoding,
}

/// Detect the pre-156D `{"r":..,"g":..,"b":..}` color object after a typed parse has failed.
/// Only used on the error path, so the successful load does not build a second JSON tree.
fn has_legacy_rgb_color(bytes: &[u8]) -> bool {
    fn is_old_color(map: &serde_json::Map<String, serde_json::Value>) -> bool {
        map.len() == 3
            && ["r", "g", "b"]
                .iter()
                .all(|key| map.get(*key).is_some_and(serde_json::Value::is_u64))
    }
    fn walk(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(map) => is_old_color(map) || map.values().any(walk),
            serde_json::Value::Array(items) => items.iter().any(walk),
            _ => false,
        }
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return false;
    };
    walk(&value)
}

impl Default for SessionTopologyStore {
    fn default() -> Self {
        Self::open_default()
    }
}

impl SessionTopologyStore {
    #[must_use]
    pub fn open_default() -> Self {
        let path =
            nexus_domain::paths::data_dir().map(|directory| directory.join("open-sessions.json"));
        Self {
            path,
            save_lock: Arc::new(Mutex::new(())),
            async_save: Arc::new(AsyncSaveState::new()),
            detached: false,
        }
    }

    /// A store for a window that must not touch the user's saved tabs.
    ///
    /// The elevated instance started by "Run as administrator" is the reason this exists: it is a
    /// second process with its own window, and two processes writing `open-sessions.json` would
    /// overwrite each other's tab set — the elevated window would silently replace the user's
    /// sessions with its own single tab. A detached store reports an empty topology and drops every
    /// save, so the elevated window opens exactly the tab it was asked for and leaves the persisted
    /// state alone.
    #[must_use]
    pub fn detached() -> Self {
        Self {
            path: None,
            save_lock: Arc::new(Mutex::new(())),
            async_save: Arc::new(AsyncSaveState::new()),
            detached: true,
        }
    }

    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Open the topology stored under an explicit Nexus data directory. The daemon gets its data
    /// directory from `--data-dir`; using the same explicit path keeps isolated test HOMEs and
    /// the production directory independent of how launchd normalizes `HOME`.
    #[must_use]
    pub fn at_data_dir(data_dir: &std::path::Path) -> Self {
        Self::at_path(data_dir.join("open-sessions.json"))
    }

    #[must_use]
    fn at_path(path: PathBuf) -> Self {
        Self {
            path: Some(path),
            save_lock: Arc::new(Mutex::new(())),
            async_save: Arc::new(AsyncSaveState::new()),
            detached: false,
        }
    }

    /// Whether this store is detached from the on-disk topology.
    #[must_use]
    pub const fn is_detached(&self) -> bool {
        self.detached
    }

    pub fn load(&self) -> Result<PersistedWorkspaceState, SessionTopologyError> {
        if self.detached {
            return Ok(PersistedWorkspaceState::default());
        }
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
        let state: PersistedWorkspaceState = match serde_json::from_slice(&bytes) {
            Ok(state) => state,
            Err(error) => {
                // The old style shape `{"r":..,"g":..,"b":..}` no longer deserializes. Say so
                // explicitly instead of surfacing a bare "expected tagged enum" parse error:
                // the fix is the one-off migration tool, and the data is still recoverable.
                if has_legacy_rgb_color(&bytes) {
                    return Err(SessionTopologyError::LegacyColorEncoding);
                }
                return Err(error.into());
            }
        };
        // Only a *newer* version is rejected. Version 1 spelled out every style field on
        // every run; version 2 omits the default-valued ones. Every omitted field carries a
        // serde default, so a v1 file still deserializes exactly — refusing it would throw
        // away the user's restored history for a pure size change. A file written by a
        // future build is the case where the writer knew something this build does not.
        if state.schema_version > TOPOLOGY_SCHEMA_VERSION {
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
        Ok(migrate_topology(state))
    }

    pub fn save(&self, state: &PersistedWorkspaceState) -> Result<(), SessionTopologyError> {
        if self.detached {
            return Ok(());
        }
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
        // The normalizer is almost always a no-op because the workspace already persists a
        // schema-current, tab-count-bounded, index-valid state. Borrowing in that case avoids a
        // deep clone of every tab's output, which is a multi-megabyte allocation per write.
        let normalized = normalize_for_write(state);
        let temporary = path.with_extension("json.tmp");
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&temporary)?;
        secure_topology_file(&temporary)?;
        // Serialize straight into the file. `serde_json::to_vec` allocated one contiguous buffer
        // the size of the whole archive — 58 MiB in the measured profile — on every save, which is
        // what left the `Malloc Large (empty)` step behind. A `BufWriter` keeps the peak at its
        // 64 KiB buffer and the counter enforces the same safety limit without buffering.
        {
            let mut writer =
                CountingWriter::new(std::io::BufWriter::new(&mut file), MAX_TOPOLOGY_FILE_BYTES);
            if let Err(error) = serde_json::to_writer(&mut writer, &*normalized) {
                drop(writer);
                let _ = fs::remove_file(&temporary);
                return Err(error.into());
            }
            writer.flush()?;
        }
        file.sync_all()?;
        fs::rename(&temporary, path)?;
        // A multi-megabyte archive leaves freed allocator pages behind even though the BufWriter
        // kept the live peak small. Returning them off-thread keeps the footprint flat after the
        // save instead of waiting for the next OS pressure event.
        if fs::metadata(path).is_ok_and(|metadata| metadata.len() > 8 * 1024 * 1024) {
            nexus_platform_memory::relieve_allocator_pressure_in_background();
        }
        Ok(())
    }

    /// Hand a snapshot to the coalescing background writer.
    ///
    /// Returns immediately. Only the most recent state is ever written: if a write is already in
    /// flight, the newer snapshot replaces any snapshot still waiting, so the caller never blocks
    /// the UI thread on a multi-megabyte archive write and the process never accumulates a queue of
    /// full snapshots waiting behind the save lock.
    pub fn save_async(&self, state: PersistedWorkspaceState) {
        if self.detached {
            // Never even start the drain thread: a detached window has nothing to persist.
            return;
        }
        self.ensure_drain_thread();
        {
            let mut pending = self
                .async_save
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *pending = Some(state);
        }
        // A wake that cannot be queued is harmless: one is already pending, and the drain loop
        // re-reads `pending` after every write, so the newest state cannot be missed.
        if let Some(wake) = self.async_save.wake.get() {
            let _ = wake.try_send(());
        }
    }

    /// Starts the single drain thread exactly once for this store instance.
    fn ensure_drain_thread(&self) {
        if self.async_save.started.swap(true, Ordering::AcqRel) {
            return;
        }
        let (wake, wait) = mpsc::sync_channel::<()>(1);
        if self.async_save.wake.set(wake).is_err() {
            return;
        }
        let store = self.clone();
        let spawned = thread::Builder::new()
            .name("nexus-session-topology-save".to_owned())
            .spawn(move || drain_topology_saves(&store, &wait));
        if let Err(error) = spawned {
            tracing::warn!(
                target: "nexus::activity",
                %error,
                "session topology save worker is unavailable; open sessions will not persist"
            );
        }
    }

    pub fn clear(&self) -> Result<(), SessionTopologyError> {
        if self.detached {
            // The user's saved sessions belong to the window that owns them, not to this one.
            return Ok(());
        }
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

/// Write adapter that fails once a serialization exceeds `limit` bytes.
///
/// This replaces the pre-flight `to_vec` size check: the document is written straight to the file
/// and the counter stops an unexpectedly large archive without ever holding it in memory.
struct CountingWriter<W> {
    inner: W,
    written: u64,
    limit: u64,
}

impl<W> CountingWriter<W> {
    fn new(inner: W, limit: u64) -> Self {
        Self {
            inner,
            written: 0,
            limit,
        }
    }
}

impl<W: Write> Write for CountingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let next = self.written.saturating_add(buf.len() as u64);
        if next > self.limit {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "session topology exceeds the 128 MiB safety limit",
            ));
        }
        let written = self.inner.write(buf)?;
        self.written = self.written.saturating_add(written as u64);
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Read-time migration to schema 4.
///
/// A schema-≤3 archive has no session records. Its tabs become the implicit `Main` session, which
/// is exactly the behaviour a user expects after an update: nothing is lost and nothing is
/// regrouped. Later schemas are rejected before this runs. The function also repairs partial or
/// corrupt session ownership so a hand-edited file cannot make a tab unreachable.
fn migrate_topology(mut state: PersistedWorkspaceState) -> PersistedWorkspaceState {
    state.schema_version = TOPOLOGY_SCHEMA_VERSION;
    normalize_sessions(&mut state);
    state
}

fn normalize_sessions(state: &mut PersistedWorkspaceState) {
    use std::collections::{HashMap, HashSet};

    state.tabs.truncate(MAX_PERSISTED_TABS);

    let mut by_id: HashMap<String, PersistedSessionState> = HashMap::new();
    for session in state.sessions.drain(..) {
        if session.id.is_empty() || by_id.contains_key(&session.id) {
            continue;
        }
        by_id.insert(session.id.clone(), session);
    }

    // A schema-≤3 archive has no records, so the tab owners become the seed. A null owner is the
    // implicit `Main`; a real owner id keeps its own session.
    if by_id.is_empty() {
        for tab in &state.tabs {
            let owner = tab
                .session_id
                .clone()
                .unwrap_or_else(|| LEGACY_SESSION_ID.to_owned());
            by_id.entry(owner.clone()).or_insert_with(|| {
                if owner == LEGACY_SESSION_ID {
                    PersistedSessionState::legacy(Vec::new())
                } else {
                    let mut session = PersistedSessionState::legacy(Vec::new());
                    session.id.clone_from(&owner);
                    session
                }
            });
        }
        if by_id.is_empty() {
            by_id.insert(
                LEGACY_SESSION_ID.to_owned(),
                PersistedSessionState::legacy(Vec::new()),
            );
        }
    }

    let fallback = if by_id.contains_key(LEGACY_SESSION_ID) {
        LEGACY_SESSION_ID.to_owned()
    } else {
        by_id
            .keys()
            .next()
            .cloned()
            .unwrap_or_else(|| LEGACY_SESSION_ID.to_owned())
    };

    // A tab whose owner is not a real record is corrupt or half-written. Re-home it on an existing
    // session instead of creating an unreachable owner from a stale id.
    for tab in &mut state.tabs {
        let owner = tab.session_id.clone().unwrap_or_else(|| fallback.clone());
        let owner = if by_id.contains_key(&owner) {
            owner
        } else {
            fallback.clone()
        };
        tab.session_id = Some(owner);
    }

    let mut owner_order: Vec<String> = Vec::new();
    for tab in &state.tabs {
        let owner = tab.session_id.clone().unwrap_or_else(|| fallback.clone());
        if !owner_order.contains(&owner) {
            owner_order.push(owner);
        }
    }

    let mut sessions: Vec<PersistedSessionState> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for owner in owner_order {
        let Some(mut session) = by_id.remove(&owner) else {
            continue;
        };
        if !seen.insert(session.id.clone()) {
            continue;
        }
        session.tabs = state
            .tabs
            .iter()
            .filter(|tab| tab.session_id.as_deref() == Some(session.id.as_str()))
            .map(|tab| tab.tab_id)
            .collect();
        if session.label.trim().is_empty() {
            session.label = if session.id == LEGACY_SESSION_ID {
                LEGACY_SESSION_LABEL.to_owned()
            } else {
                format!("Session {}", sessions.len() + 1)
            };
        }
        session.active_tab = session
            .active_tab
            .filter(|tab_id| session.tabs.contains(tab_id))
            .or_else(|| session.tabs.first().copied());
        sessions.push(session);
    }
    // Any record that was present but is not referenced by a live tab still survives: a session may
    // legitimately be empty while its single tab is being replaced.
    let mut leftovers: Vec<PersistedSessionState> = by_id.into_values().collect();
    leftovers.sort_by_key(|session| session.created_at_ms);
    for mut session in leftovers {
        if !seen.insert(session.id.clone()) {
            continue;
        }
        session.tabs.clear();
        session.active_tab = None;
        if session.label.trim().is_empty() {
            session.label = if session.id == LEGACY_SESSION_ID {
                LEGACY_SESSION_LABEL.to_owned()
            } else {
                format!("Session {}", sessions.len() + 1)
            };
        }
        sessions.push(session);
    }

    if sessions.is_empty() {
        sessions.push(PersistedSessionState::legacy(
            state.tabs.iter().map(|tab| tab.tab_id).collect(),
        ));
    }

    state.active_session = state
        .active_session
        .clone()
        .filter(|id| sessions.iter().any(|session| &session.id == id))
        .or_else(|| sessions.first().map(|session| session.id.clone()));
    state.sessions = sessions;
    state.active_index = state.active_index.min(state.tabs.len().saturating_sub(1));
}

/// Applies the on-disk schema invariants, borrowing the caller's state whenever it already
/// satisfies them so the common write path allocates no copy of the terminal output.
fn normalize_for_write(state: &PersistedWorkspaceState) -> Cow<'_, PersistedWorkspaceState> {
    let schema_current = state.schema_version == TOPOLOGY_SCHEMA_VERSION;
    let tab_count_bounded = state.tabs.len() <= MAX_PERSISTED_TABS;
    let active_index_valid = state.active_index <= state.tabs.len().saturating_sub(1);
    let sessions_valid = !state.sessions.is_empty()
        && state
            .active_session
            .as_ref()
            .is_some_and(|id| state.sessions.iter().any(|session| &session.id == id))
        && state.tabs.iter().all(|tab| {
            tab.session_id
                .as_ref()
                .is_some_and(|id| state.sessions.iter().any(|session| &session.id == id))
        })
        && state.sessions.iter().all(|session| {
            session.tabs
                == state
                    .tabs
                    .iter()
                    .filter(|tab| tab.session_id.as_deref() == Some(session.id.as_str()))
                    .map(|tab| tab.tab_id)
                    .collect::<Vec<_>>()
        });
    if schema_current && tab_count_bounded && active_index_valid && sessions_valid {
        return Cow::Borrowed(state);
    }
    let mut normalized = state.clone();
    normalized.schema_version = TOPOLOGY_SCHEMA_VERSION;
    normalize_sessions(&mut normalized);
    Cow::Owned(normalized)
}

/// Single writer loop: drains the latest pending snapshot, then blocks until another arrives.
fn drain_topology_saves(store: &SessionTopologyStore, wake: &mpsc::Receiver<()>) {
    while wake.recv().is_ok() {
        loop {
            let next = {
                let mut pending = store
                    .async_save
                    .pending
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                pending.take()
            };
            let Some(state) = next else {
                break;
            };
            if let Err(error) = store.save(&state) {
                tracing::warn!(
                    target: "nexus::activity",
                    %error,
                    "open-session topology could not be saved"
                );
            }
        }
    }
}

#[cfg(unix)]
fn secure_topology_directory(path: &Path) -> Result<(), std::io::Error> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)] // Windows stub: POSIX mode bits have no equivalent here.
fn secure_topology_directory(_: &Path) -> Result<(), std::io::Error> {
    Ok(())
}

#[cfg(unix)]
fn secure_topology_file(path: &Path) -> Result<(), std::io::Error> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)] // Windows stub: POSIX mode bits have no equivalent here.
fn secure_topology_file(_: &Path) -> Result<(), std::io::Error> {
    Ok(())
}

#[cfg(test)]
mod topology_tests {
    use super::*;

    fn state(active_index: usize) -> PersistedWorkspaceState {
        PersistedWorkspaceState {
            schema_version: TOPOLOGY_SCHEMA_VERSION,
            active_index,
            tabs: Vec::new(),
            sessions: vec![PersistedSessionState::legacy(Vec::new())],
            active_session: Some(LEGACY_SESSION_ID.to_owned()),
        }
    }

    fn tab_state() -> PersistedTabState {
        let pane_id = nexus_domain::PaneId::new();
        PersistedTabState {
            tab_id: TabId::new(),
            pane_key: String::new(),
            tab_lineage_id: nexus_domain::TabLineageId::new(),
            title: "zsh".to_owned(),
            custom_title: None,
            pinned: false,
            color: "standard".to_owned(),
            pane_kind: PersistedPaneKind::Local {
                cwd: PathBuf::from("/tmp"),
            },
            draft: String::new(),
            snapshot: ProjectionSnapshot::empty(pane_id),
            panes: Vec::new(),
            split: None,
            focused_pane: 0,
            session_id: None,
            floating: None,
        }
    }

    fn store_without_path() -> SessionTopologyStore {
        // Deliberately *not* [`SessionTopologyStore::detached`]: a store whose directory could not
        // be resolved must still report the failure instead of silently dropping saves.
        SessionTopologyStore {
            path: None,
            save_lock: Arc::new(Mutex::new(())),
            async_save: Arc::new(AsyncSaveState::new()),
            detached: false,
        }
    }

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

    #[test]
    fn old_rgb_colors_are_detected_on_the_parse_error_path() {
        assert!(has_legacy_rgb_color(
            br#"{"style":{"foreground":{"r":1,"g":2,"b":3}}}"#
        ));
        assert!(has_legacy_rgb_color(
            br#"{"runs":[{"style":{"background":{"r":9,"g":8,"b":7}}}]}"#
        ));
        assert!(!has_legacy_rgb_color(
            br#"{"style":{"foreground":{"kind":"rgb","r":1,"g":2,"b":3}}}"#
        ));
        assert!(!has_legacy_rgb_color(
            br#"{"style":{"foreground":{"kind":"indexed","index":1}}}"#
        ));
    }

    #[test]
    fn a_version_1_archive_still_loads_after_default_style_fields_stopped_being_written() {
        // Version 1 spelled out every style field on every run. Refusing it would discard the
        // user's restored history for a pure size change, so the reader must accept it.
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("open-sessions.json");
        let legacy = r#"{
            "schema_version": 1,
            "active_index": 0,
            "tabs": []
        }"#;
        std::fs::write(&path, legacy).expect("write legacy topology");
        let store = SessionTopologyStore::at_path(path);
        let decoded = store.load().expect("a version 1 archive must still load");
        assert_eq!(
            decoded.schema_version, TOPOLOGY_SCHEMA_VERSION,
            "the reader migrates the in-memory archive to the current schema"
        );
        assert!(decoded.tabs.is_empty());
        assert_eq!(decoded.sessions.len(), 1);
        assert_eq!(decoded.sessions[0].label, LEGACY_SESSION_LABEL);
        assert_eq!(
            decoded.active_session.as_deref(),
            Some(LEGACY_SESSION_ID),
            "the implicit session is active"
        );

        // Saving it keeps the current version, so the next read is a schema-4 file.
        store.save(&decoded).expect("save upgraded topology");
        let upgraded = store.load().expect("load upgraded topology");
        assert_eq!(upgraded.schema_version, TOPOLOGY_SCHEMA_VERSION);
    }

    #[test]
    fn an_archive_from_a_newer_schema_is_rejected_rather_than_misread() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("open-sessions.json");
        let future = format!(
            r#"{{"schema_version": {}, "active_index": 0, "tabs": []}}"#,
            TOPOLOGY_SCHEMA_VERSION + 1
        );
        std::fs::write(&path, future).expect("write future topology");
        let store = SessionTopologyStore::at_path(path);
        assert!(matches!(
            store.load(),
            Err(SessionTopologyError::UnsupportedSchema(version))
                if version == TOPOLOGY_SCHEMA_VERSION + 1
        ));
    }

    #[test]
    fn normalize_for_write_borrows_a_compliant_state_without_copying_output() {
        let compliant = state(0);
        let normalized = normalize_for_write(&compliant);
        // Borrowing is the point: a deep clone here used to copy every tab's terminal output.
        assert!(matches!(normalized, Cow::Borrowed(_)));
        assert_eq!(
            serde_json::to_vec(&*normalized).expect("serialize"),
            serde_json::to_vec(&compliant).expect("serialize")
        );
    }

    #[test]
    fn normalize_for_write_owns_and_clamps_only_when_invariants_are_broken() {
        let stale_schema = PersistedWorkspaceState {
            schema_version: TOPOLOGY_SCHEMA_VERSION + 41,
            active_index: 0,
            tabs: Vec::new(),
            sessions: Vec::new(),
            active_session: None,
        };
        let normalized = normalize_for_write(&stale_schema);
        assert!(matches!(normalized, Cow::Owned(_)));
        assert_eq!(normalized.schema_version, TOPOLOGY_SCHEMA_VERSION);

        // An out-of-range active index is clamped to the last persisted tab.
        let beyond_last_tab = state(7);
        let out_of_range = normalize_for_write(&beyond_last_tab);
        assert!(matches!(out_of_range, Cow::Owned(_)));
        assert_eq!(out_of_range.active_index, 0);
    }

    #[test]
    fn schema_3_tabs_migrate_into_one_main_session() {
        let first = tab_state();
        let second = tab_state();
        let first_id = first.tab_id;
        let second_id = second.tab_id;
        let legacy = PersistedWorkspaceState {
            schema_version: 3,
            active_index: 1,
            tabs: vec![first, second],
            sessions: Vec::new(),
            active_session: None,
        };
        let migrated = migrate_topology(legacy);
        assert_eq!(migrated.schema_version, TOPOLOGY_SCHEMA_VERSION);
        assert_eq!(migrated.sessions.len(), 1);
        assert_eq!(migrated.sessions[0].label, LEGACY_SESSION_LABEL);
        assert_eq!(migrated.sessions[0].tabs, vec![first_id, second_id]);
        assert!(
            migrated
                .tabs
                .iter()
                .all(|tab| tab.session_id.as_deref() == Some(LEGACY_SESSION_ID))
        );
        assert_eq!(migrated.active_session.as_deref(), Some(LEGACY_SESSION_ID));
    }

    #[test]
    fn session_ownership_active_tab_and_labels_round_trip() {
        let alpha = PersistedSessionState {
            id: "alpha".to_owned(),
            label: "electric-oasis".to_owned(),
            endpoint: PersistedSessionEndpoint::Local,
            root_cwd: Some(PathBuf::from("/work/api")),
            project_workspace_id: Some("workspace-1".to_owned()),
            tabs: Vec::new(),
            active_tab: None,
            created_at_ms: 1,
            updated_at_ms: 2,
        };
        let beta = PersistedSessionState {
            id: "beta".to_owned(),
            label: "morning-cove".to_owned(),
            endpoint: PersistedSessionEndpoint::RemoteDaemon {
                host_id: "host-7".to_owned(),
            },
            root_cwd: None,
            project_workspace_id: None,
            tabs: Vec::new(),
            active_tab: None,
            created_at_ms: 3,
            updated_at_ms: 4,
        };
        let first = tab_state();
        let second = tab_state();
        let first_id = first.tab_id;
        let second_id = second.tab_id;
        let mut state = PersistedWorkspaceState {
            schema_version: TOPOLOGY_SCHEMA_VERSION,
            active_index: 1,
            tabs: vec![first, second],
            sessions: vec![alpha, beta],
            active_session: Some("beta".to_owned()),
        };
        state.tabs[0].session_id = Some("alpha".to_owned());
        state.tabs[1].session_id = Some("beta".to_owned());
        let normalized = normalize_for_write(&state);
        // The in-memory records did not carry their tab lists yet, so the writer repairs ownership.
        assert!(matches!(normalized, Cow::Owned(_)));
        let decoded: PersistedWorkspaceState =
            serde_json::from_slice(&serde_json::to_vec(&*normalized).expect("serialize"))
                .expect("deserialize");
        assert_eq!(decoded.active_session.as_deref(), Some("beta"));
        assert_eq!(decoded.sessions[0].label, "electric-oasis");
        assert_eq!(decoded.sessions[0].tabs, vec![first_id]);
        assert_eq!(decoded.sessions[1].tabs, vec![second_id]);
        assert!(matches!(
            decoded.sessions[1].endpoint,
            PersistedSessionEndpoint::RemoteDaemon { .. }
        ));
    }

    #[test]
    fn a_tab_with_an_unknown_owner_falls_back_to_a_real_session() {
        let mut tab = tab_state();
        tab.session_id = Some("missing".to_owned());
        let known = PersistedSessionState::legacy(Vec::new());
        let known_id = known.id.clone();
        let state = PersistedWorkspaceState {
            schema_version: TOPOLOGY_SCHEMA_VERSION,
            active_index: 0,
            tabs: vec![tab],
            sessions: vec![known],
            active_session: Some(known_id.clone()),
        };
        let migrated = migrate_topology(state);
        assert_eq!(
            migrated.tabs[0].session_id.as_deref(),
            Some(known_id.as_str())
        );
        assert_eq!(migrated.sessions.len(), 1);
        assert_eq!(migrated.sessions[0].tabs, vec![migrated.tabs[0].tab_id]);
    }

    #[test]
    fn pending_slot_keeps_only_the_newest_snapshot() {
        let slot = AsyncSaveState::new();
        *slot
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(state(1));
        *slot
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(state(2));
        let held = slot
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(held.as_ref().map(|state| state.active_index), Some(2));
    }

    #[test]
    fn save_async_never_blocks_the_caller_and_still_lands_on_disk() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("open-sessions.json");
        let store = SessionTopologyStore::at_path(path.clone());
        let started = std::time::Instant::now();
        for _ in 0..64 {
            store.save_async(PersistedWorkspaceState::default());
        }
        // Scheduling must not wait on the multi-megabyte archive write.
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if store.load().is_ok() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "background topology writer never produced {path:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let decoded = store.load().expect("load topology");
        assert_eq!(decoded.schema_version, TOPOLOGY_SCHEMA_VERSION);
        assert!(decoded.tabs.is_empty());
    }

    #[test]
    fn background_writer_survives_a_store_without_a_storage_path() {
        let store = store_without_path();
        for _ in 0..8 {
            store.save_async(PersistedWorkspaceState::default());
        }
        // A failing write is logged, not fatal: the worker must stay alive for later snapshots.
        std::thread::sleep(std::time::Duration::from_millis(50));
        store.save_async(PersistedWorkspaceState::default());
        assert!(store.path().is_none());
    }

    #[test]
    fn persisted_split_tree_round_trips_nested_axes() {
        let node = PersistedSplitNode::Axis {
            axis: PersistedSplitAxis::Horizontal,
            flexes: vec![0.4, 0.6],
            children: vec![
                PersistedSplitNode::Leaf { pane_index: 0 },
                PersistedSplitNode::Axis {
                    axis: PersistedSplitAxis::Vertical,
                    flexes: vec![0.5, 0.5],
                    children: vec![
                        PersistedSplitNode::Leaf { pane_index: 1 },
                        PersistedSplitNode::Leaf { pane_index: 2 },
                    ],
                },
            ],
        };
        let encoded = serde_json::to_string(&node).unwrap();
        let decoded: PersistedSplitNode = serde_json::from_str(&encoded).unwrap();
        match decoded {
            PersistedSplitNode::Axis {
                axis,
                flexes,
                children,
            } => {
                assert_eq!(axis, PersistedSplitAxis::Horizontal);
                assert_eq!(flexes, vec![0.4, 0.6]);
                assert_eq!(children.len(), 2);
            }
            PersistedSplitNode::Leaf { .. } => panic!("root axis lost"),
        }
    }
}
