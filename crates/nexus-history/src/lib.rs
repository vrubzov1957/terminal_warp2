//! Local-first command history backed by SQLite/WAL/FTS5 with a bounded hot
//! cache and an in-memory fail-open mode.

use flume::{Receiver, Sender};
use nexus_domain::{
    BlockId, CommandSource, HistoryConfig, HistoryEntryId, ProfileId, SessionId, TabLineageId,
    likely_concatenated_history_commands,
};
use parking_lot::RwLock;
use regex::Regex;
use rusqlite::{Connection, OpenFlags, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::Duration,
};
use thiserror::Error;
use time::OffsetDateTime;
use uuid::Uuid;

const WRITER_QUEUE_CAPACITY: usize = 1_024;
const READ_QUEUE_CAPACITY: usize = 256;
const DEFAULT_RESULT_LIMIT: usize = 100;
const DEFAULT_TRANSITION_LIMIT: usize = 25;
const MAX_TRANSITION_PREVIOUS: usize = 2;
const TRANSITION_CACHE_MAX_ENTRIES: usize = 8_192;
const TRANSITION_CACHE_MAX_BYTES: usize = 8 * 1024 * 1024;
const SCHEMA_VERSION: i64 = 6;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryPrivacyClass {
    Normal,
    Redacted,
    SensitiveSkipped,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: HistoryEntryId,
    pub command: String,
    pub normalized_command: String,
    pub shell_family: String,
    pub profile_id: Option<ProfileId>,
    pub session_id: Option<SessionId>,
    pub tab_lineage_id: Option<TabLineageId>,
    /// Stable daemon pane identity (persisted in layout/archive). Up/Down in a split tab is
    /// scoped by this key so sibling panes of one tab never share each other's commands.
    #[serde(default)]
    pub pane_key: Option<String>,
    pub block_id: Option<BlockId>,
    pub source: CommandSource,
    pub cwd: Option<PathBuf>,
    pub git_root: Option<PathBuf>,
    pub git_branch: Option<String>,
    pub project_workspace_id: Option<String>,
    pub session_template_id: Option<String>,
    pub workspace_generation: Option<u64>,
    #[serde(default)]
    pub remote_context: bool,
    pub started_at: OffsetDateTime,
    pub duration_ms: Option<u64>,
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub repeated_count: u32,
    pub first_seen_at: OffsetDateTime,
    pub last_seen_at: OffsetDateTime,
    pub privacy_class: HistoryPrivacyClass,
}

#[derive(Clone, Debug)]
pub struct HistoryRecordDraft {
    pub command: String,
    pub shell_family: String,
    pub profile_id: Option<ProfileId>,
    pub session_id: SessionId,
    pub tab_lineage_id: TabLineageId,
    pub pane_key: Option<String>,
    pub block_id: BlockId,
    pub source: CommandSource,
    pub cwd: Option<PathBuf>,
    pub git_root: Option<PathBuf>,
    pub git_branch: Option<String>,
    pub project_workspace_id: Option<String>,
    pub session_template_id: Option<String>,
    pub workspace_generation: Option<u64>,
    pub remote_context: bool,
    pub started_at: OffsetDateTime,
    pub incognito: bool,
}

