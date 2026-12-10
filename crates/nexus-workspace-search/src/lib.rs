//! Bounded, cancelable Project Workspace search.
//!
//! The filesystem is authoritative. System `rg --json` is the preferred live
//! provider; a Rust `ignore` walker is used when ripgrep is unavailable.

use flume::Receiver;
use ignore::WalkBuilder;
use nexus_domain::RequestId;
use nexus_intelligence::CancellationToken;
use serde::Deserialize;
use std::{
    cmp::{Ordering, Reverse},
    collections::BinaryHeap,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    thread,
    time::{Duration, Instant},
};
use thiserror::Error;
use uuid::Uuid;

const RESULT_CHANNEL_CAPACITY: usize = 8;
const READER_CHANNEL_CAPACITY: usize = 256;
const DEFAULT_BATCH_SIZE: usize = 32;
const MAX_PREVIEW_LINE_BYTES: usize = 4 * 1024;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WorkspaceSearchMode {
    Path,
    Content,
    #[default]
    Combined,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchResultSource {
    PathWalk,
    Ripgrep,
    RustFallback,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchCompletionState {
    Completed,
    Canceled,
    TimedOut,
    Failed,
}

#[derive(Clone, Debug)]
pub struct WorkspaceSearchRequest {
    pub request_id: RequestId,
    pub workspace_id: Option<String>,
    pub workspace_generation: u64,
    pub root: PathBuf,
    pub query: String,
    pub mode: WorkspaceSearchMode,
    pub max_results: usize,
    pub max_preview_bytes: usize,
    pub max_file_bytes: u64,
    pub timeout: Duration,
    pub respect_gitignore: bool,
    pub include_hidden: bool,
    pub cancellation: CancellationToken,
}

impl WorkspaceSearchRequest {
    #[must_use]
    pub fn interactive(root: PathBuf, query: impl Into<String>) -> Self {
        Self {
            request_id: RequestId::new(),
            workspace_id: None,
            workspace_generation: 0,
            root,
            query: query.into(),
            mode: WorkspaceSearchMode::Combined,
            max_results: 200,
            max_preview_bytes: 2 * 1024 * 1024,
            max_file_bytes: 5 * 1024 * 1024,
            timeout: Duration::from_secs(2),
            respect_gitignore: true,
            include_hidden: false,
            cancellation: CancellationToken::new(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspaceSearchMatch {
    pub id: Uuid,
    pub relative_path: PathBuf,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub preview: String,
    pub match_start: Option<usize>,
    pub match_end: Option<usize>,
    pub source: SearchResultSource,
}

impl WorkspaceSearchMatch {
    #[must_use]
    pub fn stable_key(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.relative_path.display(),
            self.line.unwrap_or_default(),
            self.column.unwrap_or_default(),
            self.preview
        )
    }
}

#[derive(Clone, Debug)]
pub struct WorkspaceSearchBatch {
    pub request_id: RequestId,
    pub workspace_generation: u64,
    pub matches: Vec<WorkspaceSearchMatch>,
    pub total_matches: usize,
    pub truncated: bool,
    pub source: SearchResultSource,
    pub final_state: Option<SearchCompletionState>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Error)]
pub enum WorkspaceSearchError {
    #[error("workspace root does not exist: {0}")]
    MissingRoot(PathBuf),
    #[error("workspace search query is invalid")]
    InvalidQuery,
    #[error("unable to start workspace search worker: {0}")]
    Spawn(String),
}

#[derive(Clone, Debug, Default)]
pub struct WorkspaceSearchService;

impl WorkspaceSearchService {
    pub fn search(
        &self,
        mut request: WorkspaceSearchRequest,
    ) -> Result<Receiver<WorkspaceSearchBatch>, WorkspaceSearchError> {
        if !request.root.is_dir() {
            return Err(WorkspaceSearchError::MissingRoot(request.root));
        }
        if request.query.len() > 4_096 || request.query.contains('\0') {
            return Err(WorkspaceSearchError::InvalidQuery);
        }
        request.root = request
            .root
            .canonicalize()
            .map_err(|_| WorkspaceSearchError::MissingRoot(request.root.clone()))?;
        request.max_results = request.max_results.clamp(1, 5_000);
        request.max_preview_bytes = request.max_preview_bytes.clamp(4 * 1024, 16 * 1024 * 1024);
        request.max_file_bytes = request.max_file_bytes.clamp(64 * 1024, 64 * 1024 * 1024);
        request.timeout = request
            .timeout
            .clamp(Duration::from_millis(100), Duration::from_secs(30));
        let (tx, rx) = flume::bounded(RESULT_CHANNEL_CAPACITY);
        thread::Builder::new()
            .name("nexus-workspace-search".to_owned())
            .spawn(move || run_search(&request, &tx))
            .map_err(|error| WorkspaceSearchError::Spawn(error.to_string()))?;
        Ok(rx)
    }
}

fn run_search(request: &WorkspaceSearchRequest, tx: &flume::Sender<WorkspaceSearchBatch>) {
    let query = request.query.trim().to_owned();
    if query.is_empty() {
        let _ = tx.send(WorkspaceSearchBatch {
            request_id: request.request_id,
            workspace_generation: request.workspace_generation,
            matches: Vec::new(),
            total_matches: 0,
            truncated: false,
            source: SearchResultSource::PathWalk,
            final_state: Some(SearchCompletionState::Completed),
            error: None,
        });
        return;
    }

    let deadline = Instant::now() + request.timeout;
    let mut sent = 0_usize;
    let mut preview_bytes = 0_usize;
    let mut truncated = false;

    if matches!(
        request.mode,
        WorkspaceSearchMode::Path | WorkspaceSearchMode::Combined
    ) {
        let path_state = scan_paths(
            request,
            &query,
            deadline,
            tx,
            &mut sent,
            &mut preview_bytes,
            &mut truncated,
        );
        if path_state != SearchCompletionState::Completed || sent >= request.max_results {
            finish(
                request,
                tx,
                sent,
                truncated,
                SearchResultSource::PathWalk,
                path_state,
                None,
            );
            return;
        }
    }

    if matches!(
        request.mode,
        WorkspaceSearchMode::Content | WorkspaceSearchMode::Combined
    ) {
        match spawn_ripgrep(request, &query) {
            Ok(child) => {
                let state = consume_ripgrep(
                    child,
                    request,
                    deadline,
                    tx,
                    &mut sent,
                    &mut preview_bytes,
                    &mut truncated,
                );
                finish(
                    request,
                    tx,
                    sent,
                    truncated,
                    SearchResultSource::Ripgrep,
                    state,
                    None,
                );
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let state = scan_contents(
                    request,
                    &query,
                    deadline,
                    tx,
                    &mut sent,
                    &mut preview_bytes,
                    &mut truncated,
                );
                finish(
                    request,
                    tx,
                    sent,
                    truncated,
                    SearchResultSource::RustFallback,
                    state,
                    None,
                );
            }
            Err(error) => finish(
                request,
                tx,
                sent,
                truncated,
                SearchResultSource::Ripgrep,
                SearchCompletionState::Failed,
                Some(error.to_string()),
            ),
        }
    } else {
        finish(
            request,
            tx,
            sent,
            truncated,
            SearchResultSource::PathWalk,
            SearchCompletionState::Completed,
            None,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn scan_paths(
    request: &WorkspaceSearchRequest,
    query: &str,
    deadline: Instant,
    tx: &flume::Sender<WorkspaceSearchBatch>,
    sent: &mut usize,
    preview_bytes: &mut usize,
    truncated: &mut bool,
) -> SearchCompletionState {
    let normalized_query = query.to_lowercase();
    // Quick Open ranks the whole tree, so keep only the best `max_results` candidates in a
    // bounded heap instead of buffering every path in a large checkout.
    let capacity = request.max_results.max(1);
    let mut ranked = BinaryHeap::<Reverse<ScoredPath>>::with_capacity(capacity);
    let mut dropped = false;
    let mut builder = WalkBuilder::new(&request.root);
    builder
        .hidden(!request.include_hidden)
        .git_ignore(request.respect_gitignore)
        .git_global(request.respect_gitignore)
        .git_exclude(request.respect_gitignore)
        .follow_links(false);
    for entry in builder.build() {
        if request.cancellation.is_cancelled() {
            return SearchCompletionState::Canceled;
        }
        if Instant::now() >= deadline {
            return SearchCompletionState::TimedOut;
        }
        let Ok(entry) = entry else {
            continue;
        };
        if entry.path() == request.root || !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let Ok(relative_path) = entry.path().strip_prefix(&request.root) else {
            continue;
        };
        if is_sensitive_relative_path(relative_path) {
            continue;
        }
        let Some(score) = path_match_score(&normalized_query, relative_path) else {
            continue;
        };
        let display = relative_path.to_string_lossy().into_owned();
        let candidate = ScoredPath {
            score,
            depth: relative_path.components().count(),
            length: display.len(),
            lowercase: display.to_lowercase(),
            relative_path: relative_path.to_path_buf(),
            display,
        };
        if ranked.len() < capacity {
            ranked.push(Reverse(candidate));
        } else if ranked.peek().is_some_and(|worst| candidate > worst.0) {
            ranked.pop();
            ranked.push(Reverse(candidate));
            dropped = true;
        } else {
            dropped = true;
        }
    }
    if dropped {
        *truncated = true;
    }

    let mut ordered = ranked
        .into_iter()
        .map(|Reverse(candidate)| candidate)
        .collect::<Vec<_>>();
    // Best match first: exact/prefix leaf hits, then directory segments, then path substrings.
    ordered.sort_unstable_by(|left, right| right.cmp(left));
    let mut batch = Vec::with_capacity(DEFAULT_BATCH_SIZE);
    for candidate in ordered {
        if !accept_match(
            request,
            candidate.display.len(),
            sent,
            preview_bytes,
            truncated,
        ) {
            return SearchCompletionState::Completed;
        }
        let display = candidate.display;
        batch.push(WorkspaceSearchMatch {
            id: Uuid::new_v5(&Uuid::NAMESPACE_URL, display.as_bytes()),
            relative_path: candidate.relative_path,
            line: None,
            column: None,
            preview: display,
            match_start: None,
            match_end: None,
            source: SearchResultSource::PathWalk,
        });
        if batch.len() >= DEFAULT_BATCH_SIZE {
            send_batch(
                request,
                tx,
                std::mem::take(&mut batch),
                *sent,
                *truncated,
                SearchResultSource::PathWalk,
            );
        }
    }
    if !batch.is_empty() {
        send_batch(
            request,
            tx,
            batch,
            *sent,
            *truncated,
            SearchResultSource::PathWalk,
        );
    }
    SearchCompletionState::Completed
}

struct ScoredPath {
    score: i64,
    depth: usize,
    length: usize,
    lowercase: String,
    relative_path: PathBuf,
    display: String,
}

impl Ord for ScoredPath {
    fn cmp(&self, other: &Self) -> Ordering {
        self.score
            .cmp(&other.score)
            .then_with(|| other.depth.cmp(&self.depth))
            .then_with(|| other.length.cmp(&self.length))
            .then_with(|| other.lowercase.cmp(&self.lowercase))
    }
}

impl PartialOrd for ScoredPath {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Eq for ScoredPath {}

impl PartialEq for ScoredPath {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

/// Score a workspace path against the query, or reject it.
///
/// Like the quick-open pickers in mainstream terminals, the whole relative path participates:
/// typing `workspace` finds `crates/nexus-workspace-search/src/lib.rs` even though the file name
/// does not contain the token. Hits on the file name outrank hits on parent directories so the
/// obvious result stays on top. Every whitespace-separated token must match; scattered
/// subsequences ("drea" inside a long unrelated name) do not.
fn path_match_score(query: &str, relative_path: &Path) -> Option<i64> {
    // Windows paths use `\\`, but users type `/`; compare one normalized form so `crates/ne`
    // narrows a Windows path just like a Unix one.
    let display = relative_path
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase();
    let leaf = relative_path
        .file_name()
        .and_then(|value| value.to_str())
        .map_or_else(String::new, str::to_lowercase);
    let stem = relative_path
        .file_stem()
        .and_then(|value| value.to_str())
        .map_or_else(|| leaf.clone(), str::to_lowercase);
    let segments = relative_path
        .iter()
        .filter_map(|segment| segment.to_str())
        .map(str::to_lowercase)
        .collect::<Vec<_>>();
    let mut score = 0_i64;
    let mut tokens = 0_usize;
    for token in query.split_whitespace() {
        let token = token.replace('\\', "/").to_lowercase();
        if token.is_empty() {
            continue;
        }
        tokens += 1;
        let token_score = if leaf == token || stem == token {
            1_600
        } else if leaf.starts_with(&token) {
            1_200
        } else if leaf.contains(&token) {
            900
        } else if segments.iter().any(|segment| segment == &token) {
            650
        } else if segments.iter().any(|segment| segment.starts_with(&token)) {
            450
        } else if segments.iter().any(|segment| segment.contains(&token)) {
            300
        } else if display.contains(&token) {
            150
        } else {
            return None;
        };
        score += token_score;
    }
    if tokens == 0 {
        return None;
    }
    Some(score)
}

fn spawn_ripgrep(request: &WorkspaceSearchRequest, query: &str) -> std::io::Result<Child> {
    // `rg` is a console program: on Windows it would otherwise open a console window for every
    // workspace search a GUI process starts.
    let mut command = nexus_process::silent_command("rg");
    command
        .arg("--json")
        .arg("--line-number")
        .arg("--column")
        .arg("--no-messages")
        .arg("--max-filesize")
        .arg(request.max_file_bytes.to_string())
        .arg("--fixed-strings")
        .args([
            "--glob",
            "!.env",
            "--glob",
            "!.env.*",
            "--glob",
            "!*.pem",
            "--glob",
            "!*.key",
            "--glob",
            "!id_rsa*",
            "--glob",
            "!id_ed25519*",
            "--glob",
            "!.ssh/**",
            "--glob",
            "!.aws/credentials",
        ]);
    if request.include_hidden {
        command.arg("--hidden");
    }
    if !request.respect_gitignore {
        command.arg("--no-ignore");
    }
    command
        .arg("--")
        .arg(query)
        .arg(&request.root)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}

#[allow(clippy::too_many_arguments)]
fn consume_ripgrep(
    mut child: Child,
    request: &WorkspaceSearchRequest,
    deadline: Instant,
    tx: &flume::Sender<WorkspaceSearchBatch>,
    sent: &mut usize,
    preview_bytes: &mut usize,
    truncated: &mut bool,
) -> SearchCompletionState {
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return SearchCompletionState::Failed;
    };
    let (line_tx, line_rx) = flume::bounded::<String>(READER_CHANNEL_CAPACITY);
    let Ok(reader) = thread::Builder::new()
        .name("nexus-ripgrep-reader".to_owned())
        .spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line_tx.send(line).is_err() {
                    break;
                }
            }
        })
    else {
        let _ = child.kill();
        let _ = child.wait();
        return SearchCompletionState::Failed;
    };

    let mut batch = Vec::with_capacity(DEFAULT_BATCH_SIZE);
    let mut state = SearchCompletionState::Completed;
    let mut observed_status = None;
    let mut terminated_for_limit = false;
    loop {
        if request.cancellation.is_cancelled() {
            state = SearchCompletionState::Canceled;
            let _ = child.kill();
            break;
        }
        if Instant::now() >= deadline {
            state = SearchCompletionState::TimedOut;
            let _ = child.kill();
            break;
        }
        match line_rx.recv_timeout(Duration::from_millis(20)) {
            Ok(line) => {
                let Some(found) = parse_rg_match(&request.root, &line) else {
                    continue;
                };
                if !accept_match(request, found.preview.len(), sent, preview_bytes, truncated) {
                    terminated_for_limit = true;
                    let _ = child.kill();
                    break;
                }
                batch.push(found);
                if batch.len() >= DEFAULT_BATCH_SIZE {
                    send_batch(
                        request,
                        tx,
                        std::mem::take(&mut batch),
                        *sent,
                        *truncated,
                        SearchResultSource::Ripgrep,
                    );
                }
            }
            Err(flume::RecvTimeoutError::Timeout) => match child.try_wait() {
                Ok(Some(status)) if line_rx.is_empty() => {
                    observed_status = Some(status);
                    break;
                }
                Ok(_) => {}
                Err(_) => {
                    state = SearchCompletionState::Failed;
                    break;
                }
            },
            Err(flume::RecvTimeoutError::Disconnected) => break,
        }
        if *sent >= request.max_results || *preview_bytes >= request.max_preview_bytes {
            terminated_for_limit = true;
            let _ = child.kill();
            break;
        }
    }
    if !batch.is_empty() {
        send_batch(
            request,
            tx,
            batch,
            *sent,
            *truncated,
            SearchResultSource::Ripgrep,
        );
    }
    let status = observed_status.or_else(|| child.wait().ok());
    drop(line_rx);
    let _ = reader.join();
    if state == SearchCompletionState::Completed
        && !terminated_for_limit
        && status.is_some_and(|status| !status.success() && status.code() != Some(1))
    {
        SearchCompletionState::Failed
    } else {
        state
    }
}

#[derive(Debug, Deserialize)]
struct RgEvent {
    #[serde(rename = "type")]
    kind: String,
    data: Option<RgMatchData>,
}

#[derive(Debug, Deserialize)]
struct RgMatchData {
    path: RgText,
    lines: RgText,
    line_number: Option<u32>,
    submatches: Vec<RgSubmatch>,
}

#[derive(Debug, Deserialize)]
struct RgText {
    text: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RgSubmatch {
    start: usize,
    end: usize,
}

fn parse_rg_match(root: &Path, line: &str) -> Option<WorkspaceSearchMatch> {
    let event: RgEvent = serde_json::from_str(line).ok()?;
    if event.kind != "match" {
        return None;
    }
    let data = event.data?;
    let path = PathBuf::from(data.path.text?);
    let relative_path = path
        .strip_prefix(root)
        .unwrap_or(path.as_path())
        .to_path_buf();
    if is_sensitive_relative_path(&relative_path) {
        return None;
    }
    let preview = bounded_line(data.lines.text?.trim_end_matches(&['\r', '\n'][..]));
    let first = data.submatches.first();
    let column = first.and_then(|value| u32::try_from(value.start.saturating_add(1)).ok());
    let stable = format!(
        "{}:{}:{}",
        relative_path.display(),
        data.line_number.unwrap_or_default(),
        preview
    );
    Some(WorkspaceSearchMatch {
        id: Uuid::new_v5(&Uuid::NAMESPACE_URL, stable.as_bytes()),
        relative_path,
        line: data.line_number,
        column,
        preview,
        match_start: first.map(|value| value.start),
        match_end: first.map(|value| value.end),
        source: SearchResultSource::Ripgrep,
    })
}

#[allow(clippy::too_many_arguments)]
fn scan_contents(
    request: &WorkspaceSearchRequest,
    query: &str,
    deadline: Instant,
    tx: &flume::Sender<WorkspaceSearchBatch>,
    sent: &mut usize,
    preview_bytes: &mut usize,
    truncated: &mut bool,
) -> SearchCompletionState {
    let mut batch = Vec::with_capacity(DEFAULT_BATCH_SIZE);
    let mut builder = WalkBuilder::new(&request.root);
    builder
        .hidden(!request.include_hidden)
        .git_ignore(request.respect_gitignore)
        .git_global(request.respect_gitignore)
        .git_exclude(request.respect_gitignore)
        .follow_links(false);
    for entry in builder.build() {
        if request.cancellation.is_cancelled() {
            return SearchCompletionState::Canceled;
        }
        if Instant::now() >= deadline {
            return SearchCompletionState::TimedOut;
        }
        let Ok(entry) = entry else {
            continue;
        };
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.len() > request.max_file_bytes {
            continue;
        }
        let Ok(lines) = read_text_lines(entry.path(), request.max_file_bytes) else {
            continue;
        };
        let Ok(relative_path) = entry.path().strip_prefix(&request.root) else {
            continue;
        };
        if is_sensitive_relative_path(relative_path) {
            continue;
        }
        for (index, line) in lines.iter().enumerate() {
            let Some(start) = line.find(query) else {
                continue;
            };
            let preview = bounded_line(line);
            if !accept_match(request, preview.len(), sent, preview_bytes, truncated) {
                if !batch.is_empty() {
                    send_batch(
                        request,
                        tx,
                        batch,
                        *sent,
                        *truncated,
                        SearchResultSource::RustFallback,
                    );
                }
                return SearchCompletionState::Completed;
            }
            let stable = format!("{}:{}:{}", relative_path.display(), index + 1, preview);
            batch.push(WorkspaceSearchMatch {
                id: Uuid::new_v5(&Uuid::NAMESPACE_URL, stable.as_bytes()),
                relative_path: relative_path.to_path_buf(),
                line: u32::try_from(index + 1).ok(),
                column: u32::try_from(start + 1).ok(),
                preview,
                match_start: Some(start),
                match_end: Some(start.saturating_add(query.len())),
                source: SearchResultSource::RustFallback,
            });
            if batch.len() >= DEFAULT_BATCH_SIZE {
                send_batch(
                    request,
                    tx,
                    std::mem::take(&mut batch),
                    *sent,
                    *truncated,
                    SearchResultSource::RustFallback,
                );
            }
        }
    }
    if !batch.is_empty() {
        send_batch(
            request,
            tx,
            batch,
            *sent,
            *truncated,
            SearchResultSource::RustFallback,
        );
    }
    SearchCompletionState::Completed
}

fn is_sensitive_relative_path(path: &Path) -> bool {
    let normalized = path.to_string_lossy().replace('\\', "/").to_lowercase();
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let sensitive_extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("pem") || extension.eq_ignore_ascii_case("key")
        });
    file_name == ".env"
        || file_name.starts_with(".env.")
        || sensitive_extension
        || file_name.starts_with("id_rsa")
        || file_name.starts_with("id_ed25519")
        || normalized.starts_with(".ssh/")
        || normalized.contains("/.ssh/")
        || normalized == ".aws/credentials"
        || normalized.ends_with("/.aws/credentials")
}

fn read_text_lines(path: &Path, max_bytes: u64) -> std::io::Result<Vec<String>> {
    let mut file = File::open(path)?;
    let mut bytes = Vec::new();
    file.by_ref()
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > max_bytes || bytes.contains(&0) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "binary or oversized file",
        ));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "non UTF-8 file"))?;
    Ok(text.lines().map(ToOwned::to_owned).collect())
}

