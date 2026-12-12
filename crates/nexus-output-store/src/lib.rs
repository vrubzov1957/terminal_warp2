//! Durable styled terminal output with on-demand paging.
//!
//! `nexus-history` owns command history. This crate owns the much larger, immutable body of a
//! command's output. The design is deliberately split in two paths:
//!
//! - **Writer**: the terminal model hands over rows as they leave the visible grid. Rows are
//!   buffered, encoded once, and committed in 256-line chunks. The writer thread owns the only
//!   SQLite write connection, so a slow disk never blocks GPUI or the PTY parser.
//! - **Reader**: the timeline asks for the chunk that contains a visible absolute line. The page
//!   cache answers immediately when the chunk is resident, otherwise the request is queued and the
//!   renderer paints a placeholder. A missing/corrupt chunk is remembered so a failed read is not
//!   retried every frame.
//!
//! The store is fail-open: if the database cannot be opened, `is_enabled()` stays false and all
//! calls are cheap no-ops. The application then keeps the previous in-memory behavior.

mod codec;

pub use codec::{
    CHUNK_LINES, CodecError, ENCODING, LEGACY_ENCODING_V1, decode, decode_legacy_v1, encode,
};

use nexus_domain::{BlockId, StyledLine};
use parking_lot::{Mutex, RwLock};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tracing::{debug, warn};

/// Default disk quota for stored output. Chunks are pruned oldest-first once the quota is passed.
pub const DEFAULT_QUOTA_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Default number of retained blocks.
pub const DEFAULT_MAX_BLOCKS: usize = 10_000;
/// Default in-process page cache budget.
pub const DEFAULT_CACHE_BYTES: usize = 32 * 1024 * 1024;

const WRITER_QUEUE: usize = 1024;
const READER_QUEUE: usize = 512;
const SCHEMA_VERSION: i64 = 1;
const SCHEMA: &str = r"
PRAGMA journal_mode=WAL;
PRAGMA synchronous=NORMAL;
PRAGMA foreign_keys=ON;
PRAGMA busy_timeout=2000;
PRAGMA temp_store=MEMORY;
PRAGMA cache_size=-8192;
PRAGMA mmap_size=0;

CREATE TABLE IF NOT EXISTS output_block (
    block_id         TEXT PRIMARY KEY,
    session_id       TEXT NOT NULL DEFAULT '',
    pane_id          TEXT NOT NULL DEFAULT '',
    command          TEXT NOT NULL DEFAULT '',
    cwd              TEXT,
    status           TEXT NOT NULL DEFAULT 'running',
    total_lines      INTEGER NOT NULL DEFAULT 0,
    stored_lines     INTEGER NOT NULL DEFAULT 0,
    stored_from_line INTEGER NOT NULL DEFAULT 0,
    truncated_before INTEGER NOT NULL DEFAULT 0,
    created_at_ms    INTEGER NOT NULL DEFAULT 0,
    completed_at_ms  INTEGER
);