#[derive(Clone, Debug, Default)]
pub struct HistoryCompletion {
    pub duration_ms: Option<u64>,
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub cwd_after: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct HistorySearchRequest {
    pub request_generation: u64,
    pub query: String,
    pub cwd: Option<PathBuf>,
    pub git_root: Option<PathBuf>,
    pub project_workspace_id: Option<String>,
    pub session_template_id: Option<String>,
    pub session_id: Option<SessionId>,
    pub tab_lineage_id: Option<TabLineageId>,
    pub pane_key: Option<String>,
    pub remote_context: Option<bool>,
    pub failures_only: bool,
    pub user_commands_only: bool,
    pub limit: usize,
}

impl Default for HistorySearchRequest {
    fn default() -> Self {
        Self {
            request_generation: 0,
            query: String::new(),
            cwd: None,
            git_root: None,
            project_workspace_id: None,
            session_template_id: None,
            session_id: None,
            tab_lineage_id: None,
            pane_key: None,
            remote_context: None,
            failures_only: false,
            user_commands_only: false,
            limit: DEFAULT_RESULT_LIMIT,
        }
    }
}

#[derive(Clone, Debug)]
pub struct HistorySearchResult {
    pub request_generation: u64,
    pub entries: Vec<HistoryEntry>,
    pub degraded: bool,
}

#[derive(Clone, Debug)]
pub struct HistoryTransitionRequest {
    pub request_generation: u64,
    pub completed_command: String,
    pub shell_family: String,
    pub session_id: SessionId,
    pub tab_lineage_id: TabLineageId,
    pub cwd: Option<PathBuf>,
    pub git_root: Option<PathBuf>,
    pub git_branch: Option<String>,
    pub project_workspace_id: Option<String>,
    pub session_template_id: Option<String>,
    pub exit_code: Option<i32>,
    pub remote_context: bool,
    pub max_examples: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoryTransitionEntry {
    pub command: String,
    pub normalized_command: String,
    pub shell_family: String,
    pub session_id: Option<SessionId>,
    pub tab_lineage_id: Option<TabLineageId>,
    pub block_id: Option<BlockId>,
    pub source: CommandSource,
    pub cwd: Option<PathBuf>,
    pub git_root: Option<PathBuf>,
    pub git_branch: Option<String>,
    pub project_workspace_id: Option<String>,
    pub session_template_id: Option<String>,
    pub remote_context: bool,
    pub started_at: OffsetDateTime,
    pub exit_code: Option<i32>,
    pub repeated_count: u32,
}

impl From<&HistoryEntry> for HistoryTransitionEntry {
    fn from(entry: &HistoryEntry) -> Self {
        Self {
            command: entry.command.clone(),
            normalized_command: entry.normalized_command.clone(),
            shell_family: entry.shell_family.clone(),
            session_id: entry.session_id,
            tab_lineage_id: entry.tab_lineage_id,
            block_id: entry.block_id,
            source: entry.source,
            cwd: entry.cwd.clone(),
            git_root: entry.git_root.clone(),
            git_branch: entry.git_branch.clone(),
            project_workspace_id: entry.project_workspace_id.clone(),
            session_template_id: entry.session_template_id.clone(),
            remote_context: entry.remote_context,
            started_at: entry.started_at,
            exit_code: entry.exit_code,
            repeated_count: entry.repeated_count,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoryTransition {
    pub previous: Vec<HistoryTransitionEntry>,
    pub anchor: HistoryTransitionEntry,
    pub next: HistoryTransitionEntry,
    pub context_score: i32,
    pub observation_weight: u32,
}

#[derive(Clone, Debug)]
pub struct HistoryTransitionResult {
    pub request_generation: u64,
    pub transitions: Vec<HistoryTransition>,
    pub exact_invocation_examples: usize,
    pub persistent_cache_examples: usize,
}

#[derive(Clone, Debug)]
pub enum HistoryRecordOutcome {
    Stored(HistoryEntryId),
    Deduplicated(HistoryEntryId),
    Skipped(HistorySkipReason),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HistorySkipReason {
    Disabled,
    Paused,
    Incognito,
    Empty,
    LeadingSpace,
    Secret,
    ControlCharacter,
}

#[derive(Clone, Debug)]
pub struct HistoryStatus {
    pub persistent: bool,
    pub paused: bool,
    pub database_path: Option<PathBuf>,
    pub notice: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HistoryClearScope {
    All,
    CurrentDirectory(PathBuf),
    Repository(PathBuf),
    Session(SessionId),
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HistoryRepairReport {
    pub scanned_entries: usize,
    pub removed_entries: usize,
    pub suspicious_commands: usize,
}

#[derive(Debug, Error)]
pub enum HistoryError {
    #[error("history worker is unavailable")]
    WorkerUnavailable,
    #[error("history request queue is full")]
    QueueFull,
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("history response timed out")]
    Timeout,
}

#[derive(Clone)]
pub struct HistoryService {
    inner: Arc<HistoryServiceInner>,
}

impl std::fmt::Debug for HistoryService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryService")
            .field("status", &self.status())
            .finish_non_exhaustive()
    }
}

struct HistoryServiceInner {
    config: HistoryConfig,
    writer_tx: Sender<WriterCommand>,
    read_tx: Sender<ReadCommand>,
    cache: Arc<RwLock<HotCache>>,
    transition_cache: Arc<RwLock<TransitionCache>>,
    status: Arc<RwLock<HistoryStatus>>,
    paused: Arc<RwLock<bool>>,
    redactor: Redactor,
}

impl Drop for HistoryServiceInner {
    fn drop(&mut self) {
        let _ = self.writer_tx.try_send(WriterCommand::Shutdown);
        let _ = self.read_tx.try_send(ReadCommand::Shutdown);
    }
}

impl HistoryService {
    #[must_use]
    pub fn open(config: HistoryConfig) -> Self {
        let database_path = history_database_path();
        let status = Arc::new(RwLock::new(HistoryStatus {
            persistent: false,
            paused: false,
            database_path: database_path.clone(),
            notice: None,
        }));
        let cache = Arc::new(RwLock::new(HotCache::new(
            config.hot_cache_entries,
            config.hot_cache_mib.saturating_mul(1024 * 1024),
        )));
        let transition_cache = Arc::new(RwLock::new(TransitionCache::new(
            config
                .hot_cache_entries
                .clamp(1, TRANSITION_CACHE_MAX_ENTRIES),
            config
                .hot_cache_mib
                .saturating_mul(1024 * 1024)
                .clamp(1, TRANSITION_CACHE_MAX_BYTES),
        )));
        let paused = Arc::new(RwLock::new(false));
        let redactor = Redactor::from_config(&config);
        let (writer_tx, writer_rx) = flume::bounded(WRITER_QUEUE_CAPACITY);
        let (read_tx, read_rx) = flume::bounded(READ_QUEUE_CAPACITY);

        let prepared_path = database_path.and_then(|path| match prepare_database(&path) {
            Ok(()) => {
                let mut current = status.write();
                current.persistent = true;
                Some(path)
            }
            Err(error) => {
                status.write().notice = Some(format!(
                    "Persistent history unavailable; using in-memory history: {error}"
                ));
                tracing::warn!(%error, "history persistence degraded");
                None
            }
        });

        spawn_writer(
            prepared_path.clone(),
            config.clone(),
            writer_rx,
            Arc::clone(&cache),
            Arc::clone(&status),
            Arc::clone(&paused),
        );
        for index in 0..2 {
            spawn_reader(
                index,
                prepared_path.clone(),
                read_rx.clone(),
                Arc::clone(&cache),
                Arc::clone(&transition_cache),
            );
        }
        if let Some(path) = prepared_path {
            warm_cache(&path, Arc::clone(&cache));
        }

        Self {
            inner: Arc::new(HistoryServiceInner {
                config,
                writer_tx,
                read_tx,
                cache,
                transition_cache,
                status,
                paused,
                redactor,
            }),
        }
    }

    #[must_use]
    pub fn status(&self) -> HistoryStatus {
        let mut status = self.inner.status.read().clone();
        status.paused = *self.inner.paused.read();
        status
    }

    pub fn set_paused(&self, paused: bool) -> Result<(), HistoryError> {
        *self.inner.paused.write() = paused;
        self.inner
            .writer_tx
            .try_send(WriterCommand::SetPaused(paused))
            .map_err(|error| map_try_send(&error))
    }

    #[must_use]
    pub fn record(
        &self,
        draft: HistoryRecordDraft,
    ) -> Receiver<Result<HistoryRecordOutcome, HistoryError>> {
        let (tx, rx) = flume::bounded(1);
        let outcome = self.preflight(&draft);
        if let Err(reason) = outcome {
            let _ = tx.send(Ok(HistoryRecordOutcome::Skipped(reason)));
            return rx;
        }
        self.inner
            .transition_cache
            .write()
            .push(history_entry_from_draft(&draft, OffsetDateTime::now_utc()));
        let command = WriterCommand::Record {
            draft: Box::new(draft),
            reply: tx,
        };
        if let Err(error) = self.inner.writer_tx.try_send(command) {
            match error {
                flume::TrySendError::Full(WriterCommand::Record { reply, .. }) => {
                    let _ = reply.send(Err(HistoryError::QueueFull));
                }
                flume::TrySendError::Disconnected(WriterCommand::Record { reply, .. }) => {
                    let _ = reply.send(Err(HistoryError::WorkerUnavailable));
                }
                _ => {}
            }
        }
        rx
    }

    pub fn complete(
        &self,
        block_id: BlockId,
        completion: HistoryCompletion,
    ) -> Result<(), HistoryError> {
        self.inner
            .transition_cache
            .write()
            .complete(block_id, &completion);
        self.inner
            .writer_tx
            .try_send(WriterCommand::Complete {
                block_id,
                completion,
            })
            .map_err(|error| map_try_send(&error))
    }

    #[must_use]
    pub fn search(
        &self,
        mut request: HistorySearchRequest,
    ) -> Receiver<Result<HistorySearchResult, HistoryError>> {
        request.limit = request.limit.clamp(1, 500);
        let (tx, rx) = flume::bounded(1);
        let command = ReadCommand::Search { request, reply: tx };
        if let Err(error) = self.inner.read_tx.try_send(command) {
            match error {
                flume::TrySendError::Full(ReadCommand::Search { reply, .. }) => {
                    let _ = reply.send(Err(HistoryError::QueueFull));
                }
                flume::TrySendError::Disconnected(ReadCommand::Search { reply, .. }) => {
                    let _ = reply.send(Err(HistoryError::WorkerUnavailable));
                }
                _ => {}
            }
        }
        rx
    }

    #[must_use]
    pub fn contextual_transitions(
        &self,
        mut request: HistoryTransitionRequest,
    ) -> Receiver<Result<HistoryTransitionResult, HistoryError>> {
        request.max_examples = request.max_examples.clamp(1, DEFAULT_TRANSITION_LIMIT);
        let (tx, rx) = flume::bounded(1);
        let command = ReadCommand::Transitions { request, reply: tx };
        if let Err(error) = self.inner.read_tx.try_send(command) {
            match error {
                flume::TrySendError::Full(ReadCommand::Transitions { reply, .. }) => {
                    let _ = reply.send(Err(HistoryError::QueueFull));
                }
                flume::TrySendError::Disconnected(ReadCommand::Transitions { reply, .. }) => {
                    let _ = reply.send(Err(HistoryError::WorkerUnavailable));
                }
                _ => {}
            }
        }
        rx
    }

    pub fn delete(&self, id: HistoryEntryId) -> Result<(), HistoryError> {
        // Exact invocation records intentionally use ephemeral IDs, so a persistent-row
        // delete cannot be mapped back losslessly. Clearing the bounded transition cache is
        // conservative and prevents a user-deleted command from remaining eligible for a
        // contextual suggestion until the process restarts.
        self.inner.transition_cache.write().clear();
        self.inner
            .writer_tx
            .try_send(WriterCommand::Delete(id))
            .map_err(|error| map_try_send(&error))
    }

    pub fn clear_all(&self) -> Result<(), HistoryError> {
        self.clear_scope(HistoryClearScope::All)
    }

    pub fn clear_scope(&self, scope: HistoryClearScope) -> Result<(), HistoryError> {
        self.inner.transition_cache.write().clear_scope(&scope);
        self.inner
            .writer_tx
            .try_send(WriterCommand::ClearScope(scope))
            .map_err(|error| map_try_send(&error))
    }

    /// Analyze the complete Nexus history store and remove only high-confidence
    /// line-editor concatenation artifacts. The writer owns the mutation so `SQLite`,
    /// FTS, transition statistics and the hot cache stay coherent.
    #[must_use]
    pub fn repair_likely_concatenated(
        &self,
    ) -> Receiver<Result<HistoryRepairReport, HistoryError>> {
        let (reply, receiver) = flume::bounded(1);
        self.inner.transition_cache.write().clear();
        let command = WriterCommand::RepairLikelyConcatenated { reply };
        if let Err(error) = self.inner.writer_tx.try_send(command) {
            match error {
                flume::TrySendError::Full(WriterCommand::RepairLikelyConcatenated { reply }) => {
                    let _ = reply.send(Err(HistoryError::QueueFull));
                }
                flume::TrySendError::Disconnected(WriterCommand::RepairLikelyConcatenated {
                    reply,
                }) => {
                    let _ = reply.send(Err(HistoryError::WorkerUnavailable));
                }
                _ => {}
            }
        }
        receiver
    }

    #[must_use]
    pub fn hot_suggestion(
        &self,
        prefix: &str,
        session_id: Option<SessionId>,
        cwd: Option<&Path>,
        git_root: Option<&Path>,
    ) -> Option<HistoryEntry> {
        self.hot_suggestion_scoped(prefix, session_id, cwd, git_root, None)
    }

    #[must_use]
    pub fn hot_suggestion_scoped(
        &self,
        prefix: &str,
        session_id: Option<SessionId>,
        cwd: Option<&Path>,
        git_root: Option<&Path>,
        remote_context: Option<bool>,
    ) -> Option<HistoryEntry> {
        if prefix.is_empty() {
            return None;
        }
        self.inner
            .cache
            .read()
            .best_prefix(prefix, session_id, cwd, git_root, remote_context)
    }

    #[must_use]
    pub fn hot_candidates(&self, prefix: &str, limit: usize) -> Vec<HistoryEntry> {
        self.hot_candidates_scoped(prefix, limit, None)
    }

    #[must_use]
    pub fn hot_candidates_scoped(
        &self,
        prefix: &str,
        limit: usize,
        remote_context: Option<bool>,
    ) -> Vec<HistoryEntry> {
        self.inner
            .cache
            .read()
            .search_scoped(prefix, limit.min(500), remote_context)
    }

    /// Returns bounded in-memory candidates for one concrete session template.
    ///
    /// SSH panes use `ssh:<host-id>` as the template identity, so this lets an
    /// already-open pane observe commands recorded by another tab for the same
    /// host without widening Up/Down navigation to local or unrelated remote
    /// history. Persistent `SQLite` search remains the source used when a pane is
    /// opened or reopened.
    #[must_use]
    pub fn hot_candidates_for_session_template(
        &self,
        prefix: &str,
        limit: usize,
        session_template_id: &str,
        remote_context: Option<bool>,
    ) -> Vec<HistoryEntry> {
        self.inner
            .cache
            .read()
            .search_filtered(&HistorySearchRequest {
                request_generation: 0,
                query: prefix.to_owned(),
                cwd: None,
                git_root: None,
                project_workspace_id: None,
                session_template_id: Some(session_template_id.to_owned()),
                session_id: None,
                tab_lineage_id: None,
                pane_key: None,
                remote_context,
                failures_only: false,
                user_commands_only: true,
                limit: limit.min(500),
            })
    }

    /// Returns bounded in-memory candidates for one tab lineage.
    ///
    /// Every pane of a tab shares one `tab_lineage_id`, so Up/Down in a split pane can show
    /// commands entered in sibling panes immediately, without reading global shell history.
    #[must_use]
    pub fn hot_candidates_for_tab_lineage(
        &self,
        prefix: &str,
        limit: usize,
        tab_lineage_id: TabLineageId,
    ) -> Vec<HistoryEntry> {
        self.inner
            .cache
            .read()
            .search_filtered(&HistorySearchRequest {
                request_generation: 0,
                query: prefix.to_owned(),
                cwd: None,
                git_root: None,
                project_workspace_id: None,
                session_template_id: None,
                session_id: None,
                tab_lineage_id: Some(tab_lineage_id),
                pane_key: None,
                remote_context: None,
                failures_only: false,
                user_commands_only: true,
                limit: limit.min(500),
            })
    }

    /// Returns bounded in-memory candidates for one concrete pane of a tab.
    ///
    /// `tab_lineage_id` is shared by every split pane of a tab and therefore mixes histories
    /// between panes; `pane_key` is the stable per-pane identity and keeps Up/Down local.
    #[must_use]
    pub fn hot_candidates_for_pane(
        &self,
        prefix: &str,
        limit: usize,
        pane_key: &str,
    ) -> Vec<HistoryEntry> {
        self.inner
            .cache
            .read()
            .search_filtered(&HistorySearchRequest {
                request_generation: 0,
                query: prefix.to_owned(),
                cwd: None,
                git_root: None,
                project_workspace_id: None,
                session_template_id: None,
                session_id: None,
                tab_lineage_id: None,
                pane_key: Some(pane_key.to_owned()),
                remote_context: None,
                failures_only: false,
                user_commands_only: true,
                limit: limit.min(500),
            })
    }

    /// Returns bounded in-memory local user-typed candidates across all tabs and panes.
    ///
    /// Used as the lower-priority fallback layer after a pane's own Up/Down history, and for
    /// panes that have no history of their own yet. Legacy rows recorded before `pane_key` was
    /// introduced (`pane_key = NULL`) are included, and remote commands are excluded.
    #[must_use]
    pub fn hot_candidates_global_local(&self, prefix: &str, limit: usize) -> Vec<HistoryEntry> {
        self.inner
            .cache
            .read()
            .search_filtered(&global_local_history_request(prefix, limit))
    }

    #[must_use]
    pub fn command_is_safe_for_context(&self, command: &str) -> bool {
        !command.trim().is_empty()
            && !command.chars().any(|character| {
                character == '\0'
                    || (character.is_control() && character != '\n' && character != '\t')
            })
            && (!self.inner.config.redact_secrets || !self.inner.redactor.is_sensitive(command))
    }

    fn preflight(&self, draft: &HistoryRecordDraft) -> Result<(), HistorySkipReason> {
        if !self.inner.config.enabled || !self.inner.config.record {
            return Err(HistorySkipReason::Disabled);
        }
        if *self.inner.paused.read() {
            return Err(HistorySkipReason::Paused);
        }
        if draft.incognito {
            return Err(HistorySkipReason::Incognito);
        }
        if draft.command.trim().is_empty() {
            return Err(HistorySkipReason::Empty);
        }
        if self.inner.config.ignore_space
            && draft
                .command
                .chars()
                .next()
                .is_some_and(char::is_whitespace)
        {
            return Err(HistorySkipReason::LeadingSpace);
        }
        if draft.command.chars().any(|character| {
            character == '\0' || (character.is_control() && character != '\n' && character != '\t')
        }) {
            return Err(HistorySkipReason::ControlCharacter);
        }
        if self.inner.config.redact_secrets && self.inner.redactor.is_sensitive(&draft.command) {
            return Err(HistorySkipReason::Secret);
        }
        Ok(())
    }
}

fn map_try_send<T>(error: &flume::TrySendError<T>) -> HistoryError {
    match error {
        flume::TrySendError::Full(_) => HistoryError::QueueFull,
        flume::TrySendError::Disconnected(_) => HistoryError::WorkerUnavailable,
    }
}

enum WriterCommand {
    Record {
        draft: Box<HistoryRecordDraft>,
        reply: Sender<Result<HistoryRecordOutcome, HistoryError>>,
    },
    Complete {
        block_id: BlockId,
        completion: HistoryCompletion,
    },
    Delete(HistoryEntryId),
    ClearScope(HistoryClearScope),
    RepairLikelyConcatenated {
        reply: Sender<Result<HistoryRepairReport, HistoryError>>,
    },
    SetPaused(bool),
    Shutdown,
}

enum ReadCommand {
    Search {
        request: HistorySearchRequest,
        reply: Sender<Result<HistorySearchResult, HistoryError>>,
    },
    Transitions {
        request: HistoryTransitionRequest,
        reply: Sender<Result<HistoryTransitionResult, HistoryError>>,
    },
    Shutdown,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct TransitionLineageKey {
    session_id: SessionId,
    tab_lineage_id: TabLineageId,
    remote_context: bool,
}

#[derive(Debug, Default)]
struct PersistentTransitionWriter {
    last_by_lineage: HashMap<TransitionLineageKey, HistoryRecordDraft>,
}

impl PersistentTransitionWriter {
    fn observe(
        &mut self,
        connection: Option<&mut Connection>,
        draft: &HistoryRecordDraft,
    ) -> Result<(), HistoryError> {
        if !transition_source_is_user(draft.source) {
            return Ok(());
        }
        let key = TransitionLineageKey {
            session_id: draft.session_id,
            tab_lineage_id: draft.tab_lineage_id,
            remote_context: draft.remote_context,
        };
        if let Some(anchor) = self.last_by_lineage.get(&key)
            && let Some(connection) = connection
        {
            upsert_transition_stat(connection, anchor, draft)?;
        }
        self.last_by_lineage.insert(key, draft.clone());
        Ok(())
    }

    fn clear(&mut self) {
        self.last_by_lineage.clear();
    }

    fn clear_scope(&mut self, scope: &HistoryClearScope) {
        if matches!(scope, HistoryClearScope::All) {
            self.clear();
            return;
        }
        self.last_by_lineage.retain(|key, draft| match scope {
            HistoryClearScope::All => false,
            HistoryClearScope::CurrentDirectory(cwd) => draft.cwd.as_ref() != Some(cwd),
            HistoryClearScope::Repository(root) => draft.git_root.as_ref() != Some(root),
            HistoryClearScope::Session(session_id) => key.session_id != *session_id,
        });
    }
}

const fn transition_source_is_user(source: CommandSource) -> bool {
    matches!(
        source,
        CommandSource::Typed
            | CommandSource::History
            | CommandSource::Completion
            | CommandSource::FilePicker
            | CommandSource::Suggestion
            | CommandSource::Rerun
            | CommandSource::Paste
    )
}

fn optional_path_key(path: Option<&Path>) -> String {
    path.map_or_else(String::new, |value| value.to_string_lossy().into_owned())
}

fn upsert_transition_stat(
    connection: &Connection,
    anchor: &HistoryRecordDraft,
    next: &HistoryRecordDraft,
) -> Result<(), HistoryError> {
    let anchor_normalized = normalize_command(&anchor.command);
    let next_normalized = normalize_command(&next.command);
    if anchor_normalized.is_empty() || next_normalized.is_empty() {
        return Ok(());
    }
    connection.execute(
        "INSERT INTO history_transition_stat(
             anchor_normalized, anchor_command, next_normalized, next_command,
             shell_family, remote_context, cwd, git_root, project_workspace_id,
             session_template_id, session_id, tab_lineage_id, observation_count,
             last_seen_at_ms
         ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 1, ?13)
         ON CONFLICT(anchor_normalized, next_normalized, shell_family, remote_context, cwd, git_root, project_workspace_id, session_template_id, session_id, tab_lineage_id)
         DO UPDATE SET
             anchor_command=excluded.anchor_command,
             next_command=excluded.next_command,
             session_id=excluded.session_id,
             tab_lineage_id=excluded.tab_lineage_id,
             observation_count=history_transition_stat.observation_count + 1,
             last_seen_at_ms=excluded.last_seen_at_ms",
        params![
            anchor_normalized,
            anchor.command,
            next_normalized,
            next.command,
            anchor.shell_family,
            i64::from(anchor.remote_context),
            optional_path_key(anchor.cwd.as_deref()),
            optional_path_key(anchor.git_root.as_deref()),
            anchor.project_workspace_id.as_deref().unwrap_or_default(),
            anchor.session_template_id.as_deref().unwrap_or_default(),
            anchor.session_id.to_string(),
            anchor.tab_lineage_id.to_string(),
            to_millis(next.started_at),
        ],
    )?;
    Ok(())
}

fn spawn_writer(
    path: Option<PathBuf>,
    config: HistoryConfig,
    rx: Receiver<WriterCommand>,
    cache: Arc<RwLock<HotCache>>,
    status: Arc<RwLock<HistoryStatus>>,
    paused: Arc<RwLock<bool>>,
) {
    thread::Builder::new()
        .name("nexus-history-writer".to_owned())
        .spawn(move || {
            let mut connection = path.as_deref().and_then(|path| open_writer(path).ok());
            let mut transition_writer = PersistentTransitionWriter::default();
            while let Ok(command) = rx.recv() {
                match command {
                    WriterCommand::Record { draft, reply } => {
                        let outcome = record_entry(
                            connection.as_mut(),
                            &config,
                            &draft,
                            &cache,
                        );
                        if matches!(
                            &outcome,
                            Ok(HistoryRecordOutcome::Stored(_) | HistoryRecordOutcome::Deduplicated(_))
                        ) && let Err(error) = transition_writer.observe(connection.as_mut(), &draft) {
                            tracing::warn!(%error, "persistent next-command transition update failed");
                        }
                        if let Err(error) = &outcome {
                            tracing::warn!(%error, "history write failed; retaining hot-cache copy");
                            status.write().notice = Some(format!(
                                "History database write failed; current session remains in memory: {error}"
                            ));
                        }
                        let _ = reply.send(outcome);
                    }
                    WriterCommand::Complete {
                        block_id,
                        completion,
                    } => {
                        cache.write().complete(block_id, &completion);
                        if let Some(connection) = connection.as_mut()
                            && let Err(error) = complete_entry(connection, block_id, &completion)
                        {
                            tracing::warn!(%error, "history completion update failed");
                        }
                    }
                    WriterCommand::Delete(id) => {
                        transition_writer.clear();
                        cache.write().delete(id);
                        if let Some(connection) = connection.as_mut()
                            && let Err(error) = delete_entry_sqlite(connection, id)
                        {
                            tracing::warn!(%error, "history delete failed");
                        }
                    }
                    WriterCommand::ClearScope(scope) => {
                        transition_writer.clear_scope(&scope);
                        cache.write().clear_scope(&scope);
                        if let Some(connection) = connection.as_mut()
                            && let Err(error) = clear_scope_sqlite(connection, &scope)
                        {
                            tracing::warn!(%error, "history scoped clear failed");
                        }
                    }
                    WriterCommand::RepairLikelyConcatenated { reply } => {
                        transition_writer.clear();
                        let result = repair_likely_concatenated_history(
                            connection.as_mut(),
                            &cache,
                        );
                        if let Err(error) = &result {
                            tracing::warn!(%error, "history concatenation repair failed");
                        }
                        let _ = reply.send(result);
                    }
                    WriterCommand::SetPaused(value) => {
                        *paused.write() = value;
                    }
                    WriterCommand::Shutdown => {
                        if let Some(connection) = connection.as_mut() {
                            let _ = connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
                        }
                        break;
                    }
                }
            }
        })
        .expect("spawn history writer");
}

fn spawn_reader(
    index: usize,
    path: Option<PathBuf>,
    rx: Receiver<ReadCommand>,
    cache: Arc<RwLock<HotCache>>,
    transition_cache: Arc<RwLock<TransitionCache>>,
) {
    thread::Builder::new()
        .name(format!("nexus-history-reader-{index}"))
        .spawn(move || {
            let connection = path.as_deref().and_then(|path| open_reader(path).ok());
            while let Ok(command) = rx.recv() {
                match command {
                    ReadCommand::Search { request, reply } => {
                        let result = connection
                            .as_ref()
                            .and_then(|connection| search_sqlite(connection, &request).ok())
                            .map_or_else(
                                || HistorySearchResult {
                                    request_generation: request.request_generation,
                                    entries: cache.read().search_filtered(&request),
                                    degraded: true,
                                },
                                |entries| HistorySearchResult {
                                    request_generation: request.request_generation,
                                    entries,
                                    degraded: false,
                                },
                            );
                        let _ = reply.send(Ok(result));
                    }
                    ReadCommand::Transitions { request, reply } => {
                        let exact = transition_cache
                            .read()
                            .contextual_transitions(&request, request.max_examples);
                        let exact_count = exact.len();
                        let mut transitions = exact;
                        let mut persistent_count = 0usize;
                        if transitions.len() < request.max_examples
                            && let Some(connection) = connection.as_ref()
                        {
                            let remaining = request.max_examples.saturating_sub(transitions.len());
                            if let Ok(stats) =
                                query_transition_stats(connection, &request, remaining)
                            {
                                for transition in stats {
                                    let duplicate = transitions.iter().any(|existing| {
                                        existing.anchor.normalized_command
                                            == transition.anchor.normalized_command
                                            && existing.next.normalized_command
                                                == transition.next.normalized_command
                                    });
                                    if !duplicate {
                                        transitions.push(transition);
                                        persistent_count = persistent_count.saturating_add(1);
                                    }
                                }
                            }
                        }
                        if transitions.len() < request.max_examples {
                            let remaining = request.max_examples.saturating_sub(transitions.len());
                            let fallback = cache
                                .read()
                                .contextual_transitions(&request, request.max_examples);
                            let mut seen_blocks = transitions
                                .iter()
                                .filter_map(|transition| transition.anchor.block_id)
                                .collect::<HashSet<_>>();
                            for transition in fallback {
                                if transition
                                    .anchor
                                    .block_id
                                    .is_some_and(|block_id| !seen_blocks.insert(block_id))
                                {
                                    continue;
                                }
                                transitions.push(transition);
                                persistent_count = persistent_count.saturating_add(1);
                                if persistent_count >= remaining {
                                    break;
                                }
                            }
                        }
                        let _ = reply.send(Ok(HistoryTransitionResult {
                            request_generation: request.request_generation,
                            transitions,
                            exact_invocation_examples: exact_count,
                            persistent_cache_examples: persistent_count,
                        }));
                    }
                    ReadCommand::Shutdown => break,
                }
            }
        })
        .expect("spawn history reader");
}

fn query_transition_stats(
    connection: &Connection,
    request: &HistoryTransitionRequest,
    limit: usize,
) -> Result<Vec<HistoryTransition>, HistoryError> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let normalized = normalize_command(&request.completed_command);
    if normalized.is_empty() {
        return Ok(Vec::new());
    }
    let cwd = optional_path_key(request.cwd.as_deref());
    let git_root = optional_path_key(request.git_root.as_deref());
    let workspace = request.project_workspace_id.as_deref().unwrap_or_default();
    let template = request.session_template_id.as_deref().unwrap_or_default();
    let mut statement = connection.prepare(
        "SELECT anchor_command, anchor_normalized, next_command, next_normalized,
                cwd, git_root, project_workspace_id, session_template_id,
                observation_count, last_seen_at_ms
         FROM history_transition_stat
         WHERE anchor_normalized = ?1 AND shell_family = ?2 AND remote_context = ?3
           AND (?3 = 0 OR ?7 = '' OR session_template_id = ?7)
         ORDER BY
           (cwd = ?4) DESC,
           (git_root = ?5) DESC,
           (project_workspace_id = ?6) DESC,
           (session_template_id = ?7) DESC,
           observation_count DESC,
           last_seen_at_ms DESC
         LIMIT ?8",
    )?;
    let rows = statement.query_map(
        params![
            normalized,
            request.shell_family,
            i64::from(request.remote_context),
            cwd,
            git_root,
            workspace,
            template,
            i64::try_from(limit).unwrap_or(i64::MAX),
        ],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, u32>(8)?,
                row.get::<_, i64>(9)?,
            ))
        },
    )?;
    let mut transitions = Vec::new();
    for row in rows {
        let (
            anchor_command,
            anchor_normalized,
            next_command,
            next_normalized,
            row_cwd,
            row_git,
            row_workspace,
            row_template,
            observation_count,
            last_seen_ms,
        ) = row?;
        let started_at = from_millis(last_seen_ms);
        let entry = |command: String, normalized_command: String| HistoryTransitionEntry {
            command,
            normalized_command,
            shell_family: request.shell_family.clone(),
            session_id: None,
            tab_lineage_id: None,
            block_id: None,
            source: CommandSource::History,
            cwd: (!row_cwd.is_empty()).then(|| PathBuf::from(&row_cwd)),
            git_root: (!row_git.is_empty()).then(|| PathBuf::from(&row_git)),
            git_branch: None,
            project_workspace_id: (!row_workspace.is_empty()).then_some(row_workspace.clone()),
            session_template_id: (!row_template.is_empty()).then_some(row_template.clone()),
            remote_context: request.remote_context,
            started_at,
            exit_code: request.exit_code,
            repeated_count: observation_count,
        };
        let anchor = entry(anchor_command, anchor_normalized);
        let next = entry(next_command, next_normalized);
        transitions.push(HistoryTransition {
            previous: Vec::new(),
            anchor,
            next,
            context_score: 0,
            observation_weight: observation_count.max(1),
        });
    }
    Ok(transitions)
}

fn history_database_path() -> Option<PathBuf> {
    nexus_domain::paths::data_dir().map(|directory| directory.join("history.sqlite3"))
}

fn prepare_database(path: &Path) -> Result<(), HistoryError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    match prepare_database_inner(path) {
        Ok(()) => Ok(()),
        Err(error) => {
            quarantine_database(path)?;
            tracing::warn!(%error, "history database quarantined");
            prepare_database_inner(path)
        }
    }
}

