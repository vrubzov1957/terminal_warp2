//! Local-first command history backed by SQLite/WAL/FTS5 with a bounded hot
//! cache and an in-memory fail-open mode.

use directories::ProjectDirs;
use flume::{Receiver, Sender};
use nexus_domain::{
    BlockId, CommandSource, HistoryConfig, HistoryEntryId, ProfileId, SessionId, TabLineageId,
};
use parking_lot::RwLock;
use regex::Regex;
use rusqlite::{Connection, OpenFlags, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashSet, VecDeque},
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
const SCHEMA_VERSION: i64 = 3;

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
    pub block_id: Option<BlockId>,
    pub source: CommandSource,
    pub cwd: Option<PathBuf>,
    pub git_root: Option<PathBuf>,
    pub git_branch: Option<String>,
    pub project_workspace_id: Option<String>,
    pub session_template_id: Option<String>,
    pub workspace_generation: Option<u64>,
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
    pub block_id: BlockId,
    pub source: CommandSource,
    pub cwd: Option<PathBuf>,
    pub git_root: Option<PathBuf>,
    pub git_branch: Option<String>,
    pub project_workspace_id: Option<String>,
    pub session_template_id: Option<String>,
    pub workspace_generation: Option<u64>,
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
            .map_err(map_try_send)
    }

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
        let command = WriterCommand::Record { draft, reply: tx };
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
            .writer_tx
            .try_send(WriterCommand::Complete {
                block_id,
                completion,
            })
            .map_err(map_try_send)
    }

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

    pub fn delete(&self, id: HistoryEntryId) -> Result<(), HistoryError> {
        self.inner
            .writer_tx
            .try_send(WriterCommand::Delete(id))
            .map_err(map_try_send)
    }

    pub fn clear_all(&self) -> Result<(), HistoryError> {
        self.clear_scope(HistoryClearScope::All)
    }

    pub fn clear_scope(&self, scope: HistoryClearScope) -> Result<(), HistoryError> {
        self.inner
            .writer_tx
            .try_send(WriterCommand::ClearScope(scope))
            .map_err(map_try_send)
    }

    #[must_use]
    pub fn hot_suggestion(
        &self,
        prefix: &str,
        session_id: Option<SessionId>,
        cwd: Option<&Path>,
        git_root: Option<&Path>,
    ) -> Option<HistoryEntry> {
        if prefix.is_empty() {
            return None;
        }
        self.inner
            .cache
            .read()
            .best_prefix(prefix, session_id, cwd, git_root)
    }

    #[must_use]
    pub fn hot_candidates(&self, prefix: &str, limit: usize) -> Vec<HistoryEntry> {
        self.inner.cache.read().search(prefix, limit.min(500))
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

fn map_try_send<T>(error: flume::TrySendError<T>) -> HistoryError {
    match error {
        flume::TrySendError::Full(_) => HistoryError::QueueFull,
        flume::TrySendError::Disconnected(_) => HistoryError::WorkerUnavailable,
    }
}

enum WriterCommand {
    Record {
        draft: HistoryRecordDraft,
        reply: Sender<Result<HistoryRecordOutcome, HistoryError>>,
    },
    Complete {
        block_id: BlockId,
        completion: HistoryCompletion,
    },
    Delete(HistoryEntryId),
    ClearScope(HistoryClearScope),
    SetPaused(bool),
    Shutdown,
}

enum ReadCommand {
    Search {
        request: HistorySearchRequest,
        reply: Sender<Result<HistorySearchResult, HistoryError>>,
    },
    Shutdown,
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
            while let Ok(command) = rx.recv() {
                match command {
                    WriterCommand::Record { draft, reply } => {
                        let outcome = record_entry(
                            connection.as_mut(),
                            &config,
                            &draft,
                            &cache,
                        );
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
                        cache.write().delete(id);
                        if let Some(connection) = connection.as_mut() {
                            let _ = connection.execute(
                                "DELETE FROM history_entry WHERE entry_uuid = ?1",
                                [id.to_string()],
                            );
                        }
                    }
                    WriterCommand::ClearScope(scope) => {
                        cache.write().clear_scope(&scope);
                        if let Some(connection) = connection.as_mut()
                            && let Err(error) = clear_scope_sqlite(connection, &scope)
                        {
                            tracing::warn!(%error, "history scoped clear failed");
                        }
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
                            .map(|entries| HistorySearchResult {
                                request_generation: request.request_generation,
                                entries,
                                degraded: false,
                            })
                            .unwrap_or_else(|| HistorySearchResult {
                                request_generation: request.request_generation,
                                entries: cache.read().search_filtered(&request),
                                degraded: true,
                            });
                        let _ = reply.send(Ok(result));
                    }
                    ReadCommand::Shutdown => break,
                }
            }
        })
        .expect("spawn history reader");
}