CREATE TABLE IF NOT EXISTS output_chunk (
    block_id     TEXT NOT NULL,
    chunk_index  INTEGER NOT NULL,
    start_line   INTEGER NOT NULL,
    line_count   INTEGER NOT NULL,
    columns      INTEGER NOT NULL,
    encoding     TEXT NOT NULL,
    payload      BLOB NOT NULL,
    payload_crc  INTEGER NOT NULL,
    PRIMARY KEY (block_id, chunk_index),
    FOREIGN KEY (block_id) REFERENCES output_block(block_id) ON DELETE CASCADE
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS output_chunk_start ON output_chunk(block_id, start_line);
CREATE INDEX IF NOT EXISTS output_block_created ON output_block(created_at_ms);
";

#[derive(Clone, Debug)]
pub struct OutputStoreConfig {
    pub database_path: Option<PathBuf>,
    pub quota_bytes: u64,
    pub max_blocks: usize,
    pub cache_bytes: usize,
}

impl Default for OutputStoreConfig {
    fn default() -> Self {
        Self {
            database_path: default_database_path(),
            quota_bytes: DEFAULT_QUOTA_BYTES,
            max_blocks: DEFAULT_MAX_BLOCKS,
            cache_bytes: DEFAULT_CACHE_BYTES,
        }
    }
}

impl OutputStoreConfig {
    /// Explicit path for tests and embedders.
    #[must_use]
    pub fn at_path(path: impl Into<PathBuf>) -> Self {
        Self {
            database_path: Some(path.into()),
            ..Self::default()
        }
    }
}

/// Metadata copied from the semantic block record when the block is frozen.
#[derive(Clone, Debug, Default)]
pub struct StoredBlockMeta {
    pub block_id: BlockId,
    pub session_id: String,
    pub pane_id: String,
    pub command: String,
    pub cwd: Option<String>,
    pub status: String,
    pub created_at_ms: i64,
    pub completed_at_ms: Option<i64>,
    pub exit_code: Option<i32>,
}

#[derive(Clone, Debug, Default)]
pub struct StoreStatus {
    pub enabled: bool,
    pub database_path: Option<PathBuf>,
    pub database_bytes: u64,
    pub stored_blocks: usize,
    pub stored_lines: usize,
    pub cache_bytes: usize,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub pending_writes: usize,
    pub last_error: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ChunkInfo {
    pub index: i64,
    pub start_line: usize,
    pub line_count: usize,
}

/// Small, immutable directory of the chunks that belong to one block.
#[derive(Clone, Debug, Default)]
pub struct BlockLayout {
    pub block_id: Option<BlockId>,
    pub stored_from_line: usize,
    pub total_lines: usize,
    pub chunks: Vec<ChunkInfo>,
}

impl BlockLayout {
    #[must_use]
    pub fn chunk_for(&self, absolute_line: usize) -> Option<&ChunkInfo> {
        let index = self
            .chunks
            .partition_point(|chunk| chunk.start_line <= absolute_line)
            .checked_sub(1)?;
        let chunk = self.chunks.get(index)?;
        (absolute_line < chunk.start_line.saturating_add(chunk.line_count)).then_some(chunk)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChunkState {
    Loading,
    Missing,
}

struct ChunkCache {
    entries: HashMap<(BlockId, i64), Arc<Vec<Arc<StyledLine>>>>,
    order: VecDeque<(BlockId, i64)>,
    bytes: usize,
    max_bytes: usize,
    pending: HashSet<(BlockId, i64)>,
    missing: HashSet<(BlockId, i64)>,
    hits: u64,
    misses: u64,
}

impl ChunkCache {
    fn new(max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            max_bytes: max_bytes.max(64 * 1024),
            pending: HashSet::new(),
            missing: HashSet::new(),
            hits: 0,
            misses: 0,
        }
    }

    fn get(&mut self, key: &(BlockId, i64)) -> Option<Arc<Vec<Arc<StyledLine>>>> {
        if let Some(lines) = self.entries.get(key) {
            self.hits = self.hits.saturating_add(1);
            return Some(Arc::clone(lines));
        }
        self.misses = self.misses.saturating_add(1);
        None
    }

    fn insert(&mut self, key: (BlockId, i64), lines: Vec<StyledLine>) {
        if let Some(removed) = self.entries.remove(&key) {
            let removed_bytes = removed
                .iter()
                .map(|line| line.plain_text_len().saturating_add(96))
                .sum::<usize>();
            self.bytes = self.bytes.saturating_sub(removed_bytes);
        }
        let estimated = lines
            .iter()
            .map(|line| line.plain_text_len().saturating_add(96))
            .sum::<usize>();
        let lines = Arc::new(lines.into_iter().map(Arc::new).collect::<Vec<_>>());
        self.bytes = self.bytes.saturating_add(estimated);
        self.pending.remove(&key);
        self.missing.remove(&key);
        self.entries.insert(key, Arc::clone(&lines));
        self.order.push_back(key);
        while self.bytes > self.max_bytes {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(removed) = self.entries.remove(&oldest) {
                let removed_bytes = removed
                    .iter()
                    .map(|line| line.plain_text_len().saturating_add(96))
                    .sum::<usize>();
                self.bytes = self.bytes.saturating_sub(removed_bytes);
            }
        }
    }

    fn mark_missing(&mut self, key: (BlockId, i64)) {
        self.pending.remove(&key);
        self.missing.insert(key);
    }
}

struct Shared {
    writer_tx: flume::Sender<WriteCommand>,
    reader_tx: flume::Sender<ReadCommand>,
    layouts: RwLock<HashMap<BlockId, Arc<BlockLayout>>>,
    layout_pending: Mutex<HashSet<BlockId>>,
    cache: Mutex<ChunkCache>,
    status: RwLock<StoreStatus>,
    updates: AtomicU64,
}

impl Shared {
    fn bump(&self) {
        self.updates.fetch_add(1, Ordering::AcqRel);
    }

    fn note_error(&self, error: impl std::fmt::Display) {
        let message = error.to_string();
        warn!(%message, "output store operation failed");
        self.status.write().last_error = Some(message);
    }

    fn publish_layout(&self, layout: BlockLayout) {
        if let Some(block_id) = layout.block_id {
            self.layouts.write().insert(block_id, Arc::new(layout));
            self.bump();
        }
    }
}

/// Public handle. Cloning the `Arc` is cheap; the SQLite connection stays on its own thread.
#[derive(Clone)]
pub struct OutputStore {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for OutputStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OutputStore")
            .field("enabled", &self.is_enabled())
            .finish_non_exhaustive()
    }
}

impl OutputStore {
    #[must_use]
    pub fn open(config: OutputStoreConfig) -> Arc<Self> {
        let (writer_tx, writer_rx) = flume::bounded(WRITER_QUEUE);
        let (reader_tx, reader_rx) = flume::bounded(READER_QUEUE);
        let status = StoreStatus {
            enabled: config.database_path.is_some(),
            database_path: config.database_path.clone(),
            ..StoreStatus::default()
        };
        let shared = Arc::new(Shared {
            writer_tx,
            reader_tx,
            layouts: RwLock::new(HashMap::new()),
            layout_pending: Mutex::new(HashSet::new()),
            cache: Mutex::new(ChunkCache::new(config.cache_bytes)),
            status: RwLock::new(status),
            updates: AtomicU64::new(0),
        });
        let Some(path) = config.database_path else {
            return Arc::new(Self { shared });
        };
        if let Some(error) = prepare_path(&path).err() {
            shared.status.write().last_error = Some(error.to_string());
            shared.status.write().enabled = false;
            return Arc::new(Self { shared });
        }
        // Version-1 chunks used to disable the whole store, which silently sent every completed
        // block back to full in-memory retention: seven panes with a 128 MiB frozen-output budget
        // each grew the app to ~1.6 GB while the archive sat unused. Migrate in place instead;
        // the operation is transactional, so the GUI and the daemon can race on startup.
        if legacy_encoding_hint(&path).is_some() {
            match migrate_legacy_encoding(&path) {
                Ok(migrated) => warn!(
                    migrated,
                    path = %path.display(),
                    "migrated legacy output-store chunks to the current color encoding"
                ),
                Err(error) => {
                    shared.status.write().last_error =
                        Some(format!("legacy output-store migration failed: {error}"));
                    shared.status.write().enabled = false;
                    return Arc::new(Self { shared });
                }
            }
        }
        let quota = config.quota_bytes;
        let max_blocks = config.max_blocks.max(1);
        let writer_shared = Arc::clone(&shared);
        let writer_path = path.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("nexus-output-writer".to_owned())
            .spawn(move || writer_loop(writer_shared, writer_rx, writer_path, quota, max_blocks))
        {
            shared.status.write().last_error = Some(error.to_string());
            shared.status.write().enabled = false;
            return Arc::new(Self { shared });
        }
        let reader_shared = Arc::clone(&shared);
        let reader_path = path;
        if let Err(error) = std::thread::Builder::new()
            .name("nexus-output-reader".to_owned())
            .spawn(move || reader_loop(reader_shared, reader_rx, reader_path))
        {
            shared.status.write().last_error = Some(error.to_string());
            shared.status.write().enabled = false;
        }
        Arc::new(Self { shared })
    }

    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.shared.status.read().enabled
    }

    #[must_use]
    pub fn status(&self) -> StoreStatus {
        let mut status = self.shared.status.read().clone();
        let cache = self.shared.cache.lock();
        status.cache_bytes = cache.bytes;
        status.cache_hits = cache.hits;
        status.cache_misses = cache.misses;
        drop(cache);
        if let Some(path) = &status.database_path {
            status.database_bytes = std::fs::metadata(path).map_or(0, |metadata| metadata.len());
        }
        status
    }

    /// Queue rows for one block. `start_line` is logical and zero-based; rows may be delivered in
    /// several calls and are then merged into the same chunk buffer.
    pub fn append_rows(
        &self,
        block_id: BlockId,
        start_line: usize,
        columns: u16,
        lines: Vec<StyledLine>,
    ) {
        if lines.is_empty() || !self.is_enabled() {
            return;
        }
        // Backpressure, not data loss: the writer thread is the only SQLite writer and a bounded
        // queue that silently drops rows is exactly the history loss this store exists to fix.
        let _ = self.shared.writer_tx.send(WriteCommand::Append {
            block_id,
            start_line,
            columns,
            lines,
        });
        self.refresh_pending();
    }

    pub fn finish_block(
        &self,
        meta: StoredBlockMeta,
        total_lines: usize,
        columns: u16,
        truncated_before: bool,
    ) {
        if !self.is_enabled() {
            return;
        }
        let _ = self.shared.writer_tx.send(WriteCommand::Finish {
            meta,
            total_lines,
            columns,
            truncated_before,
        });
        self.refresh_pending();
    }

    /// Blocking import used by the one-time archive migration. Returns `false` when the store is
    /// disabled, the writer is gone, or SQLite rejected the data; the caller then keeps the
    /// in-memory/JJSON copy instead of claiming durable output that does not exist.
    #[must_use]
    pub fn import_block_sync(
        &self,
        meta: StoredBlockMeta,
        start_line: usize,
        lines: Vec<StyledLine>,
        total_lines: usize,
        columns: u16,
        truncated_before: bool,
    ) -> bool {
        if !self.is_enabled() {
            return false;
        }
        let (reply_tx, reply_rx) = flume::bounded(1);
        if self
            .shared
            .writer_tx
            .send(WriteCommand::Import {
                meta,
                start_line,
                lines,
                total_lines,
                columns,
                truncated_before,
                reply: reply_tx,
            })
            .is_err()
        {
            return false;
        }
        reply_rx
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or(false)
    }

    /// Flush pending chunks and wait for the writer to commit. Used on orderly shutdown.
    #[must_use]
    pub fn flush_sync(&self) -> bool {
        if !self.is_enabled() {
            return true;
        }
        let (reply_tx, reply_rx) = flume::bounded(1);
        if self
            .shared
            .writer_tx
            .send(WriteCommand::Flush { reply: reply_tx })
            .is_err()
        {
            return false;
        }
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or(false)
    }

    pub fn delete_block(&self, block_id: BlockId) {
        if self.is_enabled() {
            let _ = self
                .shared
                .writer_tx
                .try_send(WriteCommand::DeleteBlock { block_id });
        }
    }

    #[must_use]
    pub fn layout(&self, block_id: BlockId) -> Option<Arc<BlockLayout>> {
        self.shared.layouts.read().get(&block_id).cloned()
    }

    /// Ask the reader to load the chunk directory for a block. Safe to call from a render pass:
    /// it only enqueues work and never waits.
    pub fn ensure_layout(&self, block_id: BlockId) {
        if !self.is_enabled() {
            return;
        }
        if self.shared.layouts.read().contains_key(&block_id) {
            return;
        }
        let mut pending = self.shared.layout_pending.lock();
        if !pending.insert(block_id) {
            return;
        }
        if self
            .shared
            .reader_tx
            .try_send(ReadCommand::Layout { block_id })
            .is_err()
        {
            pending.remove(&block_id);
        }
    }

    /// Return a stored line if it is already resident, otherwise queue the containing chunk and
    /// return `None`. The caller paints a placeholder for the current frame.
    #[must_use]
    pub fn line(&self, block_id: BlockId, absolute_line: usize) -> Option<Arc<StyledLine>> {
        if !self.is_enabled() {
            return None;
        }
        let Some(layout) = self.layout(block_id) else {
            self.ensure_layout(block_id);
            return None;
        };
        let chunk = layout.chunk_for(absolute_line)?;
        let offset = absolute_line.saturating_sub(chunk.start_line);
        let key = (block_id, chunk.index);
        let mut cache = self.shared.cache.lock();
        if let Some(lines) = cache.get(&key) {
            return lines.get(offset).cloned();
        }
        if cache.missing.contains(&key) {
            return None;
        }
        if cache.pending.insert(key)
            && self
                .shared
                .reader_tx
                .try_send(ReadCommand::Chunk {
                    block_id,
                    chunk_index: chunk.index,
                })
                .is_err()
        {
            cache.pending.remove(&key);
        }
        None
    }

    /// Whether a chunk is queued, known missing, or ready. Used by tests and diagnostics.
    #[must_use]
    pub fn chunk_state(&self, block_id: BlockId, absolute_line: usize) -> Option<ChunkState> {
        let layout = self.layout(block_id)?;
        let chunk = layout.chunk_for(absolute_line)?;
        let key = (block_id, chunk.index);
        let cache = self.shared.cache.lock();
        if cache.entries.contains_key(&key) {
            return None;
        }
        if cache.missing.contains(&key) {
            return Some(ChunkState::Missing);
        }
        Some(ChunkState::Loading)
    }

    /// Number of completed reader/writer events since the last call. The workspace polls this to
    /// repaint placeholder rows exactly once when new chunks land.
    #[must_use]
    pub fn take_updates(&self) -> u64 {
        self.shared.updates.swap(0, Ordering::AcqRel)
    }

    fn refresh_pending(&self) {
        self.shared.status.write().pending_writes = self.shared.writer_tx.len();
    }
}

impl Drop for OutputStore {
    fn drop(&mut self) {
        if Arc::strong_count(&self.shared) == 1 {
            let _ = self.shared.writer_tx.send(WriteCommand::Flush {
                reply: flume::bounded(1).0,
            });
            let _ = self.shared.writer_tx.send(WriteCommand::Shutdown);
            let _ = self.shared.reader_tx.send(ReadCommand::Shutdown);
        }
    }
}

enum WriteCommand {
    Append {
        block_id: BlockId,
        start_line: usize,
        columns: u16,
        lines: Vec<StyledLine>,
    },
    Finish {
        meta: StoredBlockMeta,
        total_lines: usize,
        columns: u16,
        truncated_before: bool,
    },
    Import {
        meta: StoredBlockMeta,
        start_line: usize,
        lines: Vec<StyledLine>,
        total_lines: usize,
        columns: u16,
        truncated_before: bool,
        reply: flume::Sender<bool>,
    },
    DeleteBlock {
        block_id: BlockId,
    },
    Flush {
        reply: flume::Sender<bool>,
    },
    Shutdown,
}

enum ReadCommand {
    Layout { block_id: BlockId },
    Chunk { block_id: BlockId, chunk_index: i64 },
    Shutdown,
}

struct PendingBlock {
    buffer: Vec<StyledLine>,
    start_line: usize,
    columns: u16,
    next_index: i64,
    stored_lines: usize,
    stored_from_line: usize,
}

impl PendingBlock {
    fn new(columns: u16) -> Self {
        Self {
            buffer: Vec::new(),
            start_line: 0,
            columns,
            next_index: 0,
            stored_lines: 0,
            stored_from_line: usize::MAX,
        }
    }
}

/// Refuse a store written by the version-1 codec instead of silently reading half its rows.
///
/// This is the only place the old encoding is detected at runtime. The fix is the one-off
/// `scripts/migrate-terminal-colors` tool, not an in-app upgrade path.
/// Rewrite every version-1 chunk with the current color encoding.
///
/// Chunks that cannot be decoded or re-encoded are dropped: keeping them would make the next
/// startup migrate again, and a chunk the current decoder cannot read is not history the timeline
/// can show anyway. Returns how many chunks were rewritten.
fn migrate_legacy_encoding(path: &Path) -> rusqlite::Result<usize> {
    let mut connection = Connection::open(path)?;
    let transaction =
        connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    // `output_chunk` is a WITHOUT ROWID table keyed by (block_id, chunk_index).
    let rows = {
        let mut statement = transaction.prepare(
            "SELECT block_id, chunk_index, payload, payload_crc FROM output_chunk WHERE encoding = ?1",
        )?;
        statement
            .query_map([LEGACY_ENCODING_V1], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, u32>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut migrated = 0usize;
    for (block_id, chunk_index, payload, crc) in rows {
        let Ok(lines) = decode_legacy_v1(&payload, crc) else {
            warn!(%block_id, chunk_index, "dropping an output chunk the legacy decoder cannot read");
            transaction.execute(
                "DELETE FROM output_chunk WHERE block_id = ?1 AND chunk_index = ?2",
                rusqlite::params![block_id, chunk_index],
            )?;
            continue;
        };
        let Ok((payload, crc)) = encode(&lines) else {
            warn!(%block_id, chunk_index, "dropping an output chunk the current encoder cannot write");
            transaction.execute(
                "DELETE FROM output_chunk WHERE block_id = ?1 AND chunk_index = ?2",
                rusqlite::params![block_id, chunk_index],
            )?;
            continue;
        };
        transaction.execute(
            "UPDATE output_chunk SET encoding = ?3, payload = ?4, payload_crc = ?5
             WHERE block_id = ?1 AND chunk_index = ?2",
            rusqlite::params![block_id, chunk_index, ENCODING, payload, i64::from(crc)],
        )?;
        migrated = migrated.saturating_add(1);
    }
    transaction.commit()?;
    Ok(migrated)
}

fn legacy_encoding_hint(path: &Path) -> Option<String> {
    if !path.exists() {
        return None;
    }
    let connection = Connection::open(path).ok()?;
    let legacy: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM output_chunk WHERE encoding = ?1",
            [LEGACY_ENCODING_V1],
            |row| row.get(0),
        )
        .optional()
        .ok()??;
    (legacy > 0).then(|| {
        format!(
            "output store {} uses the old color encoding ({LEGACY_ENCODING_V1}); run scripts/migrate-terminal-colors before opening the app",
            path.display()
        )
    })
}

fn open_connection(path: &Path) -> rusqlite::Result<Connection> {
    let connection = Connection::open(path)?;
    connection.execute_batch(SCHEMA)?;
    connection.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(connection)
}

#[allow(clippy::needless_pass_by_value)]
fn writer_loop(
    shared: Arc<Shared>,
    rx: flume::Receiver<WriteCommand>,
    path: PathBuf,
    quota_bytes: u64,
    max_blocks: usize,
) {
    let mut connection = match open_connection(&path) {
        Ok(connection) => connection,
        Err(error) => {
            shared.note_error(format!("open {}: {error}", path.display()));
            shared.status.write().enabled = false;
            while let Ok(command) = rx.recv() {
                if let WriteCommand::Import { reply, .. } = &command {
                    let _ = reply.send(false);
                }
                if matches!(&command, WriteCommand::Shutdown) {
                    break;
                }
            }
            return;
        }
    };
    // A block that was running when the previous process stopped can never resume writing here;
    // its rows are still readable and the UI can page them, but it must not claim to be live.
    let _ = connection.execute(
        "UPDATE output_block SET status = 'interrupted' WHERE status = 'running'",
        [],
    );
    if let Err(error) = secure_file(&path) {
        debug!(%error, "could not tighten output database permissions");
    }
    let mut pending: HashMap<BlockId, PendingBlock> = HashMap::new();
    while let Ok(command) = rx.recv() {
        match command {
            WriteCommand::Append {
                block_id,
                start_line,
                columns,
                lines,
            } => {
                let entry = pending
                    .entry(block_id)
                    .or_insert_with(|| PendingBlock::new(columns));
                let written_end = entry.start_line.saturating_add(entry.buffer.len());
                let mut start_line = start_line;
                let mut lines = lines;
                if start_line < written_end {
                    // A completion freeze may re-send rows the live capture already stored.
                    // Skip the overlap instead of writing a second chunk at the same logical
                    // offset, which would make the page directory ambiguous.
                    let skip = written_end.saturating_sub(start_line);
                    if skip >= lines.len() {
                        continue;
                    }
                    lines.drain(..skip);
                    start_line = written_end;
                }
                if entry.columns != columns || start_line != written_end {
                    if let Err(error) = flush_pending(&mut connection, &shared, block_id, entry) {
                        shared.note_error(error);
                    }
                    entry.start_line = start_line;
                    entry.columns = columns;
                }
                entry.buffer.extend(lines);
                if let Err(error) = flush_full_chunks(&mut connection, &shared, block_id, entry) {
                    shared.note_error(error);
                }
            }
            WriteCommand::Finish {
                meta,
                total_lines,
                columns,
                truncated_before,
            } => {
                if let Some(mut entry) = pending.remove(&meta.block_id)
                    && let Err(error) =
                        flush_pending(&mut connection, &shared, meta.block_id, &mut entry)
                {
                    shared.note_error(error);
                }
                if let Err(error) = finish_block(
                    &mut connection,
                    &shared,
                    &meta,
                    total_lines,
                    columns,
                    truncated_before,
                ) {
                    shared.note_error(error);
                }
                if let Err(error) = prune(&mut connection, &shared, quota_bytes, max_blocks) {
                    shared.note_error(error);
                }
                refresh_status(&connection, &shared);
            }
            WriteCommand::Import {
                meta,
                start_line,
                lines,
                total_lines,
                columns,
                truncated_before,
                reply,
            } => {
                let result = import_block(
                    &mut connection,
                    &shared,
                    &meta,
                    start_line,
                    lines,
                    total_lines,
                    columns,
                    truncated_before,
                );
                match result {
                    Ok(()) => {
                        let _ = prune(&mut connection, &shared, quota_bytes, max_blocks);
                        let _ = reply.send(true);
                    }
                    Err(error) => {
                        shared.note_error(error);
                        let _ = reply.send(false);
                    }
                }
                refresh_status(&connection, &shared);
            }
            WriteCommand::DeleteBlock { block_id } => {
                pending.remove(&block_id);
                let _ = connection.execute(
                    "DELETE FROM output_block WHERE block_id = ?1",
                    params![block_id.to_string()],
                );
                shared.layouts.write().remove(&block_id);
                shared.bump();
            }
            WriteCommand::Flush { reply } => {
                let mut ok = true;
                for (block_id, entry) in &mut pending {
                    if let Err(error) = flush_pending(&mut connection, &shared, *block_id, entry) {
                        shared.note_error(error);
                        ok = false;
                    }
                }
                refresh_status(&connection, &shared);
                let _ = reply.send(ok);
            }
            WriteCommand::Shutdown => {
                for (block_id, entry) in &mut pending {
                    if let Err(error) = flush_pending(&mut connection, &shared, *block_id, entry) {
                        shared.note_error(error);
                    }
                }
                break;
            }
        }
    }
    let _ = connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
}

fn finish_block(
    connection: &mut Connection,
    shared: &Shared,
    meta: &StoredBlockMeta,
    total_lines: usize,
    columns: u16,
    truncated_before: bool,
) -> rusqlite::Result<()> {
    let block_id = meta.block_id.to_string();
    connection.execute(
        "INSERT OR IGNORE INTO output_block(block_id, created_at_ms) VALUES(?1, ?2)",
        params![block_id, meta.created_at_ms],
    )?;
    let (stored_lines, stored_from) = connection
        .query_row(
            "SELECT stored_lines, stored_from_line FROM output_block WHERE block_id = ?1",
            params![block_id],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()?
        .unwrap_or((0, 0));
    let stored_from = usize::try_from(stored_from.max(0)).unwrap_or(0);
    let stored_lines = usize::try_from(stored_lines.max(0)).unwrap_or(0);
    let _ = columns;
    connection.execute(
        "UPDATE output_block SET session_id=?2, pane_id=?3, command=?4, cwd=?5, status=?6,
             total_lines=?7, stored_lines=?8, stored_from_line=?9, truncated_before=?10,
             created_at_ms=CASE WHEN created_at_ms = 0 THEN ?11 ELSE created_at_ms END,
             completed_at_ms=?12
         WHERE block_id=?1",
        params![
            block_id,
            &meta.session_id,
            &meta.pane_id,
            &meta.command,
            &meta.cwd,
            if meta.status.is_empty() {
                "completed"
            } else {
                &meta.status
            },
            i64::try_from(total_lines).unwrap_or(i64::MAX),
            i64::try_from(stored_lines).unwrap_or(i64::MAX),
            i64::try_from(stored_from).unwrap_or(i64::MAX),
            i64::from(truncated_before),
            meta.created_at_ms,
            meta.completed_at_ms.unwrap_or_else(now_ms),
        ],
    )?;
    let layout = load_layout(connection, meta.block_id)?;
    shared.publish_layout(layout);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn import_block(
    connection: &mut Connection,
    shared: &Shared,
    meta: &StoredBlockMeta,
    start_line: usize,
    lines: Vec<StyledLine>,
    total_lines: usize,
    columns: u16,
    truncated_before: bool,
) -> rusqlite::Result<()> {
    let block_id = meta.block_id.to_string();
    connection.execute(
        "INSERT OR REPLACE INTO output_block(block_id, session_id, pane_id, command, cwd, status,
             total_lines, stored_lines, stored_from_line, truncated_before, created_at_ms, completed_at_ms)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?9, ?10, ?11)",
        params![
            block_id,
            &meta.session_id,
            &meta.pane_id,
            &meta.command,
            &meta.cwd,
            if meta.status.is_empty() { "completed" } else { &meta.status },
            i64::try_from(total_lines).unwrap_or(i64::MAX),
            i64::try_from(start_line).unwrap_or(i64::MAX),
            i64::from(truncated_before),
            meta.created_at_ms,
            meta.completed_at_ms.unwrap_or_else(now_ms),
        ],
    )?;
    connection.execute(
        "DELETE FROM output_chunk WHERE block_id = ?1",
        params![block_id],
    )?;
    let mut entry = PendingBlock::new(columns);
    entry.start_line = start_line;
    entry.buffer = lines;
    flush_pending(connection, shared, meta.block_id, &mut entry)?;
    connection.execute(
        "UPDATE output_block SET stored_lines=?2, stored_from_line=?3 WHERE block_id=?1",
        params![
            block_id,
            i64::try_from(entry.stored_lines).unwrap_or(i64::MAX),
            i64::try_from(entry.stored_from_line.min(start_line)).unwrap_or(i64::MAX),
        ],
    )?;
    let layout = load_layout(connection, meta.block_id)?;
    shared.publish_layout(layout);
    Ok(())
}

fn flush_full_chunks(
    connection: &mut Connection,
    shared: &Shared,
    block_id: BlockId,
    pending: &mut PendingBlock,
) -> rusqlite::Result<()> {
    while pending.buffer.len() >= CHUNK_LINES {
        let lines = pending.buffer.drain(..CHUNK_LINES).collect::<Vec<_>>();
        write_chunk(connection, shared, block_id, pending, &lines)?;
    }
    Ok(())
}

fn flush_pending(
    connection: &mut Connection,
    shared: &Shared,
    block_id: BlockId,
    pending: &mut PendingBlock,
) -> rusqlite::Result<()> {
    while !pending.buffer.is_empty() {
        let count = pending.buffer.len().min(CHUNK_LINES);
        let lines = pending.buffer.drain(..count).collect::<Vec<_>>();
        write_chunk(connection, shared, block_id, pending, &lines)?;
    }
    shared.bump();
    Ok(())
}

fn write_chunk(
    connection: &mut Connection,
    shared: &Shared,
    block_id: BlockId,
    pending: &mut PendingBlock,
    lines: &[StyledLine],
) -> rusqlite::Result<()> {
    let (payload, crc) = match codec::encode(lines) {
        Ok(encoded) => encoded,
        Err(error) => {
            warn!(%error, "could not encode an output chunk");
            return Ok(());
        }
    };
    let start_line = pending.start_line;
    let line_count = lines.len();
    let chunk_index = pending.next_index;
    connection.execute(
        "INSERT OR IGNORE INTO output_block(block_id, created_at_ms) VALUES(?1, ?2)",
        params![block_id.to_string(), now_ms()],
    )?;
    connection.execute(
        "INSERT OR REPLACE INTO output_chunk(block_id, chunk_index, start_line, line_count,
             columns, encoding, payload, payload_crc)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            block_id.to_string(),
            chunk_index,
            i64::try_from(start_line).unwrap_or(i64::MAX),
            i64::try_from(line_count).unwrap_or(i64::MAX),
            i64::from(pending.columns),
            ENCODING,
            payload,
            i64::from(crc),
        ],
    )?;
    connection.execute(
        // `stored_lines = 0` is the real "first chunk" test: a block whose first chunk starts at
        // line 0 and one whose first chunk starts at 55 000 must both keep that start, and the old
        // `stored_from_line = 0` test treated a real 0 start as unset.
        "UPDATE output_block SET stored_lines = stored_lines + ?2,
             stored_from_line = CASE WHEN stored_lines = 0 THEN ?3 ELSE MIN(stored_from_line, ?3) END
         WHERE block_id = ?1",
        params![
            block_id.to_string(),
            i64::try_from(line_count).unwrap_or(i64::MAX),
            i64::try_from(start_line).unwrap_or(i64::MAX),
        ],
    )?;
    pending.start_line = start_line.saturating_add(line_count);
    pending.next_index = pending.next_index.saturating_add(1);
    pending.stored_lines = pending
        .stored_lines
        .max(start_line.saturating_add(line_count));
    pending.stored_from_line = pending.stored_from_line.min(start_line);
    // Publish the committed chunk before the block finishes. A running command renders from the
    // live grid tail plus this directory; without an incremental layout the rows that already
    // scrolled into SQLite stay invisible until completion ("581 retained lines are not
    // materialized"). The writer owns this map update; the UI only reads the Arc.
    publish_chunk_layout(shared, block_id, chunk_index, start_line, line_count);
    Ok(())
}

