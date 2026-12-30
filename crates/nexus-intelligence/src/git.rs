use flume::{Receiver, Sender};
use nexus_domain::{RequestId, SessionId};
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
    time::{Duration, Instant},
};
use thiserror::Error;
use wait_timeout::ChildExt;

const REQUEST_QUEUE_CAPACITY: usize = 32;
const OUTPUT_CAP: usize = 2 * 1024 * 1024;
const FAILURE_BACKOFF: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum GitOperation {
    #[default]
    None,
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GitContext {
    pub repository_root: Option<PathBuf>,
    pub branch: Option<String>,
    pub detached_head: Option<String>,
    pub staged: u32,
    pub modified: u32,
    pub untracked: u32,
    pub conflicted: u32,
    pub changed_files: u32,
    pub added_lines: u32,
    pub deleted_lines: u32,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    pub operation: GitOperation,
    pub stale: bool,
    /// Cheap working-tree fingerprint: hash of the dirty-path list from `git status` plus each
    /// dirty file's size and mtime and the index file mtime. Two polls of the same repository
    /// differ when a dirty file is edited in place, even if the changed-file counters and the
    /// `git status` lines stay identical (for example fixing a typo in an already modified file).
    pub worktree_fingerprint: u64,
}

impl GitContext {
    #[must_use]
    pub fn is_repository(&self) -> bool {
        self.repository_root.is_some()
    }

    #[must_use]
    pub fn display_branch(&self) -> Option<&str> {
        self.branch.as_deref().or(self.detached_head.as_deref())
    }

    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.staged == 0 && self.modified == 0 && self.untracked == 0 && self.conflicted == 0
    }
}

#[derive(Clone, Debug)]
pub struct GitRequest {
    pub request_id: RequestId,
    pub session_id: SessionId,
    pub generation: u64,
    pub cwd: PathBuf,
    pub timeout: Duration,
    pub include_ahead_behind: bool,
}

#[derive(Clone, Debug)]
pub struct GitResponse {
    pub request_id: RequestId,
    pub session_id: SessionId,
    pub generation: u64,
    pub context: GitContext,
    pub from_cache: bool,
}

#[derive(Clone, Debug)]
pub struct GitRefRequest {
    pub cwd: PathBuf,
    pub prefix: String,
    pub timeout: Duration,
}

#[derive(Debug, Error)]
pub enum GitError {
    #[error("Git context queue is busy")]
    Busy,
    #[error("Git context service is unavailable")]
    Unavailable,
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
    #[error("Git service circuit breaker is open")]
    CircuitOpen,
}

#[derive(Clone, Debug)]
pub struct GitContextService {
    sender: Sender<GitJob>,
    cache: Arc<Mutex<HashMap<PathBuf, CachedContext>>>,
    failures: Arc<Mutex<HashMap<PathBuf, FailureState>>>,
}

/// Distinct working directories kept in the git-context cache. One entry per visited cwd with no
/// eviction was the report's §10.10 finding; 32 covers an active multi-project workspace.
const MAX_GIT_CONTEXT_CACHE_ENTRIES: usize = 32;

fn trim_context_cache(cache: &mut HashMap<PathBuf, CachedContext>) {
    while cache.len() > MAX_GIT_CONTEXT_CACHE_ENTRIES {
        let Some(oldest) = cache
            .iter()
            .min_by_key(|(_, cached)| cached.stored_at)
            .map(|(path, _)| path.clone())
        else {
            break;
        };
        cache.remove(&oldest);
    }
}

#[derive(Debug)]
struct GitJob {
    request: GitRequest,
    result: Sender<Result<GitResponse, GitError>>,
}

#[derive(Clone, Debug)]
struct CachedContext {
    value: GitContext,
    stored_at: Instant,
}

#[derive(Clone, Debug)]
struct FailureState {
    failures: u32,
    retry_after: Instant,
}

impl GitContextService {
    #[must_use]
    pub fn new(worker_count: usize) -> Self {
        let (sender, receiver) = flume::bounded::<GitJob>(REQUEST_QUEUE_CAPACITY);
        let cache = Arc::new(Mutex::new(HashMap::new()));
        let failures = Arc::new(Mutex::new(HashMap::new()));
        for index in 0..worker_count.clamp(1, 8) {
            let receiver = receiver.clone();
            let cache = Arc::clone(&cache);
            let failures = Arc::clone(&failures);
            thread::Builder::new()
                .name(format!("nexus-git-{index}"))
                .spawn(move || worker_loop(&receiver, &cache, &failures))
                .expect("spawn Git worker");
        }
        Self {
            sender,
            cache,
            failures,
        }
    }