fn prepare_database_inner(path: &Path) -> Result<(), HistoryError> {
    let connection = open_writer(path)?;
    migrate(&connection)?;
    let integrity =
        connection.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))?;
    if integrity != "ok" {
        return Err(HistoryError::Sqlite(rusqlite::Error::InvalidQuery));
    }
    set_user_only_permissions(path)?;
    Ok(())
}

fn quarantine_database(path: &Path) -> Result<(), HistoryError> {
    if !path.exists() {
        return Ok(());
    }
    let suffix = OffsetDateTime::now_utc().unix_timestamp();
    for candidate in [
        path.to_path_buf(),
        PathBuf::from(format!("{}-wal", path.display())),
        PathBuf::from(format!("{}-shm", path.display())),
    ] {
        if candidate.exists() {
            let file_name = candidate
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("history.sqlite3");
            let target = candidate.with_file_name(format!("{file_name}.corrupt-{suffix}"));
            fs::rename(&candidate, target)?;
        }
    }
    Ok(())
}

fn open_writer(path: &Path) -> Result<Connection, HistoryError> {
    let connection = Connection::open(path)?;
    connection.busy_timeout(Duration::from_millis(500))?;
    connection.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=NORMAL;
         PRAGMA foreign_keys=ON;
         PRAGMA temp_store=MEMORY;
         PRAGMA secure_delete=FAST;",
    )?;
    migrate(&connection)?;
    Ok(connection)
}

fn open_reader(path: &Path) -> Result<Connection, HistoryError> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(path, flags)?;
    connection.busy_timeout(Duration::from_millis(250))?;
    Ok(connection)
}

fn migrate(connection: &Connection) -> Result<(), HistoryError> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_meta (
             key TEXT PRIMARY KEY,
             value TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS history_entry (
             id INTEGER PRIMARY KEY,
             entry_uuid TEXT NOT NULL UNIQUE,
             command TEXT NOT NULL,
             normalized TEXT NOT NULL,
             shell_family TEXT NOT NULL,
             profile_id TEXT,
             session_id TEXT,
             tab_lineage_id TEXT,
             pane_key TEXT,
             block_id TEXT,
             source TEXT NOT NULL,
             cwd TEXT,
             git_root TEXT,
             git_branch TEXT,
             project_workspace_id TEXT,
             session_template_id TEXT,
             workspace_generation INTEGER,
             started_at_ms INTEGER NOT NULL,
             duration_ms INTEGER,
             exit_code INTEGER,
             signal INTEGER,
             repeated_count INTEGER NOT NULL DEFAULT 1,
             first_seen_at_ms INTEGER NOT NULL,
             last_seen_at_ms INTEGER NOT NULL,
             privacy_class INTEGER NOT NULL DEFAULT 0,
             remote_context INTEGER NOT NULL DEFAULT 0
         );
         CREATE TABLE IF NOT EXISTS history_transition_stat (
             id INTEGER PRIMARY KEY,
             anchor_normalized TEXT NOT NULL,
             anchor_command TEXT NOT NULL,
             next_normalized TEXT NOT NULL,
             next_command TEXT NOT NULL,
             shell_family TEXT NOT NULL,
             remote_context INTEGER NOT NULL,
             cwd TEXT NOT NULL DEFAULT '',
             git_root TEXT NOT NULL DEFAULT '',
             project_workspace_id TEXT NOT NULL DEFAULT '',
             session_template_id TEXT NOT NULL DEFAULT '',
             session_id TEXT NOT NULL DEFAULT '',
             tab_lineage_id TEXT NOT NULL DEFAULT '',
             observation_count INTEGER NOT NULL DEFAULT 1,
             last_seen_at_ms INTEGER NOT NULL,
             UNIQUE(anchor_normalized, next_normalized, shell_family, remote_context, cwd, git_root, project_workspace_id, session_template_id, session_id, tab_lineage_id)
         );
         CREATE INDEX IF NOT EXISTS idx_transition_anchor
             ON history_transition_stat(anchor_normalized, shell_family, remote_context, observation_count DESC, last_seen_at_ms DESC);
         CREATE INDEX IF NOT EXISTS idx_transition_cwd ON history_transition_stat(cwd);
         CREATE INDEX IF NOT EXISTS idx_transition_git ON history_transition_stat(git_root);
         CREATE INDEX IF NOT EXISTS idx_transition_session ON history_transition_stat(session_id);
         CREATE INDEX IF NOT EXISTS idx_history_last_seen ON history_entry(last_seen_at_ms DESC);
         CREATE INDEX IF NOT EXISTS idx_history_cwd ON history_entry(cwd, last_seen_at_ms DESC);
         CREATE INDEX IF NOT EXISTS idx_history_git ON history_entry(git_root, last_seen_at_ms DESC);
         CREATE INDEX IF NOT EXISTS idx_history_block ON history_entry(block_id);
         CREATE VIRTUAL TABLE IF NOT EXISTS history_fts USING fts5(
             command,
             normalized,
             content='history_entry',
             content_rowid='id',
             tokenize='unicode61'
         );
         CREATE TRIGGER IF NOT EXISTS history_ai AFTER INSERT ON history_entry BEGIN
             INSERT INTO history_fts(rowid, command, normalized)
             VALUES (new.id, new.command, new.normalized);
         END;
         CREATE TRIGGER IF NOT EXISTS history_ad AFTER DELETE ON history_entry BEGIN
             INSERT INTO history_fts(history_fts, rowid, command, normalized)
             VALUES ('delete', old.id, old.command, old.normalized);
         END;
         CREATE TRIGGER IF NOT EXISTS history_au AFTER UPDATE OF command, normalized ON history_entry BEGIN
             INSERT INTO history_fts(history_fts, rowid, command, normalized)
             VALUES ('delete', old.id, old.command, old.normalized);
             INSERT INTO history_fts(rowid, command, normalized)
             VALUES (new.id, new.command, new.normalized);
         END;",
    )?;
    ensure_column(connection, "history_entry", "tab_lineage_id", "TEXT")?;
    ensure_column(connection, "history_entry", "pane_key", "TEXT")?;
    ensure_column(connection, "history_entry", "project_workspace_id", "TEXT")?;
    ensure_column(connection, "history_entry", "session_template_id", "TEXT")?;
    ensure_column(
        connection,
        "history_entry",
        "workspace_generation",
        "INTEGER",
    )?;
    ensure_column(
        connection,
        "history_entry",
        "remote_context",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    // `remote_context` did not exist before schema v4. Nexus has historically namespaced SSH
    // session templates as `ssh:<host-id>`, so backfill those rows before scoped history/Next
    // Command queries start treating the default `0` as an authoritative local classification.
    connection.execute(
        "UPDATE history_entry
         SET remote_context = 1
         WHERE remote_context = 0 AND session_template_id LIKE 'ssh:%'",
        [],
    )?;
    connection.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_history_workspace_time
             ON history_entry(project_workspace_id, last_seen_at_ms DESC);
         CREATE INDEX IF NOT EXISTS idx_history_workspace_session
             ON history_entry(project_workspace_id, session_template_id, last_seen_at_ms DESC);
         CREATE INDEX IF NOT EXISTS idx_history_session_time
             ON history_entry(session_id, last_seen_at_ms DESC);
         CREATE INDEX IF NOT EXISTS idx_history_tab_lineage_time
             ON history_entry(tab_lineage_id, last_seen_at_ms DESC);
         CREATE INDEX IF NOT EXISTS idx_history_pane_time
             ON history_entry(pane_key, last_seen_at_ms DESC);
         CREATE INDEX IF NOT EXISTS idx_history_remote_time
             ON history_entry(remote_context, last_seen_at_ms DESC);",
    )?;
    connection.execute(
        "INSERT INTO schema_meta(key, value) VALUES('schema_version', ?1)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        [SCHEMA_VERSION.to_string()],
    )?;
    Ok(())
}