fn bounded_line(value: &str) -> String {
    if value.len() <= MAX_PREVIEW_LINE_BYTES {
        return value.to_owned();
    }
    let mut end = MAX_PREVIEW_LINE_BYTES;
    while !value.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    format!("{}…", &value[..end])
}

fn accept_match(
    request: &WorkspaceSearchRequest,
    bytes: usize,
    sent: &mut usize,
    preview_bytes: &mut usize,
    truncated: &mut bool,
) -> bool {
    if *sent >= request.max_results
        || (*preview_bytes).saturating_add(bytes) > request.max_preview_bytes
    {
        *truncated = true;
        return false;
    }
    *sent = (*sent).saturating_add(1);
    *preview_bytes = (*preview_bytes).saturating_add(bytes);
    true
}

fn send_batch(
    request: &WorkspaceSearchRequest,
    tx: &flume::Sender<WorkspaceSearchBatch>,
    matches: Vec<WorkspaceSearchMatch>,
    total_matches: usize,
    truncated: bool,
    source: SearchResultSource,
) {
    let _ = tx.send(WorkspaceSearchBatch {
        request_id: request.request_id,
        workspace_generation: request.workspace_generation,
        matches,
        total_matches,
        truncated,
        source,
        final_state: None,
        error: None,
    });
}