    pub fn request(
        &self,
        request: GitRequest,
    ) -> Result<Receiver<Result<GitResponse, GitError>>, GitError> {
        let (result, receiver) = flume::bounded(1);
        self.sender
            .try_send(GitJob { request, result })
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => GitError::Busy,
                flume::TrySendError::Disconnected(_) => GitError::Unavailable,
            })?;
        Ok(receiver)
    }

    #[must_use]
    pub fn cached(&self, cwd: &Path) -> Option<GitContext> {
        self.cache.lock().get(cwd).map(|entry| entry.value.clone())
    }

    pub fn refresh_sync(
        &self,
        cwd: &Path,
        timeout: Duration,
        include_ahead_behind: bool,
    ) -> Result<GitContext, GitError> {
        if circuit_open(&self.failures, cwd) {
            return Err(GitError::CircuitOpen);
        }
        let context = query_context(cwd, timeout, include_ahead_behind)?;
        {
            let mut cache = self.cache.lock();
            cache.insert(
                cwd.to_path_buf(),
                CachedContext {
                    value: context.clone(),
                    stored_at: Instant::now(),
                },
            );
            trim_context_cache(&mut cache);
        }
        self.failures.lock().remove(cwd);
        Ok(context)
    }

    pub fn complete_refs(&self, request: &GitRefRequest) -> Result<Vec<String>, GitError> {
        let output = run_git(
            &request.cwd,
            [
                "for-each-ref",
                "--format=%(refname:short)",
                "refs/heads",
                "refs/tags",
            ],
            request.timeout,
        )?;
        let prefix = request.prefix.to_lowercase();
        let mut refs = output
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .filter(|line| prefix.is_empty() || line.to_lowercase().contains(&prefix))
            .map(ToOwned::to_owned)
            .take(10_000)
            .collect::<Vec<_>>();
        refs.sort();
        refs.dedup();
        Ok(refs)
    }
}

impl Default for GitContextService {
    fn default() -> Self {
        Self::new(2)
    }
}

fn worker_loop(
    receiver: &Receiver<GitJob>,
    cache: &Arc<Mutex<HashMap<PathBuf, CachedContext>>>,
    failures: &Arc<Mutex<HashMap<PathBuf, FailureState>>>,
) {
    while let Ok(job) = receiver.recv() {
        let ttl = Duration::from_millis(750);
        if let Some(cached) = cache.lock().get(&job.request.cwd).cloned()
            && cached.stored_at.elapsed() <= ttl
        {
            let _ = job.result.send(Ok(GitResponse {
                request_id: job.request.request_id,
                session_id: job.request.session_id,
                generation: job.request.generation,
                context: cached.value,
                from_cache: true,
            }));
            continue;
        }
        if circuit_open(failures, &job.request.cwd) {
            let mut stale = cache
                .lock()
                .get(&job.request.cwd)
                .map_or_else(Default::default, |entry| entry.value.clone());
            stale.stale = true;
            let _ = job.result.send(Ok(GitResponse {
                request_id: job.request.request_id,
                session_id: job.request.session_id,
                generation: job.request.generation,
                context: stale,
                from_cache: true,
            }));
            continue;
        }

        match query_context(
            &job.request.cwd,
            job.request.timeout,
            job.request.include_ahead_behind,
        ) {
            Ok(context) => {
                {
                    let mut cache = cache.lock();
                    cache.insert(
                        job.request.cwd.clone(),
                        CachedContext {
                            value: context.clone(),
                            stored_at: Instant::now(),
                        },
                    );
                    trim_context_cache(&mut cache);
                }
                failures.lock().remove(&job.request.cwd);
                let _ = job.result.send(Ok(GitResponse {
                    request_id: job.request.request_id,
                    session_id: job.request.session_id,
                    generation: job.request.generation,
                    context,
                    from_cache: false,
                }));
            }
            Err(error) => {
                note_failure(failures, &job.request.cwd);
                if let Some(mut stale) = cache
                    .lock()
                    .get(&job.request.cwd)
                    .map(|entry| entry.value.clone())
                {
                    stale.stale = true;
                    let _ = job.result.send(Ok(GitResponse {
                        request_id: job.request.request_id,
                        session_id: job.request.session_id,
                        generation: job.request.generation,
                        context: stale,
                        from_cache: true,
                    }));
                } else {
                    let _ = job.result.send(Err(error));
                }
            }
        }
    }
}