fn ensure_column(
    connection: &Connection,
    table: &str,
    column: &str,
    declaration: &str,
) -> Result<(), HistoryError> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info({table})"))?;
    let columns = statement.query_map([], |row| row.get::<_, String>(1))?;
    for existing in columns {
        if existing? == column {
            return Ok(());
        }
    }
    connection.execute(
        &format!("ALTER TABLE {table} ADD COLUMN {column} {declaration}"),
        [],
    )?;
    Ok(())
}

fn record_entry(
    connection: Option<&mut Connection>,
    config: &HistoryConfig,
    draft: &HistoryRecordDraft,
    cache: &Arc<RwLock<HotCache>>,
) -> Result<HistoryRecordOutcome, HistoryError> {
    let now = OffsetDateTime::now_utc();
    let mut draft = draft.clone();
    if let Some(collapsed) = nexus_domain::collapsed_repeated_command(&draft.command) {
        draft.command = collapsed;
    }
    let draft = &draft;
    let normalized = normalize_command(&draft.command);
    if config.deduplicate
        && let Some(existing) = cache.write().deduplicate(&normalized, draft, now)
    {
        if let Some(connection) = connection {
            let transaction = connection.transaction()?;
            transaction.execute(
                "UPDATE history_entry
                 SET repeated_count = repeated_count + 1, last_seen_at_ms = ?1,
                     session_id = ?2, tab_lineage_id = ?3, pane_key = ?4, block_id = ?5,
                     started_at_ms = ?6, source = ?7, git_root = ?8, git_branch = ?9,
                     project_workspace_id = ?10, session_template_id = ?11,
                     workspace_generation = ?12, remote_context = ?13,
                     duration_ms = NULL, exit_code = NULL, signal = NULL
                 WHERE entry_uuid = ?14",
                params![
                    to_millis(now),
                    draft.session_id.to_string(),
                    draft.tab_lineage_id.to_string(),
                    draft.pane_key,
                    draft.block_id.to_string(),
                    to_millis(draft.started_at),
                    source_name(draft.source),
                    draft
                        .git_root
                        .as_ref()
                        .map(|value| value.to_string_lossy().into_owned()),
                    draft.git_branch,
                    draft.project_workspace_id,
                    draft.session_template_id,
                    draft
                        .workspace_generation
                        .and_then(|value| i64::try_from(value).ok()),
                    i64::from(draft.remote_context),
                    existing.to_string(),
                ],
            )?;
            transaction.commit()?;
        }
        return Ok(HistoryRecordOutcome::Deduplicated(existing));
    }

    let entry = history_entry_from_draft_with_normalized(draft, now, normalized);
    cache.write().push(entry.clone());
    if let Some(connection) = connection {
        let transaction = connection.transaction()?;
        insert_sqlite(&transaction, &entry)?;
        enforce_limits(&transaction, config)?;
        transaction.commit()?;
    }
    Ok(HistoryRecordOutcome::Stored(entry.id))
}

fn history_entry_from_draft(draft: &HistoryRecordDraft, now: OffsetDateTime) -> HistoryEntry {
    history_entry_from_draft_with_normalized(draft, now, normalize_command(&draft.command))
}

fn history_entry_from_draft_with_normalized(
    draft: &HistoryRecordDraft,
    now: OffsetDateTime,
    normalized_command: String,
) -> HistoryEntry {
    HistoryEntry {
        id: HistoryEntryId(Uuid::new_v4()),
        command: draft.command.clone(),
        normalized_command,
        shell_family: draft.shell_family.clone(),
        profile_id: draft.profile_id,
        session_id: Some(draft.session_id),
        tab_lineage_id: Some(draft.tab_lineage_id),
        pane_key: draft.pane_key.clone(),
        block_id: Some(draft.block_id),
        source: draft.source,
        cwd: draft.cwd.clone(),
        git_root: draft.git_root.clone(),
        git_branch: draft.git_branch.clone(),
        project_workspace_id: draft.project_workspace_id.clone(),
        session_template_id: draft.session_template_id.clone(),
        workspace_generation: draft.workspace_generation,
        remote_context: draft.remote_context,
        started_at: draft.started_at,
        duration_ms: None,
        exit_code: None,
        signal: None,
        repeated_count: 1,
        first_seen_at: now,
        last_seen_at: now,
        privacy_class: HistoryPrivacyClass::Normal,
    }
}

fn insert_sqlite(connection: &Connection, entry: &HistoryEntry) -> Result<(), HistoryError> {
    connection.execute(
        "INSERT INTO history_entry(
             entry_uuid, command, normalized, shell_family, profile_id, session_id, tab_lineage_id, block_id,
             source, cwd, git_root, git_branch, project_workspace_id, session_template_id,
             workspace_generation, started_at_ms, duration_ms, exit_code, signal,
             repeated_count, first_seen_at_ms, last_seen_at_ms, privacy_class, remote_context, pane_key
         ) VALUES(
             ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25
         )",
        params![
            entry.id.to_string(),
            entry.command,
            entry.normalized_command,
            entry.shell_family,
            entry.profile_id.map(|value| value.to_string()),
            entry.session_id.map(|value| value.to_string()),
            entry.tab_lineage_id.map(|value| value.to_string()),
            entry.block_id.map(|value| value.to_string()),
            source_name(entry.source),
            entry
                .cwd
                .as_ref()
                .map(|value| value.to_string_lossy().into_owned()),
            entry
                .git_root
                .as_ref()
                .map(|value| value.to_string_lossy().into_owned()),
            entry.git_branch,
            entry.project_workspace_id,
            entry.session_template_id,
            entry.workspace_generation.and_then(|value| i64::try_from(value).ok()),
            to_millis(entry.started_at),
            entry
                .duration_ms
                .and_then(|value| i64::try_from(value).ok()),
            entry.exit_code,
            entry.signal,
            i64::from(entry.repeated_count),
            to_millis(entry.first_seen_at),
            to_millis(entry.last_seen_at),
            privacy_value(entry.privacy_class),
            i64::from(entry.remote_context),
            entry.pane_key,
        ],
    )?;
    Ok(())
}

fn delete_entry_sqlite(
    connection: &mut Connection,
    id: HistoryEntryId,
) -> Result<(), HistoryError> {
    let transaction = connection.transaction()?;
    let entry_uuid = id.to_string();
    let normalized = transaction
        .query_row(
            "SELECT normalized FROM history_entry WHERE entry_uuid = ?1",
            [&entry_uuid],
            |row| row.get::<_, String>(0),
        )
        .ok();
    transaction.execute(
        "DELETE FROM history_entry WHERE entry_uuid = ?1",
        [&entry_uuid],
    )?;
    if let Some(normalized) = normalized {
        // The transition table is derived history data. Deleting the source command must not
        // leave its text/fingerprint behind in a prediction index even if that conservatively
        // removes transitions from another context with the same normalized command.
        transaction.execute(
            "DELETE FROM history_transition_stat WHERE anchor_normalized = ?1 OR next_normalized = ?1",
            [&normalized],
        )?;
    }
    transaction.commit()?;
    Ok(())
}

fn repair_likely_concatenated_history(
    connection: Option<&mut Connection>,
    cache: &Arc<RwLock<HotCache>>,
) -> Result<HistoryRepairReport, HistoryError> {
    let Some(connection) = connection else {
        let commands = cache
            .read()
            .entries
            .iter()
            .map(|entry| entry.command.clone())
            .collect::<Vec<_>>();
        let suspicious = likely_concatenated_history_commands(&commands);
        let removed_entries = cache.write().remove_commands(&suspicious);
        return Ok(HistoryRepairReport {
            scanned_entries: commands.len(),
            removed_entries,
            suspicious_commands: suspicious.len(),
        });
    };

    let rows = {
        let mut statement = connection
            .prepare("SELECT entry_uuid, command, normalized FROM history_entry ORDER BY id ASC")?;
        statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
    };
    let suspicious =
        likely_concatenated_history_commands(rows.iter().map(|(_, command, _)| command.as_str()));
    if suspicious.is_empty() {
        return Ok(HistoryRepairReport {
            scanned_entries: rows.len(),
            ..HistoryRepairReport::default()
        });
    }

    let transaction = connection.transaction()?;
    let mut removed_entries = 0usize;
    let mut removed_normalized = HashSet::new();
    for (entry_uuid, command, normalized) in &rows {
        if !suspicious.contains(command.trim()) {
            continue;
        }
        removed_entries = removed_entries.saturating_add(transaction.execute(
            "DELETE FROM history_entry WHERE entry_uuid = ?1",
            [entry_uuid],
        )?);
        removed_normalized.insert(normalized.clone());
    }
    for normalized in removed_normalized {
        transaction.execute(
            "DELETE FROM history_transition_stat WHERE anchor_normalized = ?1 OR next_normalized = ?1",
            [&normalized],
        )?;
    }
    transaction.commit()?;
    cache.write().remove_commands(&suspicious);

    Ok(HistoryRepairReport {
        scanned_entries: rows.len(),
        removed_entries,
        suspicious_commands: suspicious.len(),
    })
}

fn clear_scope_sqlite(
    connection: &mut Connection,
    scope: &HistoryClearScope,
) -> Result<(), HistoryError> {
    let transaction = connection.transaction()?;
    match scope {
        HistoryClearScope::All => {
            transaction.execute("DELETE FROM history_entry", [])?;
            transaction.execute("DELETE FROM history_transition_stat", [])?;
        }
        HistoryClearScope::CurrentDirectory(cwd) => {
            let cwd = cwd.to_string_lossy().into_owned();
            transaction.execute("DELETE FROM history_entry WHERE cwd = ?1", [&cwd])?;
            transaction.execute("DELETE FROM history_transition_stat WHERE cwd = ?1", [&cwd])?;
        }
        HistoryClearScope::Repository(root) => {
            let root = root.to_string_lossy().into_owned();
            transaction.execute("DELETE FROM history_entry WHERE git_root = ?1", [&root])?;
            transaction.execute(
                "DELETE FROM history_transition_stat WHERE git_root = ?1",
                [&root],
            )?;
        }
        HistoryClearScope::Session(session_id) => {
            let session_id = session_id.to_string();
            transaction.execute(
                "DELETE FROM history_entry WHERE session_id = ?1",
                [&session_id],
            )?;
            transaction.execute(
                "DELETE FROM history_transition_stat WHERE session_id = ?1",
                [&session_id],
            )?;
        }
    }
    transaction.commit()?;
    Ok(())
}

fn complete_entry(
    connection: &Connection,
    block_id: BlockId,
    completion: &HistoryCompletion,
) -> Result<(), HistoryError> {
    connection.execute(
        "UPDATE history_entry SET duration_ms=?1, exit_code=?2, signal=?3,
             cwd=COALESCE(?4, cwd), last_seen_at_ms=?5
         WHERE block_id=?6",
        params![
            completion
                .duration_ms
                .and_then(|value| i64::try_from(value).ok()),
            completion.exit_code,
            completion.signal,
            completion
                .cwd_after
                .as_ref()
                .map(|value| value.to_string_lossy().into_owned()),
            to_millis(OffsetDateTime::now_utc()),
            block_id.to_string(),
        ],
    )?;
    Ok(())
}

fn enforce_limits(connection: &Connection, config: &HistoryConfig) -> Result<(), HistoryError> {
    let count: i64 =
        connection.query_row("SELECT count(*) FROM history_entry", [], |row| row.get(0))?;
    let max_entries = i64::try_from(config.max_entries).unwrap_or(i64::MAX);
    if count > max_entries {
        let excess = count - max_entries;
        connection.execute(
            "DELETE FROM history_entry WHERE id IN (
                SELECT id FROM history_entry ORDER BY last_seen_at_ms ASC LIMIT ?1
             )",
            [excess],
        )?;
    }
    let page_count: i64 = connection.query_row("PRAGMA page_count", [], |row| row.get(0))?;
    let page_size: i64 = connection.query_row("PRAGMA page_size", [], |row| row.get(0))?;
    let max_bytes = i64::try_from(config.max_database_mib)
        .unwrap_or(i64::MAX)
        .saturating_mul(1024 * 1024);
    if page_count.saturating_mul(page_size) > max_bytes {
        connection.execute(
            "DELETE FROM history_entry WHERE id IN (
                SELECT id FROM history_entry ORDER BY last_seen_at_ms ASC LIMIT 1000
             )",
            [],
        )?;
        connection.execute_batch("PRAGMA wal_checkpoint(PASSIVE);")?;
    }
    Ok(())
}

fn search_sqlite(
    connection: &Connection,
    request: &HistorySearchRequest,
) -> Result<Vec<HistoryEntry>, HistoryError> {
    let query = request.query.trim();
    let cwd = request
        .cwd
        .as_ref()
        .map(|value| value.to_string_lossy().into_owned());
    let git_root = request
        .git_root
        .as_ref()
        .map(|value| value.to_string_lossy().into_owned());
    let project_workspace_id = request.project_workspace_id.clone();
    let session_template_id = request.session_template_id.clone();
    let session_id = request.session_id.map(|value| value.to_string());
    let tab_lineage_id = request.tab_lineage_id.map(|value| value.to_string());
    let pane_key = request.pane_key.clone();
    let remote_context = request.remote_context.map(i64::from);
    let failures_only = i64::from(request.failures_only);
    let user_commands_only = i64::from(request.user_commands_only);
    let limit = i64::try_from(request.limit).unwrap_or(500);
    let mut entries = Vec::new();
    if query.is_empty() {
        let mut statement = connection.prepare(
            "SELECT entry_uuid, command, normalized, shell_family, profile_id, session_id,
                    tab_lineage_id, block_id, source, cwd, git_root, git_branch, project_workspace_id,
                    session_template_id, workspace_generation, started_at_ms, duration_ms,
                    exit_code, signal, repeated_count, first_seen_at_ms, last_seen_at_ms,
                    privacy_class, remote_context, pane_key
             FROM history_entry
             WHERE (?1 IS NULL OR cwd = ?1)
               AND (?2 IS NULL OR git_root = ?2)
               AND (?3 IS NULL OR project_workspace_id = ?3)
               AND (?4 IS NULL OR session_template_id = ?4)
               AND (?5 IS NULL OR session_id = ?5)
               AND (?6 IS NULL OR tab_lineage_id = ?6)
               AND (?7 IS NULL OR pane_key = ?7)
               AND (?8 IS NULL OR remote_context = ?8)
               AND (?9 = 0 OR (exit_code IS NOT NULL AND exit_code != 0))
               AND (?10 = 0 OR source = 'typed')
             ORDER BY last_seen_at_ms DESC LIMIT ?11",
        )?;
        let rows = statement.query_map(
            params![
                cwd,
                git_root,
                project_workspace_id,
                session_template_id,
                session_id,
                tab_lineage_id,
                pane_key,
                remote_context,
                failures_only,
                user_commands_only,
                limit
            ],
            row_to_entry,
        )?;
        for row in rows {
            entries.push(row?);
        }
    } else {
        let fts_query = build_fts_query(query);
        let mut statement = connection.prepare(
            "SELECT h.entry_uuid, h.command, h.normalized, h.shell_family, h.profile_id,
                    h.session_id, h.tab_lineage_id, h.block_id, h.source, h.cwd, h.git_root, h.git_branch,
                    h.project_workspace_id, h.session_template_id, h.workspace_generation,
                    h.started_at_ms, h.duration_ms, h.exit_code, h.signal, h.repeated_count,
                    h.first_seen_at_ms, h.last_seen_at_ms, h.privacy_class, h.remote_context,
                    h.pane_key
             FROM history_fts f JOIN history_entry h ON h.id = f.rowid
             WHERE history_fts MATCH ?1
               AND (?2 IS NULL OR h.cwd = ?2)
               AND (?3 IS NULL OR h.git_root = ?3)
               AND (?4 IS NULL OR h.project_workspace_id = ?4)
               AND (?5 IS NULL OR h.session_template_id = ?5)
               AND (?6 IS NULL OR h.session_id = ?6)
               AND (?7 IS NULL OR h.tab_lineage_id = ?7)
               AND (?8 IS NULL OR h.pane_key = ?8)
               AND (?9 IS NULL OR h.remote_context = ?9)
               AND (?10 = 0 OR (h.exit_code IS NOT NULL AND h.exit_code != 0))
               AND (?11 = 0 OR h.source = 'typed')
             ORDER BY bm25(history_fts), h.last_seen_at_ms DESC LIMIT ?12",
        )?;
        let rows = statement.query_map(
            params![
                fts_query,
                cwd,
                git_root,
                project_workspace_id,
                session_template_id,
                session_id,
                tab_lineage_id,
                pane_key,
                remote_context,
                failures_only,
                user_commands_only,
                limit
            ],
            row_to_entry,
        )?;
        for row in rows {
            entries.push(row?);
        }
    }
    Ok(entries)
}

fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryEntry> {
    let id: String = row.get(0)?;
    let profile_id: Option<String> = row.get(4)?;
    let session_id: Option<String> = row.get(5)?;
    let tab_lineage_id: Option<String> = row.get(6)?;
    let block_id: Option<String> = row.get(7)?;
    Ok(HistoryEntry {
        id: HistoryEntryId(Uuid::parse_str(&id).unwrap_or_else(|_| Uuid::new_v4())),
        command: row.get(1)?,
        normalized_command: row.get(2)?,
        shell_family: row.get(3)?,
        profile_id: profile_id
            .and_then(|value| Uuid::parse_str(&value).ok())
            .map(ProfileId),
        session_id: session_id
            .and_then(|value| Uuid::parse_str(&value).ok())
            .map(SessionId),
        tab_lineage_id: tab_lineage_id
            .and_then(|value| Uuid::parse_str(&value).ok())
            .map(TabLineageId),
        block_id: block_id
            .and_then(|value| Uuid::parse_str(&value).ok())
            .map(BlockId),
        source: parse_source(&row.get::<_, String>(8)?),
        cwd: row.get::<_, Option<String>>(9)?.map(PathBuf::from),
        git_root: row.get::<_, Option<String>>(10)?.map(PathBuf::from),
        git_branch: row.get(11)?,
        project_workspace_id: row.get(12)?,
        session_template_id: row.get(13)?,
        workspace_generation: row
            .get::<_, Option<i64>>(14)?
            .and_then(|value| u64::try_from(value).ok()),
        remote_context: row.get::<_, i64>(23)? != 0,
        pane_key: row.get(24)?,
        started_at: from_millis(row.get(15)?),
        duration_ms: row
            .get::<_, Option<i64>>(16)?
            .and_then(|value| u64::try_from(value).ok()),
        exit_code: row.get(17)?,
        signal: row.get(18)?,
        repeated_count: row.get::<_, i64>(19)?.try_into().unwrap_or(u32::MAX),
        first_seen_at: from_millis(row.get(20)?),
        last_seen_at: from_millis(row.get(21)?),
        privacy_class: parse_privacy(row.get(22)?),
    })
}

fn build_fts_query(query: &str) -> String {
    query
        .split_whitespace()
        .filter(|token| !token.is_empty())
        .map(|token| format!("\"{}\"*", token.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" AND ")
}

fn warm_cache(path: &Path, cache: Arc<RwLock<HotCache>>) {
    let path = path.to_path_buf();
    thread::Builder::new()
        .name("nexus-history-warm-cache".to_owned())
        .spawn(move || {
            let Ok(connection) = open_reader(&path) else {
                return;
            };
            let request = HistorySearchRequest {
                limit: cache.read().max_entries.min(50_000),
                ..HistorySearchRequest::default()
            };
            if let Ok(entries) = search_sqlite(&connection, &request) {
                let mut cache = cache.write();
                for entry in entries.into_iter().rev() {
                    cache.push(entry);
                }
            }
        })
        .expect("spawn history cache warmup");
}

#[derive(Debug)]
struct HotCache {
    entries: VecDeque<HistoryEntry>,
    max_entries: usize,
    max_bytes: usize,
    estimated_bytes: usize,
}

impl HotCache {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            max_entries,
            max_bytes,
            estimated_bytes: 0,
        }
    }

    fn push(&mut self, mut entry: HistoryEntry) {
        if let Some(collapsed) = nexus_domain::collapsed_repeated_command(&entry.command) {
            entry.command = collapsed;
            entry.normalized_command = normalize_command(&entry.command);
        }
        self.estimated_bytes = self
            .estimated_bytes
            .saturating_add(estimate_entry_bytes(&entry));
        self.entries.push_back(entry);
        self.trim();
    }

    fn deduplicate(
        &mut self,
        normalized: &str,
        draft: &HistoryRecordDraft,
        now: OffsetDateTime,
    ) -> Option<HistoryEntryId> {
        let entry = self.entries.iter_mut().rev().find(|entry| {
            entry.normalized_command == normalized
                && entry.session_id == Some(draft.session_id)
                && entry.cwd.as_deref() == draft.cwd.as_deref()
                && entry.profile_id == draft.profile_id
                && entry.project_workspace_id == draft.project_workspace_id
                && entry.session_template_id == draft.session_template_id
                && entry.remote_context == draft.remote_context
        })?;
        entry.repeated_count = entry.repeated_count.saturating_add(1);
        entry.last_seen_at = now;
        entry.started_at = draft.started_at;
        entry.session_id = Some(draft.session_id);
        entry.tab_lineage_id = Some(draft.tab_lineage_id);
        entry.block_id = Some(draft.block_id);
        entry.source = draft.source;
        entry.git_root.clone_from(&draft.git_root);
        entry.git_branch.clone_from(&draft.git_branch);
        entry
            .project_workspace_id
            .clone_from(&draft.project_workspace_id);
        entry
            .session_template_id
            .clone_from(&draft.session_template_id);
        entry.workspace_generation = draft.workspace_generation;
        entry.remote_context = draft.remote_context;
        entry.duration_ms = None;
        entry.exit_code = None;
        entry.signal = None;
        Some(entry.id)
    }

    fn complete(&mut self, block_id: BlockId, completion: &HistoryCompletion) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .rev()
            .find(|entry| entry.block_id == Some(block_id))
        {
            entry.duration_ms = completion.duration_ms;
            entry.exit_code = completion.exit_code;
            entry.signal = completion.signal;
            if completion.cwd_after.is_some() {
                entry.cwd.clone_from(&completion.cwd_after);
            }
            entry.last_seen_at = OffsetDateTime::now_utc();
        }
    }

    fn delete(&mut self, id: HistoryEntryId) {
        if let Some(index) = self.entries.iter().position(|entry| entry.id == id)
            && let Some(entry) = self.entries.remove(index)
        {
            self.estimated_bytes = self
                .estimated_bytes
                .saturating_sub(estimate_entry_bytes(&entry));
        }
    }

    fn remove_commands(&mut self, commands: &std::collections::BTreeSet<String>) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|entry| !commands.contains(entry.command.trim()));
        self.estimated_bytes = self.entries.iter().map(estimate_entry_bytes).sum();
        before.saturating_sub(self.entries.len())
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.estimated_bytes = 0;
    }

    fn clear_scope(&mut self, scope: &HistoryClearScope) {
        if matches!(scope, HistoryClearScope::All) {
            self.clear();
            return;
        }
        self.entries.retain(|entry| match scope {
            HistoryClearScope::All => false,
            HistoryClearScope::CurrentDirectory(cwd) => entry.cwd.as_ref() != Some(cwd),
            HistoryClearScope::Repository(root) => entry.git_root.as_ref() != Some(root),
            HistoryClearScope::Session(session_id) => entry.session_id != Some(*session_id),
        });
        self.estimated_bytes = self.entries.iter().map(estimate_entry_bytes).sum();
        self.trim();
    }

    fn search(&self, query: &str, limit: usize) -> Vec<HistoryEntry> {
        self.search_scoped(query, limit, None)
    }

    fn search_scoped(
        &self,
        query: &str,
        limit: usize,
        remote_context: Option<bool>,
    ) -> Vec<HistoryEntry> {
        let normalized = query.to_lowercase();
        self.entries
            .iter()
            .rev()
            .filter(|entry| remote_context.is_none_or(|remote| entry.remote_context == remote))
            .filter(|entry| {
                normalized.is_empty()
                    || entry.normalized_command.contains(&normalized)
                    || subsequence(&normalized, &entry.normalized_command)
            })
            .take(limit)
            .cloned()
            .collect()
    }

    fn search_filtered(&self, request: &HistorySearchRequest) -> Vec<HistoryEntry> {
        self.search(&request.query, self.entries.len())
            .into_iter()
            .filter(|entry| {
                request
                    .cwd
                    .as_ref()
                    .is_none_or(|cwd| entry.cwd.as_ref() == Some(cwd))
                    && request
                        .git_root
                        .as_ref()
                        .is_none_or(|root| entry.git_root.as_ref() == Some(root))
                    && request
                        .project_workspace_id
                        .as_ref()
                        .is_none_or(|workspace_id| {
                            entry.project_workspace_id.as_ref() == Some(workspace_id)
                        })
                    && request
                        .session_template_id
                        .as_ref()
                        .is_none_or(|template_id| {
                            entry.session_template_id.as_ref() == Some(template_id)
                        })
                    && request
                        .session_id
                        .is_none_or(|session_id| entry.session_id == Some(session_id))
                    && request
                        .tab_lineage_id
                        .is_none_or(|tab_id| entry.tab_lineage_id == Some(tab_id))
                    && request
                        .pane_key
                        .as_ref()
                        .is_none_or(|pane_key| entry.pane_key.as_ref() == Some(pane_key))
                    && request
                        .remote_context
                        .is_none_or(|remote| entry.remote_context == remote)
                    && (!request.failures_only || entry.exit_code.is_some_and(|code| code != 0))
                    && (!request.user_commands_only || entry.source == CommandSource::Typed)
            })
            .take(request.limit)
            .collect()
    }

    fn best_prefix(
        &self,
        prefix: &str,
        session_id: Option<SessionId>,
        cwd: Option<&Path>,
        git_root: Option<&Path>,
        remote_context: Option<bool>,
    ) -> Option<HistoryEntry> {
        self.entries
            .iter()
            .rev()
            .filter(|entry| remote_context.is_none_or(|remote| entry.remote_context == remote))
            .filter(|entry| entry.command.starts_with(prefix) && entry.command != prefix)
            .max_by_key(|entry| {
                let mut score = i64::from(entry.repeated_count) * 10;
                if entry.session_id == session_id {
                    score += 10_000;
                }
                if entry.cwd.as_deref() == cwd {
                    score += 5_000;
                }
                if entry.git_root.as_deref() == git_root {
                    score += 3_000;
                }
                if entry.exit_code == Some(0) {
                    score += 250;
                } else if entry.exit_code.is_some() {
                    score -= 250;
                }
                score.saturating_add(entry.last_seen_at.unix_timestamp())
            })
            .cloned()
    }

    fn trim(&mut self) {
        while self.entries.len() > self.max_entries || self.estimated_bytes > self.max_bytes {
            let Some(entry) = self.entries.pop_front() else {
                break;
            };
            self.estimated_bytes = self
                .estimated_bytes
                .saturating_sub(estimate_entry_bytes(&entry));
        }
    }

    fn contextual_transitions(
        &self,
        request: &HistoryTransitionRequest,
        limit: usize,
    ) -> Vec<HistoryTransition> {
        collect_contextual_transitions(&self.entries, request, limit)
    }
}

#[derive(Debug)]
struct TransitionCache {
    entries: VecDeque<HistoryEntry>,
    max_entries: usize,
    max_bytes: usize,
    estimated_bytes: usize,
}

impl TransitionCache {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            max_entries,
            max_bytes,
            estimated_bytes: 0,
        }
    }

    fn push(&mut self, entry: HistoryEntry) {
        if self
            .entries
            .iter()
            .rev()
            .take(8)
            .any(|existing| existing.block_id == entry.block_id)
        {
            return;
        }
        self.estimated_bytes = self
            .estimated_bytes
            .saturating_add(estimate_entry_bytes(&entry));
        self.entries.push_back(entry);
        self.trim();
    }

    fn complete(&mut self, block_id: BlockId, completion: &HistoryCompletion) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .rev()
            .find(|entry| entry.block_id == Some(block_id))
        {
            entry.duration_ms = completion.duration_ms;
            entry.exit_code = completion.exit_code;
            entry.signal = completion.signal;
            if completion.cwd_after.is_some() {
                entry.cwd.clone_from(&completion.cwd_after);
            }
            entry.last_seen_at = OffsetDateTime::now_utc();
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.estimated_bytes = 0;
    }

    fn clear_scope(&mut self, scope: &HistoryClearScope) {
        if matches!(scope, HistoryClearScope::All) {
            self.clear();
            return;
        }
        self.entries.retain(|entry| match scope {
            HistoryClearScope::All => false,
            HistoryClearScope::CurrentDirectory(cwd) => entry.cwd.as_ref() != Some(cwd),
            HistoryClearScope::Repository(root) => entry.git_root.as_ref() != Some(root),
            HistoryClearScope::Session(session_id) => entry.session_id != Some(*session_id),
        });
        self.estimated_bytes = self.entries.iter().map(estimate_entry_bytes).sum();
        self.trim();
    }

    fn contextual_transitions(
        &self,
        request: &HistoryTransitionRequest,
        limit: usize,
    ) -> Vec<HistoryTransition> {
        collect_contextual_transitions(&self.entries, request, limit)
    }

    fn trim(&mut self) {
        while self.entries.len() > self.max_entries || self.estimated_bytes > self.max_bytes {
            let Some(entry) = self.entries.pop_front() else {
                break;
            };
            self.estimated_bytes = self
                .estimated_bytes
                .saturating_sub(estimate_entry_bytes(&entry));
        }
    }
}