/// Add one committed chunk to the resident page directory.
///
/// One Arc clone-on-write per 256-line chunk (not per row): the UI reads the directory without
/// touching SQLite, and a running block can page rows that have already left the grid.
fn publish_chunk_layout(
    shared: &Shared,
    block_id: BlockId,
    chunk_index: i64,
    start_line: usize,
    line_count: usize,
) {
    let mut layouts = shared.layouts.write();
    let mut layout = layouts.get(&block_id).map_or_else(
        || BlockLayout {
            block_id: Some(block_id),
            ..BlockLayout::default()
        },
        |layout| layout.as_ref().clone(),
    );
    layout.block_id = Some(block_id);
    layout.stored_from_line = if layout.chunks.is_empty() {
        start_line
    } else {
        layout.stored_from_line.min(start_line)
    };
    layout.total_lines = layout
        .total_lines
        .max(start_line.saturating_add(line_count));
    layout.chunks.retain(|chunk| chunk.index != chunk_index);
    layout.chunks.push(ChunkInfo {
        index: chunk_index,
        start_line,
        line_count,
    });
    layout
        .chunks
        .sort_by_key(|chunk| (chunk.start_line, chunk.index));
    layouts.insert(block_id, Arc::new(layout));
}

fn load_layout(connection: &Connection, block_id: BlockId) -> rusqlite::Result<BlockLayout> {
    let header = connection
        .query_row(
            "SELECT stored_from_line, total_lines FROM output_block WHERE block_id = ?1",
            params![block_id.to_string()],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()?;
    let (stored_from_line, total_lines) = header.unwrap_or((0, 0));
    let mut statement = connection.prepare(
        "SELECT chunk_index, start_line, line_count FROM output_chunk
         WHERE block_id = ?1 ORDER BY start_line, chunk_index",
    )?;
    let chunks = statement
        .query_map(params![block_id.to_string()], |row| {
            Ok(ChunkInfo {
                index: row.get(0)?,
                start_line: usize::try_from(row.get::<_, i64>(1)?.max(0)).unwrap_or(0),
                line_count: usize::try_from(row.get::<_, i64>(2)?.max(0)).unwrap_or(0),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(BlockLayout {
        block_id: Some(block_id),
        stored_from_line: usize::try_from(stored_from_line.max(0)).unwrap_or(0),
        total_lines: usize::try_from(total_lines.max(0)).unwrap_or(0),
        chunks,
    })
}

fn prune(
    connection: &mut Connection,
    shared: &Shared,
    quota_bytes: u64,
    max_blocks: usize,
) -> rusqlite::Result<()> {
    let bytes: i64 = connection.query_row(
        "SELECT COALESCE(SUM(length(payload)), 0) FROM output_chunk",
        [],
        |row| row.get(0),
    )?;
    let blocks: i64 =
        connection.query_row("SELECT COUNT(*) FROM output_block", [], |row| row.get(0))?;
    let over_quota = u64::try_from(bytes).unwrap_or(0) > quota_bytes;
    let over_blocks = usize::try_from(blocks).unwrap_or(0) > max_blocks;
    if !over_quota && !over_blocks {
        return Ok(());
    }
    let remove_count = if over_quota {
        (usize::try_from(blocks).unwrap_or(0) / 10).max(1)
    } else {
        usize::try_from(blocks)
            .unwrap_or(0)
            .saturating_sub(max_blocks)
            .max(1)
    };
    let mut statement =
        connection.prepare("SELECT block_id FROM output_block ORDER BY created_at_ms LIMIT ?1")?;
    let ids = statement
        .query_map(
            params![i64::try_from(remove_count).unwrap_or(i64::MAX)],
            |row| row.get::<_, String>(0),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);
    for id in ids {
        connection.execute("DELETE FROM output_block WHERE block_id = ?1", params![id])?;
        if let Ok(uuid) = uuid::Uuid::parse_str(&id) {
            shared.layouts.write().remove(&BlockId(uuid));
        }
    }
    shared.bump();
    Ok(())
}

fn refresh_status(connection: &Connection, shared: &Shared) {
    let blocks: i64 = connection
        .query_row("SELECT COUNT(*) FROM output_block", [], |row| row.get(0))
        .unwrap_or(0);
    let lines: i64 = connection
        .query_row(
            "SELECT COALESCE(SUM(stored_lines), 0) FROM output_block",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let mut status = shared.status.write();
    status.stored_blocks = usize::try_from(blocks.max(0)).unwrap_or(0);
    status.stored_lines = usize::try_from(lines.max(0)).unwrap_or(0);
    status.pending_writes = 0;
}

#[allow(clippy::needless_pass_by_value)]
fn reader_loop(shared: Arc<Shared>, rx: flume::Receiver<ReadCommand>, path: PathBuf) {
    let connection = match Connection::open(&path) {
        Ok(connection) => connection,
        Err(error) => {
            shared.note_error(error);
            while let Ok(command) = rx.recv() {
                if matches!(command, ReadCommand::Shutdown) {
                    break;
                }
            }
            return;
        }
    };
    while let Ok(command) = rx.recv() {
        match command {
            ReadCommand::Layout { block_id } => {
                match load_layout(&connection, block_id) {
                    Ok(layout) => shared.publish_layout(layout),
                    Err(error) => shared.note_error(error),
                }
                shared.layout_pending.lock().remove(&block_id);
            }
            ReadCommand::Chunk {
                block_id,
                chunk_index,
            } => {
                let key = (block_id, chunk_index);
                let result = read_chunk(&connection, block_id, chunk_index);
                match result {
                    Ok(Some(lines)) => shared.cache.lock().insert(key, lines),
                    Ok(None) => shared.cache.lock().mark_missing(key),
                    Err(error) => {
                        shared.note_error(error);
                        shared.cache.lock().mark_missing(key);
                    }
                }
                shared.bump();
            }
            ReadCommand::Shutdown => break,
        }
    }
}

fn read_chunk(
    connection: &Connection,
    block_id: BlockId,
    chunk_index: i64,
) -> rusqlite::Result<Option<Vec<StyledLine>>> {
    let row = connection
        .query_row(
            "SELECT payload, payload_crc, encoding FROM output_chunk
             WHERE block_id = ?1 AND chunk_index = ?2",
            params![block_id.to_string(), chunk_index],
            |row| {
                Ok((
                    row.get::<_, Vec<u8>>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((payload, crc, encoding)) = row else {
        return Ok(None);
    };
    if encoding != ENCODING {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let crc = u32::try_from(crc).unwrap_or(0);
    codec::decode(&payload, crc).map(Some).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            payload.len(),
            rusqlite::types::Type::Blob,
            Box::new(error),
        )
    })
}

fn prepare_path(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
        secure_directory(parent)?;
    }
    Ok(())
}

#[cfg(unix)]
fn secure_directory(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)?.permissions();
    permissions.set_mode(0o700);
    std::fs::set_permissions(path, permissions)
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)] // Keep the signature identical to the Unix implementation.
fn secure_directory(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn secure_file(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)?.permissions();
    permissions.set_mode(0o600);
    std::fs::set_permissions(path, permissions)
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)] // Keep the signature identical to the Unix implementation.
fn secure_file(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

fn default_database_path() -> Option<PathBuf> {
    nexus_domain::paths::data_dir().map(|directory| directory.join("output.sqlite3"))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        })
}

static GLOBAL: std::sync::OnceLock<Arc<OutputStore>> = std::sync::OnceLock::new();

/// Open the process-wide store and publish it to the UI/session code. Called once from the app.
/// Returns `None` when the global was already installed.
#[must_use]
pub fn install_default() -> Option<Arc<OutputStore>> {
    let store = OutputStore::open(OutputStoreConfig::default());
    install(Arc::clone(&store)).then_some(store)
}

/// Install an explicitly opened store as the process-wide instance. Returns `false` when a store
/// was already installed. Tests use this with a temporary database; the app uses
/// [`install_default`].
pub fn install(store: Arc<OutputStore>) -> bool {
    GLOBAL.set(store).is_ok()
}

#[must_use]
pub fn global() -> Option<&'static Arc<OutputStore>> {
    GLOBAL.get()
}

pub fn flush_global() {
    if let Some(store) = GLOBAL.get() {
        let _ = store.flush_sync();
    }
}

#[cfg(test)]
mod tests;
