use flume::{Receiver, Sender};
use ignore::WalkBuilder;
use nexus_domain::{ByteRange, RequestId, SessionId};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use thiserror::Error;

const REQUEST_QUEUE_CAPACITY: usize = 64;
const RESULT_QUEUE_CAPACITY: usize = 8;
const DEFAULT_BATCH_SIZE: usize = 256;

#[derive(Clone, Debug)]
pub struct CancellationToken(Arc<AtomicBool>);

impl Default for CancellationToken {
    fn default() -> Self {
        Self::new()
    }
}

impl CancellationToken {
    #[must_use]
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

#[derive(Clone, Debug)]
pub struct FileScanOptions {
    pub respect_gitignore: bool,
    pub show_hidden: bool,
    pub follow_symlinks: bool,
    pub max_candidates: usize,
    pub max_depth: usize,
    pub batch_size: usize,
    pub deadline: Duration,
}

impl Default for FileScanOptions {
    fn default() -> Self {
        Self {
            respect_gitignore: true,
            show_hidden: false,
            follow_symlinks: false,
            max_candidates: 100_000,
            max_depth: 25,
            batch_size: DEFAULT_BATCH_SIZE,
            deadline: Duration::from_millis(1_500),
        }
    }
}

#[derive(Clone, Debug)]
pub struct FileScanRequest {
    pub request_id: RequestId,
    pub session_id: SessionId,
    pub generation: u64,
    pub root: PathBuf,
    pub replacement: ByteRange,
    pub typed_prefix: String,
    pub remote_context: bool,
    pub options: FileScanOptions,
    pub cancellation: CancellationToken,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileCandidate {
    pub absolute_path: PathBuf,
    pub relative_path: PathBuf,
    pub display_text: String,
    pub is_directory: bool,
    pub depth: usize,
}

#[derive(Clone, Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct FileScanBatch {
    pub request_id: RequestId,
    pub session_id: SessionId,
    pub generation: u64,
    pub candidates: Vec<FileCandidate>,
    pub scanned: usize,
    pub shallow: bool,
    pub complete: bool,
    pub truncated: bool,
    pub timed_out: bool,
}

#[derive(Debug, Error)]
pub enum FileScanError {
    #[error("filesystem scan queue is full")]
    Busy,
    #[error("filesystem scan service is unavailable")]
    Unavailable,
    #[error("native local file picker is disabled in a remote/interactive context")]
    RemoteContext,
    #[error("scan root does not exist or is not a directory: {0}")]
    InvalidRoot(PathBuf),
}

#[derive(Clone, Debug)]
pub struct FileScanner {
    sender: Sender<ScanJob>,
}

#[derive(Debug)]
struct ScanJob {
    request: FileScanRequest,
    results: Sender<FileScanBatch>,
}

impl FileScanner {
    #[must_use]
    pub fn new(worker_count: usize) -> Self {
        let (sender, receiver) = flume::bounded::<ScanJob>(REQUEST_QUEUE_CAPACITY);
        for index in 0..worker_count.clamp(1, 16) {
            let receiver = receiver.clone();
            thread::Builder::new()
                .name(format!("nexus-filesystem-{index}"))
                .spawn(move || worker_loop(&receiver))
                .expect("spawn filesystem worker");
        }
        Self { sender }
    }

    pub fn request(
        &self,
        request: FileScanRequest,
    ) -> Result<Receiver<FileScanBatch>, FileScanError> {
        if request.remote_context {
            return Err(FileScanError::RemoteContext);
        }
        if !request.root.is_dir() {
            return Err(FileScanError::InvalidRoot(request.root));
        }
        let (results, receiver) = flume::bounded(RESULT_QUEUE_CAPACITY);
        self.sender
            .try_send(ScanJob { request, results })
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => FileScanError::Busy,
                flume::TrySendError::Disconnected(_) => FileScanError::Unavailable,
            })?;
        Ok(receiver)
    }
}

impl Default for FileScanner {
    fn default() -> Self {
        Self::new(4)
    }
}

fn worker_loop(receiver: &Receiver<ScanJob>) {
    while let Ok(job) = receiver.recv() {
        run_scan(job);
    }
}