fn global_local_history_request(prefix: &str, limit: usize) -> HistorySearchRequest {
    HistorySearchRequest {
        request_generation: 0,
        query: prefix.to_owned(),
        cwd: None,
        git_root: None,
        project_workspace_id: None,
        session_template_id: None,
        session_id: None,
        tab_lineage_id: None,
        pane_key: None,
        remote_context: Some(false),
        failures_only: false,
        user_commands_only: true,
        limit: limit.min(500),
    }
}

fn collect_contextual_transitions(
    entries: &VecDeque<HistoryEntry>,
    request: &HistoryTransitionRequest,
    limit: usize,
) -> Vec<HistoryTransition> {
    let normalized = normalize_command(&request.completed_command);
    if normalized.is_empty() || limit == 0 {
        return Vec::new();
    }
    let now = OffsetDateTime::now_utc();
    let mut anchors = entries
        .iter()
        .filter(|entry| transition_anchor_matches(entry, request, &normalized))
        .collect::<Vec<_>>();
    anchors.sort_by(|left, right| {
        transition_context_score(right, request, now)
            .cmp(&transition_context_score(left, request, now))
            .then_with(|| right.started_at.cmp(&left.started_at))
    });
    anchors.truncate(limit.saturating_mul(4).max(limit));

    let mut transitions = Vec::with_capacity(limit.min(anchors.len()));
    for anchor in anchors {
        let Some(next) = next_entry_in_lineage(entries, anchor) else {
            continue;
        };
        if !transition_user_command(next) || next.command.trim().is_empty() {
            continue;
        }
        let previous = previous_entries_in_lineage(entries, anchor, MAX_TRANSITION_PREVIOUS)
            .into_iter()
            .map(HistoryTransitionEntry::from)
            .collect();
        // One materialized transition is one observation. The exact invocation cache keeps
        // every current-process occurrence, while the persistent hot cache is deduplicated and
        // cannot prove that its repeated counters describe the same A -> B sequence. Giving a
        // deduplicated row extra weight would create false confidence after restart.
        let observation_weight = 1;
        transitions.push(HistoryTransition {
            previous,
            anchor: HistoryTransitionEntry::from(anchor),
            next: HistoryTransitionEntry::from(next),
            context_score: transition_context_score(anchor, request, now),
            observation_weight,
        });
        if transitions.len() >= limit {
            break;
        }
    }
    transitions
}

fn transition_anchor_matches(
    entry: &HistoryEntry,
    request: &HistoryTransitionRequest,
    normalized: &str,
) -> bool {
    entry.normalized_command == normalized
        && entry.shell_family == request.shell_family
        && entry.remote_context == request.remote_context
        && (!request.remote_context
            || request
                .session_template_id
                .as_ref()
                .is_none_or(|template| entry.session_template_id.as_ref() == Some(template)))
        && entry.privacy_class != HistoryPrivacyClass::SensitiveSkipped
        && transition_user_command(entry)
        && exit_status_compatible(entry.exit_code, request.exit_code)
}

fn transition_user_command(entry: &HistoryEntry) -> bool {
    entry.privacy_class != HistoryPrivacyClass::SensitiveSkipped
        && matches!(
            entry.source,
            CommandSource::Typed
                | CommandSource::History
                | CommandSource::Completion
                | CommandSource::FilePicker
                | CommandSource::Suggestion
                | CommandSource::Rerun
                | CommandSource::Paste
        )
}

fn next_entry_in_lineage<'a>(
    entries: &'a VecDeque<HistoryEntry>,
    anchor: &HistoryEntry,
) -> Option<&'a HistoryEntry> {
    entries
        .iter()
        .filter(|entry| same_history_lineage(entry, anchor))
        .filter(|entry| entry.started_at > anchor.started_at)
        .filter(|entry| entry.block_id != anchor.block_id)
        .filter(|entry| transition_user_command(entry))
        .min_by_key(|entry| entry.started_at)
}

fn previous_entries_in_lineage<'a>(
    entries: &'a VecDeque<HistoryEntry>,
    anchor: &HistoryEntry,
    limit: usize,
) -> Vec<&'a HistoryEntry> {
    let mut previous = entries
        .iter()
        .filter(|entry| same_history_lineage(entry, anchor))
        .filter(|entry| entry.started_at < anchor.started_at)
        .filter(|entry| transition_user_command(entry))
        .collect::<Vec<_>>();
    previous.sort_by_key(|entry| entry.started_at);
    let retain_from = previous.len().saturating_sub(limit);
    previous.into_iter().skip(retain_from).collect()
}

fn same_history_lineage(left: &HistoryEntry, right: &HistoryEntry) -> bool {
    left.session_id.is_some()
        && left.session_id == right.session_id
        && left.tab_lineage_id.is_some()
        && left.tab_lineage_id == right.tab_lineage_id
        && left.remote_context == right.remote_context
}

const fn exit_status_class(exit_code: Option<i32>) -> Option<bool> {
    match exit_code {
        Some(0) => Some(true),
        Some(_) => Some(false),
        None => None,
    }
}

fn exit_status_compatible(left: Option<i32>, right: Option<i32>) -> bool {
    match (exit_status_class(left), exit_status_class(right)) {
        (Some(left), Some(right)) => left == right,
        _ => true,
    }
}

fn transition_context_score(
    entry: &HistoryEntry,
    request: &HistoryTransitionRequest,
    now: OffsetDateTime,
) -> i32 {
    let mut score = 0i32;
    if entry.session_id == Some(request.session_id) {
        score += 80;
    }
    if entry.tab_lineage_id == Some(request.tab_lineage_id) {
        score += 70;
    }
    if request
        .project_workspace_id
        .as_ref()
        .is_some_and(|workspace| entry.project_workspace_id.as_ref() == Some(workspace))
    {
        score += 55;
    }
    if request
        .session_template_id
        .as_ref()
        .is_some_and(|template| entry.session_template_id.as_ref() == Some(template))
    {
        score += 50;
    }
    if request
        .cwd
        .as_ref()
        .is_some_and(|cwd| entry.cwd.as_ref() == Some(cwd))
    {
        score += 40;
    }
    if request
        .git_root
        .as_ref()
        .is_some_and(|root| entry.git_root.as_ref() == Some(root))
    {
        score += 30;
    }
    if request
        .git_branch
        .as_ref()
        .is_some_and(|branch| entry.git_branch.as_ref() == Some(branch))
    {
        score += 15;
    }
    if exit_status_class(entry.exit_code) == exit_status_class(request.exit_code)
        && exit_status_class(entry.exit_code).is_some()
    {
        score += 25;
    }
    let age = now - entry.last_seen_at;
    let age_hours = age.whole_hours().max(0);
    score += if age_hours < 1 {
        20
    } else if age_hours < 24 {
        14
    } else if age_hours < 24 * 7 {
        8
    } else if age_hours < 24 * 30 {
        4
    } else {
        0
    };
    score
}

#[derive(Debug)]
struct Redactor {
    patterns: Vec<Regex>,
    allowlist: HashSet<String>,
}

impl Default for Redactor {
    fn default() -> Self {
        Self::from_config(&HistoryConfig::default())
    }
}

impl Redactor {
    fn from_config(config: &HistoryConfig) -> Self {
        let mut raw_patterns = vec![
            r"(?i)(--password|--passwd|--token|--api[-_]?key|authorization\s*:|bearer\s+)(?:=|\s+)\S+".to_owned(),
            r"(?i)(AWS_SECRET_ACCESS_KEY|GOOGLE_APPLICATION_CREDENTIALS|AZURE_CLIENT_SECRET)\s*=".to_owned(),
            r"-----BEGIN (?:RSA |OPENSSH |EC )?PRIVATE KEY-----".to_owned(),
            r"(?i)curl\s+.*(?:-u|--user)\s+[^\s]+:[^\s]+".to_owned(),
        ];
        raw_patterns.extend(config.additional_secret_patterns.iter().cloned());
        let patterns = raw_patterns
            .into_iter()
            .filter_map(|pattern| Regex::new(&pattern).ok())
            .collect();
        Self {
            patterns,
            allowlist: config.redaction_allowlist.iter().cloned().collect(),
        }
    }
}

impl Redactor {
    fn is_sensitive(&self, command: &str) -> bool {
        if self.allowlist.contains(command) {
            return false;
        }
        self.patterns
            .iter()
            .any(|pattern| pattern.is_match(command))
    }
}

fn normalize_command(command: &str) -> String {
    command
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn subsequence(query: &str, candidate: &str) -> bool {
    let mut query = query.chars();
    let mut expected = query.next();
    for ch in candidate.chars() {
        if Some(ch) == expected {
            expected = query.next();
            if expected.is_none() {
                return true;
            }
        }
    }
    expected.is_none()
}

fn estimate_entry_bytes(entry: &HistoryEntry) -> usize {
    entry.command.len()
        + entry.normalized_command.len()
        + entry.shell_family.len()
        + entry.git_branch.as_ref().map_or(0, String::len)
        + entry.project_workspace_id.as_ref().map_or(0, String::len)
        + entry.session_template_id.as_ref().map_or(0, String::len)
        + entry.cwd.as_ref().map_or(0, |path| path.as_os_str().len())
        + entry
            .git_root
            .as_ref()
            .map_or(0, |path| path.as_os_str().len())
        + 256
}

fn to_millis(value: OffsetDateTime) -> i64 {
    let millis = value.unix_timestamp_nanos().div_euclid(1_000_000);
    i64::try_from(millis).unwrap_or_else(|_| {
        if millis.is_negative() {
            i64::MIN
        } else {
            i64::MAX
        }
    })
}

fn from_millis(value: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(value) * 1_000_000)
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

fn source_name(source: CommandSource) -> &'static str {
    match source {
        CommandSource::Typed => "typed",
        CommandSource::History => "history",
        CommandSource::Completion => "completion",
        CommandSource::FilePicker => "file_picker",
        CommandSource::Suggestion => "suggestion",
        CommandSource::Rerun => "rerun",
        CommandSource::Paste => "paste",
        CommandSource::WorkspaceBootstrap => "workspace_bootstrap",
        CommandSource::Api => "api",
    }
}

fn parse_source(value: &str) -> CommandSource {
    match value {
        "history" => CommandSource::History,
        "completion" => CommandSource::Completion,
        "file_picker" => CommandSource::FilePicker,
        "suggestion" => CommandSource::Suggestion,
        "rerun" => CommandSource::Rerun,
        "paste" => CommandSource::Paste,
        "workspace_bootstrap" => CommandSource::WorkspaceBootstrap,
        "api" => CommandSource::Api,
        _ => CommandSource::Typed,
    }
}

const fn privacy_value(value: HistoryPrivacyClass) -> i64 {
    match value {
        HistoryPrivacyClass::Normal => 0,
        HistoryPrivacyClass::Redacted => 1,
        HistoryPrivacyClass::SensitiveSkipped => 2,
    }
}

const fn parse_privacy(value: i64) -> HistoryPrivacyClass {
    match value {
        1 => HistoryPrivacyClass::Redacted,
        2 => HistoryPrivacyClass::SensitiveSkipped,
        _ => HistoryPrivacyClass::Normal,
    }
}