fn query_context(
    cwd: &Path,
    timeout: Duration,
    include_ahead_behind: bool,
) -> Result<GitContext, GitError> {
    let timeout = timeout.clamp(Duration::from_millis(50), Duration::from_secs(5));
    let root = match run_git(cwd, ["rev-parse", "--show-toplevel"], timeout) {
        Ok(value) => PathBuf::from(value.trim()),
        Err(error) => {
            if let Some(context) = filesystem_git_fallback(cwd) {
                tracing::debug!(%error, cwd = %cwd.display(), "using filesystem Git fallback");
                return Ok(context);
            }
            if matches!(error, GitError::CommandFailed(_)) {
                return Ok(GitContext::default());
            }
            return Err(error);
        }
    };
    let git_dir = run_git(cwd, ["rev-parse", "--absolute-git-dir"], timeout)
        .ok()
        .map(|value| PathBuf::from(value.trim()));
    let status = match run_git(
        cwd,
        [
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=normal",
        ],
        timeout,
    ) {
        Ok(status) => status,
        Err(error) => {
            let mut context = filesystem_git_fallback(&root).unwrap_or_default();
            context.repository_root = Some(root);
            context.stale = true;
            tracing::debug!(%error, cwd = %cwd.display(), "Git status unavailable");
            return Ok(context);
        }
    };
    let mut context = parse_porcelain_v2(&status, include_ahead_behind);
    if let Ok(numstat) = run_git(cwd, ["diff", "--numstat", "HEAD", "--"], timeout) {
        (context.added_lines, context.deleted_lines) = parse_numstat(&numstat);
    }
    // `git diff --numstat HEAD` never includes untracked files, so a newly added file showed
    // `+0` even when it had hundreds of lines. Count untracked working-tree files the same way
    // the Git Review panel synthesizes them: text files only, capped per file.
    if status.lines().any(|line| line.starts_with("? "))
        && let Ok(untracked) = run_git(
            cwd,
            ["ls-files", "--others", "--exclude-standard", "-z"],
            timeout,
        )
    {
        context.added_lines = context
            .added_lines
            .saturating_add(untracked_added_lines(&root, &untracked));
    }
    context.repository_root = Some(root.clone());
    context.worktree_fingerprint = worktree_fingerprint(&root, &status, git_dir.as_deref());
    if let Some(git_dir) = git_dir {
        context.operation = detect_operation(&git_dir);
    }
    Ok(context)
}