fn finish(
    request: &WorkspaceSearchRequest,
    tx: &flume::Sender<WorkspaceSearchBatch>,
    total_matches: usize,
    truncated: bool,
    source: SearchResultSource,
    state: SearchCompletionState,
    error: Option<String>,
) {
    let _ = tx.send(WorkspaceSearchBatch {
        request_id: request.request_id,
        workspace_generation: request.workspace_generation,
        matches: Vec::new(),
        total_matches,
        truncated,
        source,
        final_state: Some(state),
        error,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn empty_query_completes_without_scanning() {
        let root = tempdir().expect("tempdir");
        let service = WorkspaceSearchService;
        let receiver = service
            .search(WorkspaceSearchRequest::interactive(
                root.path().to_path_buf(),
                "",
            ))
            .expect("search");
        let batch = receiver.recv().expect("batch");
        assert_eq!(batch.final_state, Some(SearchCompletionState::Completed));
        assert!(batch.matches.is_empty());
    }

    #[test]
    fn fallback_finds_path_and_content_with_bounds() {
        let root = tempdir().expect("tempdir");
        fs::create_dir_all(root.path().join("src")).expect("mkdir");
        fs::write(
            root.path().join("src/lib.rs"),
            "pub struct ContextGateway;\n",
        )
        .expect("write");
        let mut request =
            WorkspaceSearchRequest::interactive(root.path().to_path_buf(), "ContextGateway");
        request.mode = WorkspaceSearchMode::Content;
        let (tx, rx) = flume::bounded(8);
        let mut sent = 0;
        let mut bytes = 0;
        let mut truncated = false;
        let state = scan_contents(
            &request,
            "ContextGateway",
            Instant::now() + Duration::from_secs(1),
            &tx,
            &mut sent,
            &mut bytes,
            &mut truncated,
        );
        drop(tx);
        let matches = rx
            .into_iter()
            .flat_map(|batch| batch.matches)
            .collect::<Vec<_>>();
        assert_eq!(state, SearchCompletionState::Completed);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].relative_path, PathBuf::from("src/lib.rs"));
    }

    #[test]
    fn sensitive_files_are_excluded_from_live_search() {
        assert!(is_sensitive_relative_path(Path::new(".env")));
        assert!(is_sensitive_relative_path(Path::new("config/secrets.pem")));
        assert!(is_sensitive_relative_path(Path::new(".ssh/id_ed25519")));
        assert!(!is_sensitive_relative_path(Path::new("src/config.rs")));
    }

    #[test]
    fn path_matching_uses_the_full_relative_path_and_ranks_leaf_hits_first() {
        assert!(path_match_score("func", Path::new("function_helpers.rs")).is_some());
        assert!(path_match_score("FUNC", Path::new("function_helpers.rs")).is_some());
        assert!(path_match_score("foo bar", Path::new("foo_bar_worker.py")).is_some());
        assert!(
            path_match_score(
                "workspace",
                Path::new("crates/nexus-workspace-search/src/lib.rs")
            )
            .is_some(),
            "a parent directory token must match like mainstream quick-open pickers"
        );
        assert!(
            path_match_score(
                "drea",
                Path::new("dc4858629ab8_recreate_youtubeaudio_table_if_missing.py")
            )
            .is_none(),
            "scattered subsequences must not match"
        );
        assert!(path_match_score("func", Path::new("service.py")).is_none());

        let leaf = path_match_score("workspace", Path::new("crates/nexus-ui/src/workspace.rs"))
            .expect("leaf token");
        let directory = path_match_score(
            "workspace",
            Path::new("crates/nexus-workspace-search/src/lib.rs"),
        )
        .expect("directory token");
        assert!(
            leaf > directory,
            "file-name hits must rank above parent-directory hits: {leaf} vs {directory}"
        );

        let root = tempdir().expect("tempdir");
        fs::create_dir_all(root.path().join("app/features/summarization")).expect("mkdir");
        fs::write(
            root.path().join("app/features/summarization/service.py"),
            "print('no path-name match')\n",
        )
        .expect("write");
        fs::create_dir_all(root.path().join("docs/workspace_notes")).expect("mkdir");
        fs::write(
            root.path().join("docs/workspace_notes/readme.md"),
            "notes\n",
        )
        .expect("write");
        fs::write(root.path().join("workspace.rs"), "// helper\n").expect("write");

        let mut request =
            WorkspaceSearchRequest::interactive(root.path().to_path_buf(), "workspace");
        request.mode = WorkspaceSearchMode::Path;
        let (tx, rx) = flume::bounded(8);
        let mut sent = 0;
        let mut bytes = 0;
        let mut truncated = false;
        let state = scan_paths(
            &request,
            "workspace",
            Instant::now() + Duration::from_secs(1),
            &tx,
            &mut sent,
            &mut bytes,
            &mut truncated,
        );
        drop(tx);
        let paths = rx
            .into_iter()
            .flat_map(|batch| batch.matches)
            .map(|found| found.relative_path)
            .collect::<Vec<_>>();

        assert_eq!(state, SearchCompletionState::Completed);
        assert_eq!(
            paths,
            vec![
                PathBuf::from("workspace.rs"),
                PathBuf::from("docs/workspace_notes/readme.md"),
            ],
            "full-path matches are ranked and only files are offered"
        );
    }

    #[test]
    fn path_matching_normalizes_separators_in_query_and_path() {
        let windows_path = Path::new("crates\\nexus-app\\src\\main.rs");
        assert!(path_match_score("crates/ne", windows_path).is_some());
        assert!(path_match_score("crates\\ne", windows_path).is_some());
        assert!(path_match_score("main.rs", windows_path).is_some());
        assert!(path_match_score("crates/ne", Path::new("crates/nexus-app/src/main.rs")).is_some());
        assert!(path_match_score("zzz/nope", windows_path).is_none());
    }

    #[test]
    fn rg_json_parser_preserves_line_and_relative_path() {
        let line = r#"{"type":"match","data":{"path":{"text":"/tmp/ws/src/lib.rs"},"lines":{"text":"ContextGateway\n"},"line_number":7,"absolute_offset":0,"submatches":[{"match":{"text":"Context"},"start":0,"end":7}]}}"#;
        let found = parse_rg_match(Path::new("/tmp/ws"), line).expect("parse");
        assert_eq!(found.relative_path, PathBuf::from("src/lib.rs"));
        assert_eq!(found.line, Some(7));
        assert_eq!(found.column, Some(1));
    }
}