#[cfg(unix)]
fn set_user_only_permissions(path: &Path) -> Result<(), std::io::Error> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)] // Windows stub: POSIX mode bits have no equivalent here.
fn set_user_only_permissions(_path: &Path) -> Result<(), std::io::Error> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn draft(command: &str) -> HistoryRecordDraft {
        HistoryRecordDraft {
            command: command.to_owned(),
            shell_family: "zsh".to_owned(),
            profile_id: None,
            session_id: SessionId::new(),
            tab_lineage_id: TabLineageId::new(),
            pane_key: Some("pane".to_owned()),
            block_id: BlockId::new(),
            source: CommandSource::Typed,
            cwd: Some(PathBuf::from("/tmp")),
            git_root: None,
            git_branch: None,
            project_workspace_id: None,
            session_template_id: None,
            workspace_generation: None,
            remote_context: false,
            started_at: OffsetDateTime::now_utc(),
            incognito: false,
        }
    }

    #[test]
    fn redactor_rejects_obvious_token() {
        let redactor = Redactor::default();
        assert!(redactor.is_sensitive("curl --token secret-value"));
        assert!(!redactor.is_sensitive("git status"));
    }

    #[test]
    fn repeated_whole_commands_are_collapsed() {
        assert_eq!(
            nexus_domain::collapsed_repeated_command("sleep 20sleep 20").as_deref(),
            Some("sleep 20")
        );
        assert_eq!(
            nexus_domain::collapsed_repeated_command("sleep 20 sleep 20").as_deref(),
            Some("sleep 20")
        );
        assert_eq!(
            nexus_domain::collapsed_repeated_command("brew upgradebrew upgrade").as_deref(),
            Some("brew upgrade")
        );
        // A single token and a genuine repeated word with new arguments stay intact.
        assert_eq!(nexus_domain::collapsed_repeated_command("aaaaaaaa"), None);
        assert_eq!(
            nexus_domain::collapsed_repeated_command("brew upgrade --formula"),
            None
        );
        assert_eq!(nexus_domain::collapsed_repeated_command("echo echo"), None);
    }

    #[test]
    fn record_collapses_a_repeated_command_before_storing_it() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("history.sqlite3");
        prepare_database(&path).expect("prepare");
        let mut connection = open_writer(&path).expect("writer");
        let cache = Arc::new(RwLock::new(HotCache::new(1_000, 1_000_000)));
        record_entry(
            Some(&mut connection),
            &HistoryConfig::default(),
            &draft("sleep 20sleep 20"),
            &cache,
        )
        .expect("record");
        let entries = search_sqlite(&connection, &HistorySearchRequest::default()).expect("search");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].command, "sleep 20");
        assert_eq!(cache.read().entries.len(), 1);
        assert_eq!(cache.read().entries[0].command, "sleep 20");
    }

    #[test]
    fn repair_removes_only_high_confidence_glued_rows_from_sqlite_and_cache() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("history.sqlite3");
        prepare_database(&path).expect("prepare");
        let mut connection = open_writer(&path).expect("writer");
        let cache = Arc::new(RwLock::new(HotCache::new(1_000, 1_000_000)));
        for command in [
            "just dev",
            "ls -la",
            "just devls -la",
            "just devjust dev",
            "echo hello",
        ] {
            record_entry(
                Some(&mut connection),
                &HistoryConfig::default(),
                &draft(command),
                &cache,
            )
            .expect("record");
        }

        let report =
            repair_likely_concatenated_history(Some(&mut connection), &cache).expect("repair");
        // `just devjust dev` is collapsed to `just dev` while it is recorded, so only the
        // two-command seam remains for the startup repair. The helper drafts use fresh session
        // ids, so the collapsed row is stored separately rather than deduplicated.
        assert_eq!(report.scanned_entries, 5);
        assert_eq!(report.removed_entries, 1);
        assert_eq!(report.suspicious_commands, 1);

        let commands = search_sqlite(&connection, &HistorySearchRequest::default())
            .expect("search")
            .into_iter()
            .map(|entry| entry.command)
            .collect::<Vec<_>>();
        assert!(commands.contains(&"just dev".to_owned()));
        assert!(commands.contains(&"ls -la".to_owned()));
        assert!(commands.contains(&"echo hello".to_owned()));
        assert!(!commands.contains(&"just devls -la".to_owned()));
        assert!(!commands.contains(&"just devjust dev".to_owned()));
        assert_eq!(cache.read().entries.len(), 4);
    }

    #[test]
    fn sqlite_fts_round_trip() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("history.sqlite3");
        prepare_database(&path).expect("prepare");
        let mut connection = open_writer(&path).expect("writer");
        let cache = Arc::new(RwLock::new(HotCache::new(1_000, 1_000_000)));
        record_entry(
            Some(&mut connection),
            &HistoryConfig::default(),
            &draft("cargo test --workspace"),
            &cache,
        )
        .expect("record");
        let entries = search_sqlite(
            &connection,
            &HistorySearchRequest {
                query: "cargo test".to_owned(),
                ..HistorySearchRequest::default()
            },
        )
        .expect("search");
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn sqlite_history_round_trip_preserves_utf8_command_exactly() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("history.sqlite3");
        prepare_database(&path).expect("prepare");
        let mut connection = open_writer(&path).expect("writer");
        let cache = Arc::new(RwLock::new(HotCache::new(1_000, 1_000_000)));
        let command = "uv run summaries /Users/example/Desktop/subtitles/ --label=тест-😀";
        record_entry(
            Some(&mut connection),
            &HistoryConfig::default(),
            &draft(command),
            &cache,
        )
        .expect("record");

        let entries = search_sqlite(&connection, &HistorySearchRequest::default()).expect("search");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].command, command);
        assert_eq!(entries[0].command.as_bytes(), command.as_bytes());
    }

    #[test]
    fn schema_v4_backfills_known_legacy_ssh_rows_as_remote() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("history.sqlite3");
        prepare_database(&path).expect("prepare");
        let connection = open_writer(&path).expect("writer");
        let session = SessionId::new();
        let tab = TabLineageId::new();
        let mut entry = transition_test_entry("uname -a", session, tab, 1, false);
        entry.session_template_id = Some("ssh:legacy-host".to_owned());
        entry.remote_context = false;
        insert_sqlite(&connection, &entry).expect("legacy row");

        migrate(&connection).expect("schema-v4 backfill");
        let entries = search_sqlite(
            &connection,
            &HistorySearchRequest {
                session_template_id: Some("ssh:legacy-host".to_owned()),
                remote_context: Some(true),
                ..HistorySearchRequest::default()
            },
        )
        .expect("remote search");
        assert_eq!(entries.len(), 1);
        assert!(entries[0].remote_context);
    }

    #[test]
    fn workspace_scope_filters_and_prevents_cross_workspace_deduplication() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("history.sqlite3");
        prepare_database(&path).expect("prepare");
        let mut connection = open_writer(&path).expect("writer");
        let cache = Arc::new(RwLock::new(HotCache::new(1_000, 1_000_000)));
        let mut first = draft("cargo test");
        first.project_workspace_id = Some("workspace-a".to_owned());
        first.session_template_id = Some("shell".to_owned());
        let mut second = draft("cargo test");
        second.project_workspace_id = Some("workspace-b".to_owned());
        second.session_template_id = Some("shell".to_owned());
        record_entry(
            Some(&mut connection),
            &HistoryConfig::default(),
            &first,
            &cache,
        )
        .expect("first record");
        record_entry(
            Some(&mut connection),
            &HistoryConfig::default(),
            &second,
            &cache,
        )
        .expect("second record");
        assert_eq!(cache.read().entries.len(), 2);
        let entries = search_sqlite(
            &connection,
            &HistorySearchRequest {
                project_workspace_id: Some("workspace-a".to_owned()),
                ..HistorySearchRequest::default()
            },
        )
        .expect("workspace search");
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].project_workspace_id.as_deref(),
            Some("workspace-a")
        );
    }

    #[test]
    fn session_template_scope_separates_remote_host_history() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("history.sqlite3");
        prepare_database(&path).expect("prepare");
        let mut connection = open_writer(&path).expect("writer");
        let cache = Arc::new(RwLock::new(HotCache::new(1_000, 1_000_000)));
        let mut first = draft("apt update");
        first.session_template_id = Some("ssh:host-a".to_owned());
        first.remote_context = true;
        let mut second = draft("dnf update");
        second.session_template_id = Some("ssh:host-b".to_owned());
        second.remote_context = true;
        record_entry(
            Some(&mut connection),
            &HistoryConfig::default(),
            &first,
            &cache,
        )
        .expect("first record");
        record_entry(
            Some(&mut connection),
            &HistoryConfig::default(),
            &second,
            &cache,
        )
        .expect("second record");
        let entries = search_sqlite(
            &connection,
            &HistorySearchRequest {
                session_template_id: Some("ssh:host-a".to_owned()),
                ..HistorySearchRequest::default()
            },
        )
        .expect("host-scoped search");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].command, "apt update");

        let cached = cache.read().search_filtered(&HistorySearchRequest {
            query: String::new(),
            session_template_id: Some("ssh:host-a".to_owned()),
            remote_context: Some(true),
            user_commands_only: true,
            limit: 500,
            ..HistorySearchRequest::default()
        });
        assert_eq!(cached.len(), 1);
        assert_eq!(cached[0].command, "apt update");
    }

    #[test]
    fn tab_lineage_scopes_sqlite_and_hot_cache_history() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("history.sqlite3");
        prepare_database(&path).expect("prepare");
        let mut connection = open_writer(&path).expect("writer");
        let cache = Arc::new(RwLock::new(HotCache::new(1_000, 1_000_000)));
        let tab_a = TabLineageId::new();
        let tab_b = TabLineageId::new();
        let mut first = draft("cargo test");
        first.tab_lineage_id = tab_a;
        let mut second = draft("cargo test");
        second.tab_lineage_id = tab_a;
        let mut other = draft("git status");
        other.tab_lineage_id = tab_b;
        for entry in [&first, &second, &other] {
            record_entry(
                Some(&mut connection),
                &HistoryConfig::default(),
                entry,
                &cache,
            )
            .expect("record");
        }
        let entries = search_sqlite(
            &connection,
            &HistorySearchRequest {
                tab_lineage_id: Some(tab_a),
                user_commands_only: true,
                ..HistorySearchRequest::default()
            },
        )
        .expect("tab search");
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|entry| entry.command == "cargo test"));
        assert!(
            entries
                .iter()
                .all(|entry| entry.tab_lineage_id == Some(tab_a))
        );
        let cached = cache.read().search_filtered(&HistorySearchRequest {
            tab_lineage_id: Some(tab_a),
            user_commands_only: true,
            limit: 500,
            ..HistorySearchRequest::default()
        });
        assert_eq!(cached.len(), 2);
        assert!(
            cached
                .iter()
                .all(|entry| entry.tab_lineage_id == Some(tab_a))
        );
        assert!(cached.iter().all(|entry| entry.command == "cargo test"));
    }

    #[test]
    fn pane_key_scopes_split_pane_history_in_sqlite_and_hot_cache() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("history.sqlite3");
        prepare_database(&path).expect("prepare");
        let mut connection = open_writer(&path).expect("writer");
        let cache = Arc::new(RwLock::new(HotCache::new(1_000, 1_000_000)));
        let tab = TabLineageId::new();
        let mut left = draft("git status");
        left.tab_lineage_id = tab;
        left.pane_key = Some("pane-left".to_owned());
        let mut right = draft("cargo test");
        right.tab_lineage_id = tab;
        right.pane_key = Some("pane-right".to_owned());
        for entry in [&left, &right] {
            record_entry(
                Some(&mut connection),
                &HistoryConfig::default(),
                entry,
                &cache,
            )
            .expect("record");
        }
        let request = HistorySearchRequest {
            tab_lineage_id: Some(tab),
            pane_key: Some("pane-left".to_owned()),
            user_commands_only: true,
            ..HistorySearchRequest::default()
        };
        let entries = search_sqlite(&connection, &request).expect("pane search");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].command, "git status");
        assert_eq!(entries[0].pane_key.as_deref(), Some("pane-left"));
        let cached = cache.read().search_filtered(&request);
        assert_eq!(cached.len(), 1);
        assert_eq!(cached[0].command, "git status");
        let empty_query_cached = cache.read().search_filtered(&HistorySearchRequest {
            query: String::new(),
            limit: 500,
            ..request
        });
        assert_eq!(empty_query_cached.len(), 1);
        assert_eq!(empty_query_cached[0].command, "git status");
        // A tab-lineage-only selector still sees both panes; only the pane filter separates them.
        let both = search_sqlite(
            &connection,
            &HistorySearchRequest {
                tab_lineage_id: Some(tab),
                user_commands_only: true,
                ..HistorySearchRequest::default()
            },
        )
        .expect("tab search");
        assert_eq!(both.len(), 2);
    }

    #[test]
    fn global_local_history_request_includes_other_panes_and_legacy_rows_only() {
        let mut cache = HotCache::new(100, 1_000_000);
        let mut own = draft("git status");
        own.pane_key = Some("pane-left".to_owned());
        let mut sibling = draft("cargo test");
        sibling.pane_key = Some("pane-right".to_owned());
        let mut legacy = draft("just package-macos");
        legacy.pane_key = None;
        let mut remote = draft("git push origin main");
        remote.remote_context = true;
        remote.pane_key = Some("pane-remote".to_owned());
        let mut bootstrap = draft("cd /repo");
        bootstrap.source = CommandSource::WorkspaceBootstrap;
        bootstrap.pane_key = Some("pane-left".to_owned());
        for value in [own, sibling, legacy, remote, bootstrap] {
            cache.push(HistoryEntry {
                id: HistoryEntryId::new(),
                command: value.command.clone(),
                normalized_command: normalize_command(&value.command),
                shell_family: value.shell_family,
                profile_id: None,
                session_id: Some(value.session_id),
                tab_lineage_id: Some(value.tab_lineage_id),
                pane_key: value.pane_key,
                block_id: Some(value.block_id),
                source: value.source,
                cwd: value.cwd,
                git_root: None,
                git_branch: None,
                project_workspace_id: None,
                session_template_id: None,
                workspace_generation: None,
                remote_context: value.remote_context,
                started_at: value.started_at,
                duration_ms: None,
                exit_code: Some(0),
                signal: None,
                repeated_count: 1,
                first_seen_at: value.started_at,
                last_seen_at: value.started_at,
                privacy_class: HistoryPrivacyClass::Normal,
            });
        }
        let all = cache.search_filtered(&global_local_history_request("", 500));
        let mut commands = all
            .into_iter()
            .map(|entry| entry.command)
            .collect::<Vec<_>>();
        commands.sort();
        assert_eq!(
            commands,
            vec!["cargo test", "git status", "just package-macos"]
        );
        let pane_only = cache.search_filtered(&HistorySearchRequest {
            pane_key: Some("pane-left".to_owned()),
            ..global_local_history_request("", 500)
        });
        assert_eq!(pane_only.len(), 1);
        assert_eq!(pane_only[0].command, "git status");
    }

    #[test]
    fn cache_prefers_current_session() {
        let mut cache = HotCache::new(100, 1_000_000);
        let current = SessionId::new();
        let mut first = draft("git checkout main");
        first.session_id = SessionId::new();
        let mut second = draft("git checkout feature");
        second.session_id = current;
        for value in [first, second] {
            let entry = HistoryEntry {
                id: HistoryEntryId::new(),
                command: value.command.clone(),
                normalized_command: normalize_command(&value.command),
                shell_family: value.shell_family,
                profile_id: None,
                session_id: Some(value.session_id),
                tab_lineage_id: Some(value.tab_lineage_id),
                pane_key: value.pane_key,
                block_id: Some(value.block_id),
                source: CommandSource::Typed,
                cwd: value.cwd,
                git_root: None,
                git_branch: None,
                project_workspace_id: None,
                session_template_id: None,
                workspace_generation: None,
                remote_context: false,
                started_at: value.started_at,
                duration_ms: None,
                exit_code: Some(0),
                signal: None,
                repeated_count: 1,
                first_seen_at: value.started_at,
                last_seen_at: value.started_at,
                privacy_class: HistoryPrivacyClass::Normal,
            };
            cache.push(entry);
        }
        assert_eq!(
            cache
                .best_prefix(
                    "git check",
                    Some(current),
                    Some(Path::new("/tmp")),
                    None,
                    Some(false),
                )
                .expect("suggestion")
                .command,
            "git checkout feature"
        );
    }
    #[test]
    fn deduplication_tracks_latest_block_for_completion() {
        let mut cache = HotCache::new(100, 1024 * 1024);
        let now = OffsetDateTime::now_utc();
        let session = SessionId::new();
        let first_block = BlockId::new();
        cache.push(HistoryEntry {
            id: HistoryEntryId::new(),
            command: "cargo test".to_owned(),
            normalized_command: "cargo test".to_owned(),
            shell_family: "zsh".to_owned(),
            profile_id: None,
            session_id: Some(session),
            tab_lineage_id: Some(TabLineageId::new()),
            pane_key: Some("pane".to_owned()),
            block_id: Some(first_block),
            source: CommandSource::Typed,
            cwd: Some(PathBuf::from("/repo")),
            git_root: Some(PathBuf::from("/repo")),
            git_branch: Some("main".to_owned()),
            project_workspace_id: None,
            session_template_id: None,
            workspace_generation: None,
            remote_context: false,
            started_at: now,
            duration_ms: Some(1),
            exit_code: Some(0),
            signal: None,
            repeated_count: 1,
            first_seen_at: now,
            last_seen_at: now,
            privacy_class: HistoryPrivacyClass::Normal,
        });
        let second_block = BlockId::new();
        let draft = HistoryRecordDraft {
            command: "cargo test".to_owned(),
            shell_family: "zsh".to_owned(),
            profile_id: None,
            session_id: session,
            tab_lineage_id: TabLineageId::new(),
            pane_key: Some("pane".to_owned()),
            block_id: second_block,
            source: CommandSource::Rerun,
            cwd: Some(PathBuf::from("/repo")),
            git_root: Some(PathBuf::from("/repo")),
            git_branch: Some("feature".to_owned()),
            project_workspace_id: None,
            session_template_id: None,
            workspace_generation: None,
            remote_context: false,
            started_at: now,
            incognito: false,
        };
        cache
            .deduplicate("cargo test", &draft, now)
            .expect("dedupe");
        cache.complete(
            second_block,
            &HistoryCompletion {
                exit_code: Some(7),
                ..HistoryCompletion::default()
            },
        );
        let entry = cache.entries.back().expect("entry");
        assert_eq!(entry.block_id, Some(second_block));
        assert_eq!(entry.exit_code, Some(7));
        assert_eq!(entry.source, CommandSource::Rerun);
    }
    fn persistent_transition_draft(
        command: &str,
        session_id: SessionId,
        tab_lineage_id: TabLineageId,
        remote_context: bool,
        second: i64,
    ) -> HistoryRecordDraft {
        HistoryRecordDraft {
            command: command.to_owned(),
            shell_family: "zsh".to_owned(),
            profile_id: None,
            session_id,
            tab_lineage_id,
            pane_key: Some("pane".to_owned()),
            block_id: BlockId::new(),
            source: CommandSource::Typed,
            cwd: Some(PathBuf::from("/repo")),
            git_root: Some(PathBuf::from("/repo")),
            git_branch: Some("main".to_owned()),
            project_workspace_id: Some("workspace".to_owned()),
            session_template_id: Some(if remote_context {
                "ssh:host-a".to_owned()
            } else {
                "local".to_owned()
            }),
            workspace_generation: Some(1),
            remote_context,
            started_at: OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(second),
            incognito: false,
        }
    }

    #[test]
    fn persistent_transition_counts_survive_database_reopen() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("history.sqlite3");
        prepare_database(&path).expect("prepare");
        let session = SessionId::new();
        let tab = TabLineageId::new();
        {
            let mut connection = open_writer(&path).expect("writer");
            let mut writer = PersistentTransitionWriter::default();
            for (offset, command) in ["cargo check", "cargo test", "cargo check", "cargo test"]
                .into_iter()
                .enumerate()
            {
                let draft = persistent_transition_draft(
                    command,
                    session,
                    tab,
                    false,
                    i64::try_from(offset).expect("offset") + 1,
                );
                writer
                    .observe(Some(&mut connection), &draft)
                    .expect("observe transition");
            }
        }
        let connection = open_reader(&path).expect("reader");
        let transitions = query_transition_stats(
            &connection,
            &transition_request(SessionId::new(), TabLineageId::new(), false),
            25,
        )
        .expect("persistent transitions");
        let transition = transitions
            .iter()
            .find(|transition| transition.next.command == "cargo test")
            .expect("cargo test transition");
        assert_eq!(transition.observation_weight, 2);
    }

    #[test]
    fn persistent_transition_scope_keeps_local_and_remote_separate_and_clearable() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("history.sqlite3");
        prepare_database(&path).expect("prepare");
        let local_session = SessionId::new();
        let remote_session = SessionId::new();
        let local_tab = TabLineageId::new();
        let remote_tab = TabLineageId::new();
        let mut connection = open_writer(&path).expect("writer");
        let mut writer = PersistentTransitionWriter::default();
        for draft in [
            persistent_transition_draft("cargo check", local_session, local_tab, false, 1),
            persistent_transition_draft("cargo test", local_session, local_tab, false, 2),
            persistent_transition_draft("cargo check", remote_session, remote_tab, true, 3),
            persistent_transition_draft("remote-next", remote_session, remote_tab, true, 4),
        ] {
            writer
                .observe(Some(&mut connection), &draft)
                .expect("observe");
        }
        let local = query_transition_stats(
            &connection,
            &transition_request(local_session, local_tab, false),
            25,
        )
        .expect("local transitions");
        assert!(
            local
                .iter()
                .any(|transition| transition.next.command == "cargo test")
        );
        assert!(
            local
                .iter()
                .all(|transition| !transition.next.remote_context)
        );
        let remote = query_transition_stats(
            &connection,
            &transition_request(remote_session, remote_tab, true),
            25,
        )
        .expect("remote transitions");
        assert!(
            remote
                .iter()
                .any(|transition| transition.next.command == "remote-next")
        );
        assert!(
            remote
                .iter()
                .all(|transition| transition.next.remote_context)
        );

        clear_scope_sqlite(&mut connection, &HistoryClearScope::Session(local_session))
            .expect("clear local session");
        let local = query_transition_stats(
            &connection,
            &transition_request(local_session, local_tab, false),
            25,
        )
        .expect("local after clear");
        assert!(local.is_empty());
        let remote = query_transition_stats(
            &connection,
            &transition_request(remote_session, remote_tab, true),
            25,
        )
        .expect("remote after local clear");
        assert!(!remote.is_empty());
    }

    fn transition_test_entry(
        command: &str,
        session_id: SessionId,
        tab_lineage_id: TabLineageId,
        second: i64,
        remote_context: bool,
    ) -> HistoryEntry {
        let started_at = OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(second);
        HistoryEntry {
            id: HistoryEntryId::new(),
            command: command.to_owned(),
            normalized_command: normalize_command(command),
            shell_family: "zsh".to_owned(),
            profile_id: None,
            session_id: Some(session_id),
            tab_lineage_id: Some(tab_lineage_id),
            pane_key: Some("pane".to_owned()),
            block_id: Some(BlockId::new()),
            source: CommandSource::Typed,
            cwd: Some(PathBuf::from("/repo")),
            git_root: Some(PathBuf::from("/repo")),
            git_branch: Some("main".to_owned()),
            project_workspace_id: Some("workspace".to_owned()),
            session_template_id: Some(if remote_context {
                "ssh:host-a".to_owned()
            } else {
                "local".to_owned()
            }),
            workspace_generation: Some(1),
            remote_context,
            started_at,
            duration_ms: Some(10),
            exit_code: Some(0),
            signal: None,
            repeated_count: 1,
            first_seen_at: started_at,
            last_seen_at: started_at,
            privacy_class: HistoryPrivacyClass::Normal,
        }
    }

    fn transition_request(
        session_id: SessionId,
        tab_lineage_id: TabLineageId,
        remote_context: bool,
    ) -> HistoryTransitionRequest {
        HistoryTransitionRequest {
            request_generation: 1,
            completed_command: "cargo check".to_owned(),
            shell_family: "zsh".to_owned(),
            session_id,
            tab_lineage_id,
            cwd: Some(PathBuf::from("/repo")),
            git_root: Some(PathBuf::from("/repo")),
            git_branch: Some("main".to_owned()),
            project_workspace_id: Some("workspace".to_owned()),
            session_template_id: Some(if remote_context {
                "ssh:host-a".to_owned()
            } else {
                "local".to_owned()
            }),
            exit_code: Some(0),
            remote_context,
            max_examples: 25,
        }
    }

    #[test]
    fn remote_transition_candidates_are_scoped_to_the_same_ssh_host_template() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("history.sqlite3");
        prepare_database(&path).expect("prepare");
        let host_a_session = SessionId::new();
        let other_host_session = SessionId::new();
        let host_a_tab = TabLineageId::new();
        let other_host_tab = TabLineageId::new();
        let mut connection = open_writer(&path).expect("writer");
        let mut writer = PersistentTransitionWriter::default();

        let mut host_a_anchor =
            persistent_transition_draft("cargo check", host_a_session, host_a_tab, true, 1);
        host_a_anchor.session_template_id = Some("ssh:host-a".to_owned());
        let mut host_a_next =
            persistent_transition_draft("host-a-next", host_a_session, host_a_tab, true, 2);
        host_a_next.session_template_id = Some("ssh:host-a".to_owned());
        let mut other_host_anchor =
            persistent_transition_draft("cargo check", other_host_session, other_host_tab, true, 3);
        other_host_anchor.session_template_id = Some("ssh:host-b".to_owned());
        let mut other_host_next =
            persistent_transition_draft("host-b-next", other_host_session, other_host_tab, true, 4);
        other_host_next.session_template_id = Some("ssh:host-b".to_owned());

        for draft in [
            host_a_anchor,
            host_a_next,
            other_host_anchor,
            other_host_next,
        ] {
            writer
                .observe(Some(&mut connection), &draft)
                .expect("observe remote transition");
        }

        let request = transition_request(host_a_session, host_a_tab, true);
        let transitions =
            query_transition_stats(&connection, &request, 25).expect("host-a transition stats");
        assert!(
            transitions
                .iter()
                .any(|transition| transition.next.command == "host-a-next")
        );
        assert!(
            transitions
                .iter()
                .all(|transition| transition.next.command != "host-b-next")
        );

        let entries = VecDeque::from([
            {
                let mut entry =
                    transition_test_entry("cargo check", host_a_session, host_a_tab, 10, true);
                entry.session_template_id = Some("ssh:host-a".to_owned());
                entry
            },
            {
                let mut entry =
                    transition_test_entry("host-a-next", host_a_session, host_a_tab, 11, true);
                entry.session_template_id = Some("ssh:host-a".to_owned());
                entry
            },
            {
                let mut entry =
                    transition_test_entry("cargo check", host_a_session, host_a_tab, 12, true);
                entry.session_template_id = Some("ssh:host-b".to_owned());
                entry
            },
            {
                let mut entry =
                    transition_test_entry("host-b-next", host_a_session, host_a_tab, 13, true);
                entry.session_template_id = Some("ssh:host-b".to_owned());
                entry
            },
        ]);
        let transitions = collect_contextual_transitions(&entries, &request, 25);
        assert!(
            transitions
                .iter()
                .any(|transition| transition.next.command == "host-a-next")
        );
        assert!(
            transitions
                .iter()
                .all(|transition| transition.next.command != "host-b-next")
        );
    }

    #[test]
    fn contextual_transition_stays_in_tab_lineage_and_keeps_only_two_previous_commands() {
        let session = SessionId::new();
        let tab = TabLineageId::new();
        let other_tab = TabLineageId::new();
        let entries = VecDeque::from([
            transition_test_entry("git status", session, tab, 1, false),
            transition_test_entry("git diff", session, tab, 2, false),
            transition_test_entry("cargo fmt", session, tab, 3, false),
            transition_test_entry("cargo check", session, tab, 4, false),
            transition_test_entry("cargo test", session, tab, 5, false),
            transition_test_entry("cargo check", session, other_tab, 6, false),
            transition_test_entry("wrong-next", session, other_tab, 7, false),
        ]);
        let transitions =
            collect_contextual_transitions(&entries, &transition_request(session, tab, false), 25);
        let current = transitions
            .iter()
            .find(|transition| transition.anchor.tab_lineage_id == Some(tab))
            .expect("matching lineage transition");
        assert_eq!(current.next.command, "cargo test");
        assert_eq!(current.previous.len(), 2);
        assert_eq!(current.previous[0].command, "git diff");
        assert_eq!(current.previous[1].command, "cargo fmt");
    }

    #[test]
    fn contextual_transitions_never_mix_local_and_remote_history() {
        let session = SessionId::new();
        let tab = TabLineageId::new();
        let entries = VecDeque::from([
            transition_test_entry("cargo check", session, tab, 1, false),
            transition_test_entry("cargo test", session, tab, 2, false),
            transition_test_entry("cargo check", session, tab, 3, true),
            transition_test_entry("remote-next", session, tab, 4, true),
        ]);
        let local =
            collect_contextual_transitions(&entries, &transition_request(session, tab, false), 25);
        let remote =
            collect_contextual_transitions(&entries, &transition_request(session, tab, true), 25);
        assert!(
            local
                .iter()
                .all(|transition| !transition.anchor.remote_context)
        );
        assert!(
            local
                .iter()
                .all(|transition| transition.next.command == "cargo test")
        );
        assert!(
            remote
                .iter()
                .all(|transition| transition.anchor.remote_context)
        );
        assert!(
            remote
                .iter()
                .all(|transition| transition.next.command == "remote-next")
        );
    }

    #[test]
    fn contextual_transition_query_is_bounded_to_twenty_five_examples() {
        let requested_session = SessionId::new();
        let requested_tab = TabLineageId::new();
        let mut entries = VecDeque::new();
        for index in 0..40i64 {
            let session = if index == 39 {
                requested_session
            } else {
                SessionId::new()
            };
            let tab = if index == 39 {
                requested_tab
            } else {
                TabLineageId::new()
            };
            entries.push_back(transition_test_entry(
                "cargo check",
                session,
                tab,
                index.saturating_mul(2),
                false,
            ));
            entries.push_back(transition_test_entry(
                "cargo test",
                session,
                tab,
                index.saturating_mul(2).saturating_add(1),
                false,
            ));
        }
        let transitions = collect_contextual_transitions(
            &entries,
            &transition_request(requested_session, requested_tab, false),
            25,
        );
        assert_eq!(transitions.len(), 25);
    }

    #[test]
    fn sensitive_history_entries_never_enter_contextual_transitions() {
        let session = SessionId::new();
        let tab = TabLineageId::new();
        let mut anchor = transition_test_entry("cargo check", session, tab, 1, false);
        anchor.privacy_class = HistoryPrivacyClass::SensitiveSkipped;
        let entries = VecDeque::from([
            anchor,
            transition_test_entry("cargo test", session, tab, 2, false),
        ]);
        assert!(
            collect_contextual_transitions(&entries, &transition_request(session, tab, false), 25,)
                .is_empty()
        );

        let mut sensitive_next = transition_test_entry("cargo test", session, tab, 4, false);
        sensitive_next.privacy_class = HistoryPrivacyClass::SensitiveSkipped;
        let entries = VecDeque::from([
            transition_test_entry("cargo check", session, tab, 3, false),
            sensitive_next,
        ]);
        assert!(
            collect_contextual_transitions(&entries, &transition_request(session, tab, false), 25,)
                .is_empty()
        );
        assert!(Redactor::default().is_sensitive("curl --token secret-value"));
    }

    #[test]
    fn successful_and_failed_anchor_transitions_are_separated() {
        let session = SessionId::new();
        let tab = TabLineageId::new();
        let mut success_anchor = transition_test_entry("cargo check", session, tab, 1, false);
        success_anchor.exit_code = Some(0);
        let mut failed_anchor = transition_test_entry("cargo check", session, tab, 3, false);
        failed_anchor.exit_code = Some(101);
        let entries = VecDeque::from([
            success_anchor,
            transition_test_entry("cargo test", session, tab, 2, false),
            failed_anchor,
            transition_test_entry("cargo fix", session, tab, 4, false),
        ]);

        let mut successful_request = transition_request(session, tab, false);
        successful_request.exit_code = Some(0);
        let successful = collect_contextual_transitions(&entries, &successful_request, 25);
        assert_eq!(successful.len(), 1);
        assert_eq!(successful[0].next.command, "cargo test");

        let mut failed_request = transition_request(session, tab, false);
        failed_request.exit_code = Some(101);
        let failed = collect_contextual_transitions(&entries, &failed_request, 25);
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].next.command, "cargo fix");
    }
}
