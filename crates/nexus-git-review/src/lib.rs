use flume::{Receiver, Sender};
use nexus_domain::RequestId;
use parking_lot::Mutex;
use std::{
    collections::HashMap,
    env,
    ffi::{OsStr, OsString},
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime},
};
use thiserror::Error;
use wait_timeout::ChildExt;

const REQUEST_QUEUE_CAPACITY: usize = 8;
const DEFAULT_WORKERS: usize = 2;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum GitDiffMode {
    Unstaged,
    Staged,
    #[default]
    AllLocal,
}

impl GitDiffMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unstaged => "Working tree",
            Self::Staged => "Index",
            Self::AllLocal => "All local changes",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GitFileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
    Unmerged,
    Untracked,
    Binary,
}

impl GitFileStatus {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Added => "Added",
            Self::Modified => "Modified",
            Self::Deleted => "Deleted",
            Self::Renamed => "Renamed",
            Self::Copied => "Copied",
            Self::TypeChanged => "Type changed",
            Self::Unmerged => "Unmerged",
            Self::Untracked => "Untracked",
            Self::Binary => "Binary",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiffLineKind {
    Context,
    Addition,
    Removal,
    Meta,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiffSpan {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    pub text: String,
    pub changed_spans: Vec<DiffSpan>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiffHunk {
    pub header: String,
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GitFileDiff {
    pub old_path: Option<PathBuf>,
    pub new_path: PathBuf,
    pub status: GitFileStatus,
    pub additions: usize,
    pub deletions: usize,
    pub binary: bool,
    pub hunks: Vec<DiffHunk>,
}

impl GitFileDiff {
    #[must_use]
    pub fn display_path(&self) -> &Path {
        &self.new_path
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DiffSummary {
    pub files: usize,
    pub additions: usize,
    pub deletions: usize,
    pub binary_files: usize,
    pub untracked_files: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GitReviewSnapshot {
    pub repository_root: PathBuf,
    pub mode: GitDiffMode,
    pub files: Vec<GitFileDiff>,
    pub summary: DiffSummary,
    pub soft_limited: bool,
    pub warning: Option<String>,
    pub created_at: SystemTime,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GitReviewLimits {
    pub soft_limit_lines: usize,
    pub hard_limit_lines: usize,
    pub soft_limit_bytes: usize,
    pub hard_limit_bytes: usize,
    pub max_untracked_file_bytes: usize,
    pub word_diff: bool,
}

impl Default for GitReviewLimits {
    fn default() -> Self {
        Self {
            soft_limit_lines: 20_000,
            hard_limit_lines: 100_000,
            soft_limit_bytes: 5 * 1024 * 1024,
            hard_limit_bytes: 16 * 1024 * 1024,
            max_untracked_file_bytes: 512 * 1024,
            word_diff: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct GitReviewRequest {
    pub request_id: RequestId,
    pub generation: u64,
    pub repository_root: PathBuf,
    pub mode: GitDiffMode,
    pub timeout: Duration,
    pub limits: GitReviewLimits,
}

#[derive(Clone, Debug)]
pub struct GitReviewResponse {
    pub request_id: RequestId,
    pub generation: u64,
    pub snapshot: GitReviewSnapshot,
    pub from_cache: bool,
}

#[derive(Debug, Error)]
pub enum GitReviewError {
    #[error("Git Review queue is busy")]
    Busy,
    #[error("Git Review service is unavailable")]
    Unavailable,
    #[error("repository path is not a Git worktree: {0}")]
    NotRepository(PathBuf),
    #[error("Git executable could not be started: {0}")]
    Spawn(#[source] std::io::Error),
    #[error("Git command timed out")]
    TimedOut,
    #[error("Git command failed: {0}")]
    CommandFailed(String),
    #[error("Git output exceeded the configured cap")]
    OutputTooLarge,
    #[error("Git output is not valid UTF-8")]
    InvalidUtf8,
    #[error("failed to inspect changed file {path}: {source}")]
    ReadFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("diff contains more than {0} lines")]
    TooManyLines(usize),
}

#[derive(Clone, Debug)]
pub struct GitReviewService {
    sender: Sender<GitReviewJob>,
    cache: Arc<Mutex<HashMap<CacheKey, CachedSnapshot>>>,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct CacheKey {
    repository_root: PathBuf,
    mode: GitDiffMode,
}

#[derive(Clone, Debug)]
struct CachedSnapshot {
    stored_at: Instant,
    snapshot: GitReviewSnapshot,
}

/// Repositories × modes kept in the review cache. A snapshot is up to the request's byte cap, so
/// this is the secondary-cache bound the memory report asked for.
const MAX_GIT_REVIEW_CACHE_ENTRIES: usize = 16;

fn trim_review_cache(cache: &mut HashMap<CacheKey, CachedSnapshot>) {
    while cache.len() > MAX_GIT_REVIEW_CACHE_ENTRIES {
        let Some(oldest) = cache
            .iter()
            .min_by_key(|(_, cached)| cached.stored_at)
            .map(|(key, _)| key.clone())
        else {
            break;
        };
        cache.remove(&oldest);
    }
}

#[derive(Debug)]
struct GitReviewJob {
    request: GitReviewRequest,
    result: Sender<Result<GitReviewResponse, GitReviewError>>,
}

impl GitReviewService {
    #[must_use]
    pub fn new(worker_count: usize) -> Self {
        let (sender, receiver) = flume::bounded::<GitReviewJob>(REQUEST_QUEUE_CAPACITY);
        let cache = Arc::new(Mutex::new(HashMap::new()));
        for index in 0..worker_count.clamp(1, 4) {
            let receiver = receiver.clone();
            let cache = Arc::clone(&cache);
            thread::Builder::new()
                .name(format!("nexus-git-review-{index}"))
                .spawn(move || worker_loop(&receiver, &cache))
                .expect("spawn Git Review worker");
        }
        Self { sender, cache }
    }

    pub fn request(
        &self,
        request: GitReviewRequest,
    ) -> Result<Receiver<Result<GitReviewResponse, GitReviewError>>, GitReviewError> {
        let (result, receiver) = flume::bounded(1);
        self.sender
            .try_send(GitReviewJob { request, result })
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => GitReviewError::Busy,
                flume::TrySendError::Disconnected(_) => GitReviewError::Unavailable,
            })?;
        Ok(receiver)
    }

    pub fn invalidate(&self, repository_root: &Path) {
        self.cache
            .lock()
            .retain(|key, _| key.repository_root != repository_root);
    }

    pub fn refresh_sync(
        &self,
        repository_root: &Path,
        mode: GitDiffMode,
        timeout: Duration,
        limits: GitReviewLimits,
    ) -> Result<GitReviewSnapshot, GitReviewError> {
        self.invalidate(repository_root);
        build_snapshot(repository_root, mode, timeout, limits)
    }
}

impl Default for GitReviewService {
    fn default() -> Self {
        Self::new(DEFAULT_WORKERS)
    }
}

fn worker_loop(
    receiver: &Receiver<GitReviewJob>,
    cache: &Arc<Mutex<HashMap<CacheKey, CachedSnapshot>>>,
) {
    while let Ok(job) = receiver.recv() {
        let key = CacheKey {
            repository_root: job.request.repository_root.clone(),
            mode: job.request.mode,
        };
        if let Some(cached) = cache.lock().get(&key).cloned()
            && cached.stored_at.elapsed() <= Duration::from_millis(500)
        {
            let _ = job.result.send(Ok(GitReviewResponse {
                request_id: job.request.request_id,
                generation: job.request.generation,
                snapshot: cached.snapshot,
                from_cache: true,
            }));
            continue;
        }
        match build_snapshot(
            &job.request.repository_root,
            job.request.mode,
            job.request.timeout,
            job.request.limits,
        ) {
            Ok(snapshot) => {
                {
                    let mut cache = cache.lock();
                    cache.insert(
                        key,
                        CachedSnapshot {
                            stored_at: Instant::now(),
                            snapshot: snapshot.clone(),
                        },
                    );
                    trim_review_cache(&mut cache);
                }
                let _ = job.result.send(Ok(GitReviewResponse {
                    request_id: job.request.request_id,
                    generation: job.request.generation,
                    snapshot,
                    from_cache: false,
                }));
            }
            Err(error) => {
                let _ = job.result.send(Err(error));
            }
        }
    }
}

fn build_snapshot(
    repository_root: &Path,
    mode: GitDiffMode,
    timeout: Duration,
    limits: GitReviewLimits,
) -> Result<GitReviewSnapshot, GitReviewError> {
    let timeout = timeout.clamp(Duration::from_millis(100), Duration::from_secs(15));
    let root = run_git_text(
        repository_root,
        ["rev-parse", "--show-toplevel"],
        timeout,
        64 * 1024,
    )?;
    let root = PathBuf::from(root.trim());
    if root.as_os_str().is_empty() {
        return Err(GitReviewError::NotRepository(repository_root.to_path_buf()));
    }

    let mut patch = tracked_patch(&root, mode, timeout, limits.hard_limit_bytes)?;
    let mut untracked_paths = Vec::new();
    if mode == GitDiffMode::AllLocal {
        untracked_paths = list_untracked(&root, timeout, limits.hard_limit_bytes)?;
    }

    let tracked_line_count = patch.bytes().filter(|byte| *byte == b'\n').count();
    if tracked_line_count > limits.hard_limit_lines {
        return Err(GitReviewError::TooManyLines(tracked_line_count));
    }

    let mut files = parse_unified_diff(&patch);
    if mode == GitDiffMode::AllLocal {
        for path in untracked_paths {
            files.push(synthesize_untracked(
                &root,
                &path,
                limits.max_untracked_file_bytes,
            )?);
        }
    }
    if limits.word_diff {
        decorate_word_changes(&mut files);
    }

    let mut summary = DiffSummary::default();
    for file in &files {
        summary.files = summary.files.saturating_add(1);
        summary.additions = summary.additions.saturating_add(file.additions);
        summary.deletions = summary.deletions.saturating_add(file.deletions);
        if file.binary {
            summary.binary_files = summary.binary_files.saturating_add(1);
        }
        if file.status == GitFileStatus::Untracked {
            summary.untracked_files = summary.untracked_files.saturating_add(1);
        }
    }
    files.sort_by(|left, right| left.new_path.cmp(&right.new_path));

    let total_lines = files
        .iter()
        .flat_map(|file| &file.hunks)
        .map(|hunk| hunk.lines.len())
        .sum::<usize>();
    let total_bytes = patch.len()
        + files
            .iter()
            .filter(|file| file.status == GitFileStatus::Untracked)
            .flat_map(|file| &file.hunks)
            .flat_map(|hunk| &hunk.lines)
            .map(|line| line.text.len())
            .sum::<usize>();
    patch.clear();
    if total_lines > limits.hard_limit_lines {
        return Err(GitReviewError::TooManyLines(total_lines));
    }
    if total_bytes > limits.hard_limit_bytes {
        return Err(GitReviewError::OutputTooLarge);
    }
    let soft_limited =
        total_lines > limits.soft_limit_lines || total_bytes > limits.soft_limit_bytes;
    let warning = soft_limited.then(|| {
        let mib = 1024 * 1024;
        let whole_mib = total_bytes / mib;
        let tenths_mib = total_bytes % mib * 10 / mib;
        format!(
            "Large diff: {total_lines} rendered lines / {whole_mib}.{tenths_mib} MiB. Rendering remains bounded; review files selectively if interaction slows."
        )
    });

    Ok(GitReviewSnapshot {
        repository_root: root,
        mode,
        files,
        summary,
        soft_limited,
        warning,
        created_at: SystemTime::now(),
    })
}

fn tracked_patch(
    root: &Path,
    mode: GitDiffMode,
    timeout: Duration,
    output_cap: usize,
) -> Result<String, GitReviewError> {
    let common = [
        "diff",
        "--no-ext-diff",
        "--find-renames",
        "--find-copies",
        "--unified=3",
        "--no-color",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ];
    match mode {
        GitDiffMode::Unstaged => run_git_text(root, common, timeout, output_cap),
        GitDiffMode::Staged => {
            let mut args = common.to_vec();
            args.push("--cached");
            run_git_text(root, args, timeout, output_cap)
        }
        GitDiffMode::AllLocal => {
            if run_git_text(root, ["rev-parse", "--verify", "HEAD"], timeout, 64 * 1024).is_ok() {
                let mut args = common.to_vec();
                args.push("HEAD");
                run_git_text(root, args, timeout, output_cap)
            } else {
                let mut staged_args = common.to_vec();
                staged_args.push("--cached");
                let mut value = run_git_text(root, staged_args, timeout, output_cap)?;
                let remaining = output_cap.saturating_sub(value.len());
                let unstaged = run_git_text(root, common, timeout, remaining.max(1))?;
                value.push_str(&unstaged);
                Ok(value)
            }
        }
    }
}

fn list_untracked(
    root: &Path,
    timeout: Duration,
    output_cap: usize,
) -> Result<Vec<PathBuf>, GitReviewError> {
    let raw = run_git_bytes(
        root,
        ["ls-files", "--others", "--exclude-standard", "-z"],
        timeout,
        output_cap,
    )?;
    Ok(raw
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .map(|entry| PathBuf::from(String::from_utf8_lossy(entry).into_owned()))
        .collect())
}

fn synthesize_untracked(
    root: &Path,
    relative: &Path,
    max_bytes: usize,
) -> Result<GitFileDiff, GitReviewError> {
    if relative.is_absolute()
        || relative
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err(GitReviewError::CommandFailed(format!(
            "Git returned an unsafe untracked path: {}",
            relative.display()
        )));
    }
    let path = root.join(relative);
    let metadata = fs::symlink_metadata(&path).map_err(|source| GitReviewError::ReadFile {
        path: relative.to_path_buf(),
        source,
    })?;
    let max_bytes = u64::try_from(max_bytes).unwrap_or(u64::MAX);
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > max_bytes {
        return Ok(GitFileDiff {
            old_path: None,
            new_path: relative.to_path_buf(),
            status: GitFileStatus::Binary,
            additions: 0,
            deletions: 0,
            binary: true,
            hunks: Vec::new(),
        });
    }
    let bytes = fs::read(&path).map_err(|source| GitReviewError::ReadFile {
        path: relative.to_path_buf(),
        source,
    })?;
    let binary = bytes.iter().take(8_192).any(|byte| *byte == 0);
    if binary {
        return Ok(GitFileDiff {
            old_path: None,
            new_path: relative.to_path_buf(),
            status: GitFileStatus::Binary,
            additions: 0,
            deletions: 0,
            binary: true,
            hunks: Vec::new(),
        });
    }
    let content = String::from_utf8_lossy(&bytes);
    let lines = content
        .lines()
        .enumerate()
        .map(|(index, line)| DiffLine {
            kind: DiffLineKind::Addition,
            old_line: None,
            new_line: u32::try_from(index + 1).ok(),
            text: line.to_owned(),
            changed_spans: if line.is_empty() {
                Vec::new()
            } else {
                vec![DiffSpan {
                    start: 0,
                    end: line.len(),
                }]
            },
        })
        .collect::<Vec<_>>();
    let additions = lines.len();
    Ok(GitFileDiff {
        old_path: None,
        new_path: relative.to_path_buf(),
        status: GitFileStatus::Untracked,
        additions,
        deletions: 0,
        binary: false,
        hunks: vec![DiffHunk {
            header: format!("@@ -0,0 +1,{additions} @@"),
            old_start: 0,
            old_count: 0,
            new_start: 1,
            new_count: u32::try_from(additions).unwrap_or(u32::MAX),
            lines,
        }],
    })
}

#[derive(Debug)]
struct FileBuilder {
    old_path: Option<PathBuf>,
    new_path: Option<PathBuf>,
    status: GitFileStatus,
    binary: bool,
    hunks: Vec<DiffHunk>,
}

impl FileBuilder {
    fn new(old_path: Option<PathBuf>, new_path: Option<PathBuf>) -> Self {
        let status = match (&old_path, &new_path) {
            (None, Some(_)) => GitFileStatus::Added,
            (Some(_), None) => GitFileStatus::Deleted,
            _ => GitFileStatus::Modified,
        };
        Self {
            old_path,
            new_path,
            status,
            binary: false,
            hunks: Vec::new(),
        }
    }

    fn finish(self) -> Option<GitFileDiff> {
        let new_path = self.new_path.clone().or_else(|| self.old_path.clone())?;
        let additions = self
            .hunks
            .iter()
            .flat_map(|hunk| &hunk.lines)
            .filter(|line| line.kind == DiffLineKind::Addition)
            .count();
        let deletions = self
            .hunks
            .iter()
            .flat_map(|hunk| &hunk.lines)
            .filter(|line| line.kind == DiffLineKind::Removal)
            .count();
        Some(GitFileDiff {
            old_path: self.old_path,
            new_path,
            status: if self.binary {
                GitFileStatus::Binary
            } else {
                self.status
            },
            additions,
            deletions,
            binary: self.binary,
            hunks: self.hunks,
        })
    }
}

#[must_use]
pub fn parse_unified_diff(input: &str) -> Vec<GitFileDiff> {
    let mut files = Vec::new();
    let mut current_file: Option<FileBuilder> = None;
    let mut current_hunk: Option<DiffHunk> = None;
    let mut old_line = 0_u32;
    let mut new_line = 0_u32;

    let finish_hunk = |file: &mut Option<FileBuilder>, hunk: &mut Option<DiffHunk>| {
        if let (Some(file), Some(hunk)) = (file.as_mut(), hunk.take()) {
            file.hunks.push(hunk);
        }
    };
    let finish_file = |files: &mut Vec<GitFileDiff>, file: &mut Option<FileBuilder>| {
        if let Some(file) = file.take().and_then(FileBuilder::finish) {
            files.push(file);
        }
    };

    for line in input.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            finish_hunk(&mut current_file, &mut current_hunk);
            finish_file(&mut files, &mut current_file);
            let (old_path, new_path) = parse_diff_git_paths(rest);
            current_file = Some(FileBuilder::new(old_path, new_path));
            continue;
        }
        let Some(file) = current_file.as_mut() else {
            continue;
        };
        if line.starts_with("new file mode ") {
            file.status = GitFileStatus::Added;
            continue;
        }
        if line.starts_with("deleted file mode ") {
            file.status = GitFileStatus::Deleted;
            continue;
        }
        if line.starts_with("old mode ") || line.starts_with("new mode ") {
            file.status = GitFileStatus::TypeChanged;
            continue;
        }
        if let Some(path) = line.strip_prefix("rename from ") {
            file.old_path = Some(PathBuf::from(unquote_git_path(path)));
            file.status = GitFileStatus::Renamed;
            continue;
        }
        if let Some(path) = line.strip_prefix("rename to ") {
            file.new_path = Some(PathBuf::from(unquote_git_path(path)));
            file.status = GitFileStatus::Renamed;
            continue;
        }
        if let Some(path) = line.strip_prefix("copy from ") {
            file.old_path = Some(PathBuf::from(unquote_git_path(path)));
            file.status = GitFileStatus::Copied;
            continue;
        }
        if let Some(path) = line.strip_prefix("copy to ") {
            file.new_path = Some(PathBuf::from(unquote_git_path(path)));
            file.status = GitFileStatus::Copied;
            continue;
        }
        if let Some(path) = line.strip_prefix("--- ") {
            file.old_path = parse_patch_path(path, "a/");
            if file.old_path.is_none() {
                file.status = GitFileStatus::Added;
            }
            continue;
        }
        if let Some(path) = line.strip_prefix("+++ ") {
            file.new_path = parse_patch_path(path, "b/");
            if file.new_path.is_none() {
                file.status = GitFileStatus::Deleted;
            }
            continue;
        }
        if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
            file.binary = true;
            continue;
        }
        if let Some(header) = line.strip_prefix("@@ ") {
            finish_hunk(&mut current_file, &mut current_hunk);
            let header = format!("@@ {header}");
            if let Some((old_start, old_count, new_start, new_count)) = parse_hunk_header(&header) {
                old_line = old_start;
                new_line = new_start;
                current_hunk = Some(DiffHunk {
                    header,
                    old_start,
                    old_count,
                    new_start,
                    new_count,
                    lines: Vec::new(),
                });
            }
            continue;
        }
        let Some(hunk) = current_hunk.as_mut() else {
            continue;
        };
        if line == "\\ No newline at end of file" {
            hunk.lines.push(DiffLine {
                kind: DiffLineKind::Meta,
                old_line: None,
                new_line: None,
                text: line.to_owned(),
                changed_spans: Vec::new(),
            });
            continue;
        }
        let (kind, text, old_number, new_number) = if let Some(text) = line.strip_prefix('+') {
            let number = new_line;
            new_line = new_line.saturating_add(1);
            (DiffLineKind::Addition, text, None, Some(number))
        } else if let Some(text) = line.strip_prefix('-') {
            let number = old_line;
            old_line = old_line.saturating_add(1);
            (DiffLineKind::Removal, text, Some(number), None)
        } else {
            let text = line.strip_prefix(' ').unwrap_or(line);
            let old_number = old_line;
            let new_number = new_line;
            old_line = old_line.saturating_add(1);
            new_line = new_line.saturating_add(1);
            (
                DiffLineKind::Context,
                text,
                Some(old_number),
                Some(new_number),
            )
        };
        hunk.lines.push(DiffLine {
            kind,
            old_line: old_number,
            new_line: new_number,
            text: text.to_owned(),
            changed_spans: Vec::new(),
        });
    }
    finish_hunk(&mut current_file, &mut current_hunk);
    finish_file(&mut files, &mut current_file);
    files
}

fn parse_diff_git_paths(rest: &str) -> (Option<PathBuf>, Option<PathBuf>) {
    if rest.starts_with('"') {
        let mut parts = split_git_header_paths(rest);
        let old = parts
            .next()
            .map(|value| PathBuf::from(strip_diff_prefix(&value)));
        let new = parts
            .next()
            .map(|value| PathBuf::from(strip_diff_prefix(&value)));
        return (old, new);
    }
    if let Some((old, new)) = rest.split_once(" b/") {
        return (
            Some(PathBuf::from(old.strip_prefix("a/").unwrap_or(old))),
            Some(PathBuf::from(new)),
        );
    }
    (None, None)
}

fn parse_patch_path(value: &str, prefix: &str) -> Option<PathBuf> {
    let value = value.trim_end_matches(['\t', '\r']);
    if value == "/dev/null" {
        return None;
    }
    let value = if value.starts_with('"') {
        unquote_git_path(value)
    } else {
        value
            .split_once('\t')
            .map_or(value, |(path, _)| path)
            .to_owned()
    };
    Some(PathBuf::from(value.strip_prefix(prefix).unwrap_or(&value)))
}

fn split_git_header_paths(value: &str) -> impl Iterator<Item = String> + '_ {
    let mut values = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut escaped = false;
    for character in value.chars() {
        if escaped {
            current.push(character);
            escaped = false;
            continue;
        }
        match character {
            '\\' if quoted => {
                current.push('\\');
                escaped = true;
            }
            '"' => quoted = !quoted,
            ' ' | '\t' if !quoted => {
                if !current.is_empty() {
                    values.push(unquote_git_path(&current));
                    current.clear();
                }
            }
            _ => current.push(character),
        }
    }
    if !current.is_empty() {
        values.push(unquote_git_path(&current));
    }
    values.into_iter()
}

fn strip_diff_prefix(value: &str) -> &str {
    value
        .strip_prefix("a/")
        .or_else(|| value.strip_prefix("b/"))
        .unwrap_or(value)
}

fn unquote_git_path(value: &str) -> String {
    let value = value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .unwrap_or(value);
    if !value.contains('\\') {
        return value.to_owned();
    }

    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] != b'\\' || index + 1 >= bytes.len() {
            decoded.push(bytes[index]);
            index += 1;
            continue;
        }
        index += 1;
        match bytes[index] {
            b'a' => decoded.push(0x07),
            b'b' => decoded.push(0x08),
            b't' => decoded.push(b'\t'),
            b'n' => decoded.push(b'\n'),
            b'v' => decoded.push(0x0b),
            b'f' => decoded.push(0x0c),
            b'r' => decoded.push(b'\r'),
            b'"' => decoded.push(b'"'),
            b'\\' => decoded.push(b'\\'),
            digit @ b'0'..=b'7' => {
                let mut value = u32::from(digit - b'0');
                let mut consumed = 1usize;
                while consumed < 3
                    && index + consumed < bytes.len()
                    && matches!(bytes[index + consumed], b'0'..=b'7')
                {
                    value = value * 8 + u32::from(bytes[index + consumed] - b'0');
                    consumed += 1;
                }
                decoded.push(u8::try_from(value).unwrap_or(b'?'));
                index += consumed - 1;
            }
            other => decoded.push(other),
        }
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn parse_hunk_header(header: &str) -> Option<(u32, u32, u32, u32)> {
    let body = header.strip_prefix("@@ ")?;
    let mut fields = body.split_ascii_whitespace();
    let old = fields.next()?.strip_prefix('-')?;
    let new = fields.next()?.strip_prefix('+')?;
    let (old_start, old_count) = parse_hunk_range(old)?;
    let (new_start, new_count) = parse_hunk_range(new)?;
    Some((old_start, old_count, new_start, new_count))
}

fn parse_hunk_range(value: &str) -> Option<(u32, u32)> {
    let mut parts = value.split(',');
    let start = parts.next()?.parse().ok()?;
    let count = parts.next().map(str::parse).transpose().ok()?.unwrap_or(1);
    Some((start, count))
}

fn decorate_word_changes(files: &mut [GitFileDiff]) {
    for file in files {
        for hunk in &mut file.hunks {
            let mut index = 0usize;
            while index < hunk.lines.len() {
                if hunk.lines[index].kind != DiffLineKind::Removal {
                    index += 1;
                    continue;
                }
                let removal_start = index;
                while index < hunk.lines.len() && hunk.lines[index].kind == DiffLineKind::Removal {
                    index += 1;
                }
                let addition_start = index;
                while index < hunk.lines.len() && hunk.lines[index].kind == DiffLineKind::Addition {
                    index += 1;
                }
                let pair_count = (addition_start - removal_start)
                    .min(index - addition_start)
                    .min(32);
                for offset in 0..pair_count {
                    let removal_index = removal_start + offset;
                    let addition_index = addition_start + offset;
                    let (left, right) = changed_middle_spans(
                        &hunk.lines[removal_index].text,
                        &hunk.lines[addition_index].text,
                    );
                    hunk.lines[removal_index].changed_spans = left.into_iter().collect();
                    hunk.lines[addition_index].changed_spans = right.into_iter().collect();
                }
            }
        }
    }
}

fn changed_middle_spans(left: &str, right: &str) -> (Option<DiffSpan>, Option<DiffSpan>) {
    let prefix = common_prefix_boundary(left, right);
    let suffix = common_suffix_boundary(&left[prefix..], &right[prefix..]);
    let left_end = left.len().saturating_sub(suffix);
    let right_end = right.len().saturating_sub(suffix);
    let left_span = (prefix < left_end).then_some(DiffSpan {
        start: prefix,
        end: left_end,
    });
    let right_span = (prefix < right_end).then_some(DiffSpan {
        start: prefix,
        end: right_end,
    });
    (left_span, right_span)
}

fn common_prefix_boundary(left: &str, right: &str) -> usize {
    let mut prefix = 0usize;
    for ((left_index, left_char), (right_index, right_char)) in
        left.char_indices().zip(right.char_indices())
    {
        if left_index != right_index || left_char != right_char {
            break;
        }
        prefix = left_index + left_char.len_utf8();
    }
    prefix
}

fn common_suffix_boundary(left: &str, right: &str) -> usize {
    let mut suffix = 0usize;
    for ((left_index, left_char), (right_index, right_char)) in
        left.char_indices().rev().zip(right.char_indices().rev())
    {
        if left_char != right_char {
            break;
        }
        let left_bytes = left.len().saturating_sub(left_index);
        let right_bytes = right.len().saturating_sub(right_index);
        if left_bytes != right_bytes {
            break;
        }
        suffix = left_bytes;
    }
    suffix
}

fn run_git_text<I, S>(
    cwd: &Path,
    args: I,
    timeout: Duration,
    output_cap: usize,
) -> Result<String, GitReviewError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let output = run_git_bytes(cwd, args, timeout, output_cap)?;
    String::from_utf8(output).map_err(|_| GitReviewError::InvalidUtf8)
}

fn run_git_bytes<I, S>(
    cwd: &Path,
    args: I,
    timeout: Duration,
    output_cap: usize,
) -> Result<Vec<u8>, GitReviewError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    // `silent_command`: a GUI process must not allocate a console for every background `git`
    // probe (on Windows 11 that is a visible Windows Terminal window per call).
    let mut command = nexus_process::silent_command(git_executable());
    command.env_clear();
    for (key, value) in sanitized_git_environment() {
        command.env(key, value);
    }
    command
        .args(["-c", "core.quotepath=false"])
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_ASKPASS", "/usr/bin/false")
        .env("SSH_ASKPASS", "/usr/bin/false")
        .env("GIT_PAGER", "cat")
        .env("PAGER", "cat")
        .env("NO_COLOR", "1")
        .env("LC_ALL", "C");
    let mut child = command.spawn().map_err(GitReviewError::Spawn)?;
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let stdout_reader = thread::spawn(move || read_capped(stdout, output_cap));
    let stderr_reader = thread::spawn(move || read_capped(stderr, 256 * 1024));

    let Some(status) = child.wait_timeout(timeout).map_err(GitReviewError::Spawn)? else {
        let _ = child.kill();
        let _ = child.wait();
        let _ = stdout_reader.join();
        let _ = stderr_reader.join();
        return Err(GitReviewError::TimedOut);
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| GitReviewError::CommandFailed("stdout reader panicked".to_owned()))??;
    let stderr = stderr_reader
        .join()
        .map_err(|_| GitReviewError::CommandFailed("stderr reader panicked".to_owned()))??;
    if !status.success() {
        let message = String::from_utf8_lossy(&stderr)
            .trim()
            .chars()
            .take(1_024)
            .collect::<String>();
        return Err(GitReviewError::CommandFailed(message));
    }
    Ok(stdout)
}

fn read_capped(mut reader: impl Read, output_cap: usize) -> Result<Vec<u8>, GitReviewError> {
    let mut value = Vec::new();
    let mut chunk = [0_u8; 16 * 1024];
    loop {
        let amount = reader.read(&mut chunk).map_err(GitReviewError::Spawn)?;
        if amount == 0 {
            break;
        }
        if value.len().saturating_add(amount) > output_cap {
            return Err(GitReviewError::OutputTooLarge);
        }
        value.extend_from_slice(&chunk[..amount]);
    }
    Ok(value)
}

fn git_executable() -> OsString {
    if let Some(configured) = env::var_os("NEXUS_GIT") {
        return configured;
    }
    for candidate in [
        "/usr/bin/git",
        "/opt/homebrew/bin/git",
        "/usr/local/bin/git",
    ] {
        if Path::new(candidate).is_file() {
            return OsString::from(candidate);
        }
    }
    OsString::from("git")
}

fn sanitized_git_environment() -> Vec<(&'static str, OsString)> {
    let mut environment = [
        "HOME",
        "TMPDIR",
        "TMP",
        "TEMP",
        "LANG",
        "LC_CTYPE",
        "XDG_CONFIG_HOME",
        "XDG_CONFIG_DIRS",
        "SYSTEMROOT",
        "WINDIR",
    ]
    .into_iter()
    .filter_map(|key| env::var_os(key).map(|value| (key, value)))
    .collect::<Vec<_>>();
    environment.push((
        "PATH",
        env::var_os("PATH").unwrap_or_else(|| {
            OsString::from("/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin")
        }),
    ));
    environment
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn parses_modified_file_and_word_spans() {
        let mut files = parse_unified_diff(
            "diff --git a/src/lib.rs b/src/lib.rs\nindex 111..222 100644\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,2 +1,2 @@\n-fn old_name() {}\n+fn new_name() {}\n context\n",
        );
        decorate_word_changes(&mut files);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].status, GitFileStatus::Modified);
        assert_eq!(files[0].additions, 1);
        assert_eq!(files[0].deletions, 1);
        assert_eq!(files[0].hunks[0].lines[0].changed_spans.len(), 1);
        assert_eq!(files[0].hunks[0].lines[1].changed_spans.len(), 1);
    }

    #[test]
    fn parses_paths_with_spaces_from_patch_headers() {
        let files = parse_unified_diff(
            "diff --git a/space file.txt b/space file.txt\n--- a/space file.txt\t\n+++ b/space file.txt\t\n@@ -1 +1 @@\n-a\n+b\n",
        );
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].new_path, PathBuf::from("space file.txt"));
        assert_eq!(
            files[0].old_path.as_deref(),
            Some(Path::new("space file.txt"))
        );
    }

    #[test]
    fn parses_rename_and_binary_marker() {
        let files = parse_unified_diff(
            "diff --git a/old.png b/new.png\nsimilarity index 100%\nrename from old.png\nrename to new.png\nBinary files a/old.png and b/new.png differ\n",
        );
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].status, GitFileStatus::Binary);
        assert_eq!(files[0].old_path.as_deref(), Some(Path::new("old.png")));
        assert_eq!(files[0].new_path, PathBuf::from("new.png"));
        assert!(files[0].binary);
    }

    #[test]
    fn synthesizes_untracked_text_file() {
        let temp = tempfile::tempdir().expect("tempdir");
        fs::write(temp.path().join("new.txt"), "one\ntwo\n").expect("write");
        let file =
            synthesize_untracked(temp.path(), Path::new("new.txt"), 1024).expect("untracked file");
        assert_eq!(file.status, GitFileStatus::Untracked);
        assert_eq!(file.additions, 2);
        assert_eq!(file.hunks[0].lines[0].new_line, Some(1));
    }

    #[test]
    fn decodes_git_quoted_path_escapes() {
        assert_eq!(unquote_git_path(r#""a/tab\tfile.txt""#), "a/tab\tfile.txt");
        assert_eq!(
            unquote_git_path(r#""a/octal\011file.txt""#),
            "a/octal\tfile.txt"
        );
    }

    #[test]
    fn hunk_ranges_default_to_one_line() {
        assert_eq!(parse_hunk_header("@@ -4 +7 @@ title"), Some((4, 1, 7, 1)));
        assert_eq!(
            parse_hunk_header("@@ -4,2 +7,3 @@ title"),
            Some((4, 2, 7, 3))
        );
    }

    #[test]
    fn untracked_path_cannot_escape_repository() {
        let temp = tempfile::tempdir().expect("tempdir");
        let error = synthesize_untracked(temp.path(), Path::new("../outside"), 1024)
            .expect_err("path traversal must be rejected");
        assert!(matches!(error, GitReviewError::CommandFailed(_)));
    }
}