fn history_database_path() -> Option<PathBuf> {
    ProjectDirs::from("dev", "nexus", "NexusTerminal")
        .map(|dirs| dirs.data_local_dir().join("history.sqlite3"))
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
             privacy_class INTEGER NOT NULL DEFAULT 0
         );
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
    ensure_column(connection, "history_entry", "project_workspace_id", "TEXT")?;
    ensure_column(connection, "history_entry", "session_template_id", "TEXT")?;
    ensure_column(
        connection,
        "history_entry",
        "workspace_generation",
        "INTEGER",
    )?;
    connection.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_history_workspace_time
             ON history_entry(project_workspace_id, last_seen_at_ms DESC);
         CREATE INDEX IF NOT EXISTS idx_history_workspace_session
             ON history_entry(project_workspace_id, session_template_id, last_seen_at_ms DESC);
         CREATE INDEX IF NOT EXISTS idx_history_session_time
             ON history_entry(session_id, last_seen_at_ms DESC);
         CREATE INDEX IF NOT EXISTS idx_history_tab_lineage_time
             ON history_entry(tab_lineage_id, last_seen_at_ms DESC);",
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
    let normalized = normalize_command(&draft.command);
    if config.deduplicate {
        if let Some(existing) = cache.write().deduplicate(&normalized, draft, now) {
            if let Some(connection) = connection {
                let transaction = connection.transaction()?;
                transaction.execute(
                    "UPDATE history_entry
                     SET repeated_count = repeated_count + 1, last_seen_at_ms = ?1,
                         session_id = ?2, tab_lineage_id = ?3, block_id = ?4, started_at_ms = ?5,
                         source = ?6, git_root = ?7, git_branch = ?8,
                         project_workspace_id = ?9, session_template_id = ?10,
                         workspace_generation = ?11,
                         duration_ms = NULL, exit_code = NULL, signal = NULL
                     WHERE entry_uuid = ?12",
                    params![
                        to_millis(now),
                        draft.session_id.to_string(),
                        draft.tab_lineage_id.to_string(),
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
                        existing.to_string(),
                    ],
                )?;
                transaction.commit()?;
            }
            return Ok(HistoryRecordOutcome::Deduplicated(existing));
        }
    }

    let entry = HistoryEntry {
        id: HistoryEntryId(Uuid::new_v4()),
        command: draft.command.clone(),
        normalized_command: normalized,
        shell_family: draft.shell_family.clone(),
        profile_id: draft.profile_id,
        session_id: Some(draft.session_id),
        tab_lineage_id: Some(draft.tab_lineage_id),
        block_id: Some(draft.block_id),
        source: draft.source,
        cwd: draft.cwd.clone(),
        git_root: draft.git_root.clone(),
        git_branch: draft.git_branch.clone(),
        project_workspace_id: draft.project_workspace_id.clone(),
        session_template_id: draft.session_template_id.clone(),
        workspace_generation: draft.workspace_generation,
        started_at: draft.started_at,
        duration_ms: None,
        exit_code: None,
        signal: None,
        repeated_count: 1,
        first_seen_at: now,
        last_seen_at: now,
        privacy_class: HistoryPrivacyClass::Normal,
    };
    cache.write().push(entry.clone());
    if let Some(connection) = connection {
        let transaction = connection.transaction()?;
        insert_sqlite(&transaction, &entry)?;
        enforce_limits(&transaction, config)?;
        transaction.commit()?;
    }
    Ok(HistoryRecordOutcome::Stored(entry.id))
}

fn insert_sqlite(connection: &Connection, entry: &HistoryEntry) -> Result<(), HistoryError> {
    connection.execute(
        "INSERT INTO history_entry(
             entry_uuid, command, normalized, shell_family, profile_id, session_id, tab_lineage_id, block_id,
             source, cwd, git_root, git_branch, project_workspace_id, session_template_id,
             workspace_generation, started_at_ms, duration_ms, exit_code, signal,
             repeated_count, first_seen_at_ms, last_seen_at_ms, privacy_class
         ) VALUES(
             ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23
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
        ],
    )?;
    Ok(())
}