fn run_scan(job: ScanJob) {
    let request = job.request;
    let started = Instant::now();
    let options = normalized_options(&request.options);
    let mut seen = HashSet::<PathBuf>::new();
    let mut emitted = 0usize;
    let mut scanned = 0usize;
    let mut truncated = false;
    let mut timed_out = false;

    let mut shallow = Vec::new();
    if let Ok(entries) = fs::read_dir(&request.root) {
        let mut entries = entries.filter_map(Result::ok).collect::<Vec<_>>();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            if request.cancellation.is_cancelled() {
                return;
            }
            if started.elapsed() >= options.deadline {
                timed_out = true;
                break;
            }
            let path = entry.path();
            if !options.show_hidden && is_hidden(&path) {
                continue;
            }
            scanned = scanned.saturating_add(1);
            if let Some(candidate) = make_candidate(&request.root, &path)
                && prefix_matches(&candidate, &request.typed_prefix)
                && seen.insert(path)
            {
                shallow.push(candidate);
                emitted = emitted.saturating_add(1);
                if emitted >= options.max_candidates {
                    truncated = true;
                    break;
                }
            }
        }
    }

    send_batch(
        &job.results,
        &request,
        shallow,
        scanned,
        FileScanBatchStatus {
            shallow: true,
            complete: timed_out || truncated,
            truncated,
            timed_out,
        },
    );
    if timed_out || truncated || request.cancellation.is_cancelled() {
        return;
    }

    let mut builder = WalkBuilder::new(&request.root);
    builder
        .hidden(!options.show_hidden)
        .git_ignore(options.respect_gitignore)
        .git_global(options.respect_gitignore)
        .git_exclude(options.respect_gitignore)
        .ignore(options.respect_gitignore)
        .follow_links(options.follow_symlinks)
        .max_depth(Some(options.max_depth));

    let mut batch = Vec::with_capacity(options.batch_size);
    for result in builder.build() {
        if request.cancellation.is_cancelled() {
            return;
        }
        if started.elapsed() >= options.deadline {
            timed_out = true;
            break;
        }
        let Ok(entry) = result else {
            continue;
        };
        let path = entry.path();
        if path == request.root || seen.contains(path) {
            continue;
        }
        scanned = scanned.saturating_add(1);
        let depth = entry.depth();
        if depth <= 1 {
            continue;
        }
        let Some(candidate) = make_candidate(&request.root, path) else {
            continue;
        };
        if !prefix_matches(&candidate, &request.typed_prefix) {
            continue;
        }
        if !seen.insert(path.to_path_buf()) {
            continue;
        }
        batch.push(candidate);
        emitted = emitted.saturating_add(1);
        if batch.len() >= options.batch_size {
            let outgoing = std::mem::take(&mut batch);
            if !send_batch(
                &job.results,
                &request,
                outgoing,
                scanned,
                FileScanBatchStatus {
                    shallow: false,
                    complete: false,
                    truncated: false,
                    timed_out: false,
                },
            ) {
                return;
            }
        }
        if emitted >= options.max_candidates {
            truncated = true;
            break;
        }
    }

    let _ = send_batch(
        &job.results,
        &request,
        batch,
        scanned,
        FileScanBatchStatus {
            shallow: false,
            complete: true,
            truncated,
            timed_out,
        },
    );
}

fn normalized_options(value: &FileScanOptions) -> FileScanOptions {
    FileScanOptions {
        respect_gitignore: value.respect_gitignore,
        show_hidden: value.show_hidden,
        follow_symlinks: value.follow_symlinks,
        max_candidates: value.max_candidates.clamp(1, 1_000_000),
        max_depth: value.max_depth.clamp(1, 100),
        batch_size: value.batch_size.clamp(16, 1_024),
        deadline: value
            .deadline
            .clamp(Duration::from_millis(50), Duration::from_secs(30)),
    }
}

#[derive(Clone, Copy)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "these are independent wire-status flags copied into FileScanBatch, not mutually exclusive state"
)]
struct FileScanBatchStatus {
    shallow: bool,
    complete: bool,
    truncated: bool,
    timed_out: bool,
}

fn send_batch(
    sender: &Sender<FileScanBatch>,
    request: &FileScanRequest,
    candidates: Vec<FileCandidate>,
    scanned: usize,
    status: FileScanBatchStatus,
) -> bool {
    sender
        .send(FileScanBatch {
            request_id: request.request_id,
            session_id: request.session_id,
            generation: request.generation,
            candidates,
            scanned,
            shallow: status.shallow,
            complete: status.complete,
            truncated: status.truncated,
            timed_out: status.timed_out,
        })
        .is_ok()
}

fn make_candidate(root: &Path, path: &Path) -> Option<FileCandidate> {
    let relative = path.strip_prefix(root).ok()?.to_path_buf();
    let metadata = fs::symlink_metadata(path).ok()?;
    let is_directory = metadata.is_dir();
    let depth = relative.components().count();
    let mut display_text = relative.to_string_lossy().into_owned();
    if is_directory {
        display_text.push(std::path::MAIN_SEPARATOR);
    }
    Some(FileCandidate {
        absolute_path: path.to_path_buf(),
        relative_path: relative,
        display_text,
        is_directory,
        depth,
    })
}

fn prefix_matches(candidate: &FileCandidate, prefix: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    let normalized = prefix.trim_start_matches("./").to_lowercase();
    candidate.display_text.to_lowercase().contains(&normalized)
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn shallow_batch_is_published_before_recursive_completion() {
        let temp = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(temp.path().join("src/nested")).expect("mkdir");
        fs::File::create(temp.path().join("README.md")).expect("file");
        let mut nested = fs::File::create(temp.path().join("src/nested/main.rs")).expect("file");
        writeln!(nested, "fn main() {{}}").expect("write");

        let scanner = FileScanner::new(1);
        let receiver = scanner
            .request(FileScanRequest {
                request_id: RequestId::new(),
                session_id: SessionId::new(),
                generation: 7,
                root: temp.path().to_path_buf(),
                replacement: ByteRange::new(0, 0),
                typed_prefix: String::new(),
                remote_context: false,
                options: FileScanOptions::default(),
                cancellation: CancellationToken::new(),
            })
            .expect("request");
        let first = receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("first");
        assert!(first.shallow);
        assert!(
            first
                .candidates
                .iter()
                .any(|item| item.display_text == "README.md")
        );
        let mut completed = first.complete;
        while !completed {
            completed = receiver
                .recv_timeout(Duration::from_secs(2))
                .expect("batch")
                .complete;
        }
        assert!(completed);
    }

    #[test]
    fn remote_context_is_rejected() {
        let scanner = FileScanner::new(1);
        let request = FileScanRequest {
            request_id: RequestId::new(),
            session_id: SessionId::new(),
            generation: 0,
            root: PathBuf::from("/"),
            replacement: ByteRange::new(0, 0),
            typed_prefix: String::new(),
            remote_context: true,
            options: FileScanOptions::default(),
            cancellation: CancellationToken::new(),
        };
        assert!(matches!(
            scanner.request(request),
            Err(FileScanError::RemoteContext)
        ));
    }
}