/// Hash of everything that can change a working-tree diff without changing `git status` counters:
/// the status lines themselves, the size and mtime of each dirty path, and the index mtime.
///
/// No extra `git` process runs: the worker already has the `git status` output and only stats the
/// paths that status reports. Zed refreshes its git repository from a debounced filesystem watcher
/// for the same reason; polling with this fingerprint keeps the existing cadence and avoids adding
/// a watcher dependency while still noticing in-place edits.
fn worktree_fingerprint(root: &Path, status: &str, git_dir: Option<&Path>) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::time::UNIX_EPOCH;

    let mut hasher = DefaultHasher::new();
    status.hash(&mut hasher);
    for line in status.lines() {
        let Some(relative) = porcelain_v2_path(line) else {
            continue;
        };
        let path = root.join(relative);
        if let Ok(metadata) = fs::symlink_metadata(&path) {
            metadata.len().hash(&mut hasher);
            if let Ok(modified) = metadata.modified()
                && let Ok(duration) = modified.duration_since(UNIX_EPOCH)
            {
                duration.as_nanos().hash(&mut hasher);
            }
        }
    }
    if let Some(git_dir) = git_dir
        && let Ok(metadata) = fs::metadata(git_dir.join("index"))
    {
        metadata.len().hash(&mut hasher);
        if let Ok(modified) = metadata.modified()
            && let Ok(duration) = modified.duration_since(UNIX_EPOCH)
        {
            duration.as_nanos().hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// The changed path of a `git status --porcelain=v2` line, if the line names one.
fn porcelain_v2_path(line: &str) -> Option<&str> {
    if let Some(rest) = line.strip_prefix("? ") {
        return Some(rest);
    }
    if line.starts_with("1 ") {
        return line.splitn(9, ' ').nth(8);
    }
    if line.starts_with("2 ") {
        return line
            .splitn(10, ' ')
            .nth(9)
            .and_then(|value| value.split('\t').next());
    }
    if line.starts_with("u ") {
        return line.splitn(11, ' ').nth(10);
    }
    None
}

fn filesystem_git_fallback(cwd: &Path) -> Option<GitContext> {
    let root = cwd
        .ancestors()
        .find(|candidate| candidate.join(".git").exists())?
        .to_path_buf();
    let git_marker = root.join(".git");
    let git_dir = if git_marker.is_dir() {
        git_marker
    } else {
        let marker = fs::read_to_string(&git_marker).ok()?;
        let raw = marker.trim().strip_prefix("gitdir:")?.trim();
        let path = PathBuf::from(raw);
        if path.is_absolute() {
            path
        } else {
            root.join(path)
        }
    };
    let head = fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    let mut context = GitContext {
        repository_root: Some(root),
        stale: true,
        ..GitContext::default()
    };
    if let Some(reference) = head.strip_prefix("ref: ") {
        context.branch = Some(
            reference
                .strip_prefix("refs/heads/")
                .unwrap_or(reference)
                .to_owned(),
        );
    } else if !head.is_empty() {
        context.detached_head = Some(head.chars().take(12).collect());
    }
    context.operation = detect_operation(&git_dir);
    Some(context)
}

fn parse_porcelain_v2(output: &str, include_ahead_behind: bool) -> GitContext {
    let mut context = GitContext::default();
    // Porcelain v2 prints `# branch.oid` before `# branch.head`. Remember the object id so a
    // detached HEAD shows its short commit instead of the literal word "detached", which is
    // ambiguous in the header (it looked like a daemon-attachment status).
    let mut head_oid: Option<String> = None;
    for line in output.lines() {
        if let Some(value) = line.strip_prefix("# branch.head ") {
            if value == "(detached)" {
                context.detached_head = head_oid.clone().or_else(|| Some("detached".to_owned()));
            } else {
                context.branch = Some(value.to_owned());
            }
            continue;
        }
        if let Some(value) = line.strip_prefix("# branch.oid ") {
            if value != "(initial)" && !value.is_empty() {
                head_oid = Some(value.chars().take(12).collect());
            }
            if context.detached_head.is_some() {
                context.detached_head.clone_from(&head_oid);
            }
            continue;
        }
        if include_ahead_behind && let Some(value) = line.strip_prefix("# branch.ab ") {
            for part in value.split_ascii_whitespace() {
                if let Some(ahead) = part.strip_prefix('+').and_then(|raw| raw.parse().ok()) {
                    context.ahead = Some(ahead);
                }
                if let Some(behind) = part.strip_prefix('-').and_then(|raw| raw.parse().ok()) {
                    context.behind = Some(behind);
                }
            }
            continue;
        }
        if line.starts_with("? ") {
            context.changed_files = context.changed_files.saturating_add(1);
            context.untracked = context.untracked.saturating_add(1);
            continue;
        }
        if line.starts_with("u ") {
            context.changed_files = context.changed_files.saturating_add(1);
            context.conflicted = context.conflicted.saturating_add(1);
            continue;
        }
        if line.starts_with("1 ") || line.starts_with("2 ") {
            context.changed_files = context.changed_files.saturating_add(1);
            let status = line.split_ascii_whitespace().nth(1).unwrap_or("..");
            let mut chars = status.chars();
            let index = chars.next().unwrap_or('.');
            let worktree = chars.next().unwrap_or('.');
            if index != '.' {
                context.staged = context.staged.saturating_add(1);
            }
            if worktree != '.' {
                context.modified = context.modified.saturating_add(1);
            }
        }
    }
    context
}

const UNTRACKED_LINE_SCAN_MAX_BYTES: u64 = 512 * 1024;
const UNTRACKED_LINE_SCAN_MAX_FILES: usize = 512;

/// Added-line total for untracked files listed by `git ls-files --others --exclude-standard -z`.
fn untracked_added_lines(root: &Path, list: &str) -> u32 {
    list.split('\0')
        .filter(|relative| !relative.is_empty())
        .take(UNTRACKED_LINE_SCAN_MAX_FILES)
        .fold(0_u32, |total, relative| {
            total.saturating_add(untracked_file_lines(&root.join(relative)).unwrap_or(0))
        })
}

fn untracked_file_lines(path: &Path) -> Option<u32> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > UNTRACKED_LINE_SCAN_MAX_BYTES
    {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.iter().take(8_192).any(|byte| *byte == 0) {
        return None;
    }
    let lines = String::from_utf8_lossy(&bytes).lines().count();
    u32::try_from(lines).ok()
}

fn parse_numstat(output: &str) -> (u32, u32) {
    output
        .lines()
        .fold((0_u32, 0_u32), |(added, deleted), line| {
            let mut fields = line.splitn(3, '\t');
            let line_added = fields
                .next()
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(0);
            let line_deleted = fields
                .next()
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(0);
            (
                added.saturating_add(line_added),
                deleted.saturating_add(line_deleted),
            )
        })
}

fn detect_operation(git_dir: &Path) -> GitOperation {
    if git_dir.join("MERGE_HEAD").exists() {
        GitOperation::Merge
    } else if git_dir.join("rebase-merge").exists() || git_dir.join("rebase-apply").exists() {
        GitOperation::Rebase
    } else if git_dir.join("CHERRY_PICK_HEAD").exists() {
        GitOperation::CherryPick
    } else if git_dir.join("REVERT_HEAD").exists() {
        GitOperation::Revert
    } else if git_dir.join("BISECT_LOG").exists() {
        GitOperation::Bisect
    } else {
        GitOperation::None
    }
}

fn run_git<I, S>(cwd: &Path, args: I, timeout: Duration) -> Result<String, GitError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    // `silent_command`, not `Command::new`: Nexus is a GUI process, so a plain console child
    // would allocate a console window (a Windows Terminal window on a Windows 11 host) for every
    // background `git` probe.
    let mut command = nexus_process::silent_command(git_executable());
    command.env_clear();
    for (key, value) in sanitized_git_environment() {
        command.env(key, value);
    }
    command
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
    let mut child = command.spawn().map_err(GitError::Spawn)?;
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let stdout_reader = thread::spawn(move || read_capped(stdout));
    let stderr_reader = thread::spawn(move || read_capped(stderr));

    let Some(status) = child.wait_timeout(timeout).map_err(GitError::Spawn)? else {
        let _ = child.kill();
        let _ = child.wait();
        let _ = stdout_reader.join();
        let _ = stderr_reader.join();
        return Err(GitError::TimedOut);
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| GitError::CommandFailed("stdout reader panicked".to_owned()))??;
    let stderr = stderr_reader
        .join()
        .map_err(|_| GitError::CommandFailed("stderr reader panicked".to_owned()))??;
    if !status.success() {
        let message = String::from_utf8_lossy(&stderr)
            .trim()
            .chars()
            .take(512)
            .collect();
        return Err(GitError::CommandFailed(message));
    }
    String::from_utf8(stdout).map_err(|_| GitError::InvalidUtf8)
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

fn read_capped(mut reader: impl Read) -> Result<Vec<u8>, GitError> {
    let mut value = Vec::new();
    let mut chunk = [0_u8; 16 * 1024];
    loop {
        let amount = reader.read(&mut chunk).map_err(GitError::Spawn)?;
        if amount == 0 {
            break;
        }
        if value.len().saturating_add(amount) > OUTPUT_CAP {
            return Err(GitError::OutputTooLarge);
        }
        value.extend_from_slice(&chunk[..amount]);
    }
    Ok(value)
}

fn circuit_open(failures: &Arc<Mutex<HashMap<PathBuf, FailureState>>>, cwd: &Path) -> bool {
    failures
        .lock()
        .get(cwd)
        .is_some_and(|state| state.failures >= 3 && Instant::now() < state.retry_after)
}

fn note_failure(failures: &Arc<Mutex<HashMap<PathBuf, FailureState>>>, cwd: &Path) {
    let mut failures = failures.lock();
    let state = failures.entry(cwd.to_path_buf()).or_insert(FailureState {
        failures: 0,
        retry_after: Instant::now(),
    });
    state.failures = state.failures.saturating_add(1);
    state.retry_after = Instant::now() + FAILURE_BACKOFF;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_porcelain_status_and_branch() {
        let context = parse_porcelain_v2(
            "# branch.oid abcdef1234567890\n# branch.head main\n# branch.ab +2 -1\n1 M. N... 100644 100644 100644 a b src/lib.rs\n1 .M N... 100644 100644 100644 a b README.md\n? new.txt\nu UU N... 100644 100644 100644 100644 a b c conflict.txt\n",
            true,
        );
        assert_eq!(context.branch.as_deref(), Some("main"));
        assert_eq!(context.staged, 1);
        assert_eq!(context.modified, 1);
        assert_eq!(context.untracked, 1);
        assert_eq!(context.conflicted, 1);
        assert_eq!(context.changed_files, 4);
        assert_eq!(context.ahead, Some(2));
        assert_eq!(context.behind, Some(1));
    }

    #[test]
    fn detached_head_uses_the_short_object_id() {
        let context = parse_porcelain_v2(
            "# branch.oid abcdef1234567890\n# branch.head (detached)\n",
            false,
        );
        assert_eq!(context.branch, None);
        assert_eq!(context.detached_head.as_deref(), Some("abcdef123456"));
    }

    #[test]
    fn parses_numstat_line_totals() {
        let (added, deleted) =
            parse_numstat("10\t2\tsrc/lib.rs\n-\t-\tassets/logo.png\n3\t7\tREADME.md\n");
        assert_eq!(added, 13);
        assert_eq!(deleted, 9);
    }

    #[test]
    fn untracked_files_contribute_their_line_count() {
        let temp = tempfile::tempdir().expect("tempdir");
        fs::write(temp.path().join("notes.txt"), "one\ntwo\nthree\n").expect("write notes");
        fs::create_dir_all(temp.path().join("nested")).expect("create nested");
        fs::write(temp.path().join("nested/code.rs"), "fn a() {}\nfn b() {}").expect("write code");
        fs::write(temp.path().join("binary.dat"), b"a\0b\0").expect("write binary");
        let list = "notes.txt\0binary.dat\0nested/code.rs\0missing.txt\0";
        assert_eq!(untracked_added_lines(temp.path(), list), 5);
        assert_eq!(untracked_added_lines(temp.path(), ""), 0);
    }

    #[test]
    fn worktree_fingerprint_changes_when_a_dirty_file_is_edited_in_place() {
        let temp = tempfile::tempdir().expect("tempdir");
        let git_dir = temp.path().join(".git");
        fs::create_dir(&git_dir).expect("create git dir");
        let file = temp.path().join("README.md");
        fs::write(&file, "hello\n").expect("write file");
        let status = "1 .M N... 100644 100644 100644 a b README.md\n";
        let first = worktree_fingerprint(temp.path(), status, Some(&git_dir));
        // Same status line and same changed-file counters: only the file content changes.
        fs::write(&file, "hello world\n").expect("edit file");
        let second = worktree_fingerprint(temp.path(), status, Some(&git_dir));
        assert_ne!(first, second);
        assert_eq!(
            porcelain_v2_path("2 R. N... 100644 100644 100644 a b R100 new name.txt\told name.txt"),
            Some("new name.txt")
        );
        assert_eq!(porcelain_v2_path("? notes.md"), Some("notes.md"));
        assert_eq!(
            porcelain_v2_path("u UU N... 100644 100644 100644 100644 a b c conflict.txt"),
            Some("conflict.txt")
        );
        assert_eq!(porcelain_v2_path("# branch.head main"), None);
    }

    #[test]
    fn detects_operation_files() {
        let temp = tempfile::tempdir().expect("tempdir");
        std::fs::write(temp.path().join("MERGE_HEAD"), "abc").expect("write");
        assert_eq!(detect_operation(temp.path()), GitOperation::Merge);
    }

    #[test]
    fn filesystem_fallback_reads_branch() {
        let temp = tempfile::tempdir().expect("tempdir");
        let git = temp.path().join(".git");
        std::fs::create_dir(&git).expect("create git dir");
        std::fs::write(git.join("HEAD"), "ref: refs/heads/feature/ui\n").expect("write head");
        let nested = temp.path().join("src/deep");
        std::fs::create_dir_all(&nested).expect("create nested");
        let context = filesystem_git_fallback(&nested).expect("fallback context");
        assert_eq!(context.branch.as_deref(), Some("feature/ui"));
        assert_eq!(context.repository_root.as_deref(), Some(temp.path()));
        assert!(context.stale);
    }

    #[test]
    fn sanitized_environment_has_an_explicit_allowlist() {
        let keys = sanitized_git_environment()
            .into_iter()
            .map(|(key, _)| key)
            .collect::<Vec<_>>();
        assert!(!keys.contains(&"AWS_SECRET_ACCESS_KEY"));
        assert!(!keys.contains(&"GITHUB_TOKEN"));
        assert!(!keys.contains(&"SSH_AUTH_SOCK"));
        assert_eq!(keys.iter().filter(|key| **key == "PATH").count(), 1);
    }

    #[test]
    fn git_executable_is_never_empty() {
        assert!(!git_executable().is_empty());
    }
}