fn clear_scope_sqlite(
    connection: &mut Connection,
    scope: &HistoryClearScope,
) -> Result<(), HistoryError> {
    let transaction = connection.transaction()?;
    match scope {
        HistoryClearScope::All => {
            transaction.execute("DELETE FROM history_entry", [])?;
        }
        HistoryClearScope::CurrentDirectory(cwd) => {
            transaction.execute(
                "DELETE FROM history_entry WHERE cwd = ?1",
                [cwd.to_string_lossy().into_owned()],
            )?;
        }
        HistoryClearScope::Repository(root) => {
            transaction.execute(
                "DELETE FROM history_entry WHERE git_root = ?1",
                [root.to_string_lossy().into_owned()],
            )?;
        }
        HistoryClearScope::Session(session_id) => {
            transaction.execute(
                "DELETE FROM history_entry WHERE session_id = ?1",
                [session_id.to_string()],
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
                    privacy_class
             FROM history_entry
             WHERE (?1 IS NULL OR cwd = ?1)
               AND (?2 IS NULL OR git_root = ?2)
               AND (?3 IS NULL OR project_workspace_id = ?3)
               AND (?4 IS NULL OR session_template_id = ?4)
               AND (?5 IS NULL OR session_id = ?5)
               AND (?6 IS NULL OR tab_lineage_id = ?6)
               AND (?7 = 0 OR (exit_code IS NOT NULL AND exit_code != 0))
               AND (?8 = 0 OR source = 'typed')
             ORDER BY last_seen_at_ms DESC LIMIT ?9",
        )?;
        let rows = statement.query_map(
            params![
                cwd,
                git_root,
                project_workspace_id,
                session_template_id,
                session_id,
                tab_lineage_id,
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
                    h.first_seen_at_ms, h.last_seen_at_ms, h.privacy_class
             FROM history_fts f JOIN history_entry h ON h.id = f.rowid
             WHERE history_fts MATCH ?1
               AND (?2 IS NULL OR h.cwd = ?2)
               AND (?3 IS NULL OR h.git_root = ?3)
               AND (?4 IS NULL OR h.project_workspace_id = ?4)
               AND (?5 IS NULL OR h.session_template_id = ?5)
               AND (?6 IS NULL OR h.session_id = ?6)
               AND (?7 IS NULL OR h.tab_lineage_id = ?7)
               AND (?8 = 0 OR (h.exit_code IS NOT NULL AND h.exit_code != 0))
               AND (?9 = 0 OR h.source = 'typed')
             ORDER BY bm25(history_fts), h.last_seen_at_ms DESC LIMIT ?10",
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

    fn push(&mut self, entry: HistoryEntry) {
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
        let normalized = query.to_lowercase();
        self.entries
            .iter()
            .rev()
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
    ) -> Option<HistoryEntry> {
        self.entries
            .iter()
            .rev()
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
    value.unix_timestamp_nanos().div_euclid(1_000_000) as i64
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
            block_id: BlockId::new(),
            source: CommandSource::Typed,
            cwd: Some(PathBuf::from("/tmp")),
            git_root: None,
            git_branch: None,
            project_workspace_id: None,
            session_template_id: None,
            workspace_generation: None,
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
        let mut second = draft("dnf update");
        second.session_template_id = Some("ssh:host-b".to_owned());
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
                block_id: Some(value.block_id),
                source: CommandSource::Typed,
                cwd: value.cwd,
                git_root: None,
                git_branch: None,
                project_workspace_id: None,
                session_template_id: None,
                workspace_generation: None,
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
                .best_prefix("git check", Some(current), Some(Path::new("/tmp")), None)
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
            block_id: Some(first_block),
            source: CommandSource::Typed,
            cwd: Some(PathBuf::from("/repo")),
            git_root: Some(PathBuf::from("/repo")),
            git_branch: Some("main".to_owned()),
            project_workspace_id: None,
            session_template_id: None,
            workspace_generation: None,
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
            block_id: second_block,
            source: CommandSource::Rerun,
            cwd: Some(PathBuf::from("/repo")),
            git_root: Some(PathBuf::from("/repo")),
            git_branch: Some("feature".to_owned()),
            project_workspace_id: None,
            session_template_id: None,
            workspace_generation: None,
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
}
