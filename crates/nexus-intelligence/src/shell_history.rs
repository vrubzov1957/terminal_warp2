use flume::{Receiver, Sender};
use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
    thread,
};
use thiserror::Error;

const REQUEST_QUEUE_CAPACITY: usize = 16;
const MAX_HISTORY_FILE_BYTES: u64 = 32 * 1024 * 1024;
const DEFAULT_LIMIT: usize = 80;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ShellHistorySource {
    Bash,
    Zsh,
}

impl ShellHistorySource {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Bash => "bash",
            Self::Zsh => "zsh",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShellHistoryEntry {
    pub command: String,
    pub source: ShellHistorySource,
    pub line_number: usize,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct ShellHistoryRequest {
    pub generation: u64,
    pub query: String,
    pub limit: usize,
}

impl Default for ShellHistoryRequest {
    fn default() -> Self {
        Self {
            generation: 0,
            query: String::new(),
            limit: DEFAULT_LIMIT,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ShellHistoryResult {
    pub generation: u64,
    pub entries: Vec<ShellHistoryEntry>,
    pub truncated: bool,
}

#[derive(Debug, Error)]
pub enum ShellHistoryError {
    #[error("shell history worker is unavailable")]
    Unavailable,
    #[error("shell history request queue is full")]
    Busy,
}

#[derive(Clone, Debug)]
pub struct ShellHistoryService {
    sender: Sender<ShellHistoryJob>,
}

#[derive(Debug)]
struct ShellHistoryJob {
    request: ShellHistoryRequest,
    result: Sender<Result<ShellHistoryResult, ShellHistoryError>>,
}

impl ShellHistoryService {
    #[must_use]
    pub fn new() -> Self {
        let (sender, receiver) = flume::bounded::<ShellHistoryJob>(REQUEST_QUEUE_CAPACITY);
        let _ = thread::Builder::new()
            .name("nexus-shell-history".to_owned())
            .spawn(move || worker_loop(receiver));
        Self { sender }
    }

    pub fn search(
        &self,
        request: ShellHistoryRequest,
    ) -> Result<Receiver<Result<ShellHistoryResult, ShellHistoryError>>, ShellHistoryError> {
        let (result, receiver) = flume::bounded(1);
        self.sender
            .try_send(ShellHistoryJob { request, result })
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => ShellHistoryError::Busy,
                flume::TrySendError::Disconnected(_) => ShellHistoryError::Unavailable,
            })?;
        Ok(receiver)
    }
}

impl Default for ShellHistoryService {
    fn default() -> Self {
        Self::new()
    }
}

fn worker_loop(receiver: Receiver<ShellHistoryJob>) {
    while let Ok(job) = receiver.recv() {
        let result = search_files(&job.request);
        let _ = job.result.send(Ok(result));
    }
}

fn search_files(request: &ShellHistoryRequest) -> ShellHistoryResult {
    let query = request.query.trim().to_lowercase();
    let limit = request.limit.clamp(1, 500);
    let mut entries = Vec::new();
    let mut truncated = false;

    for (source, path) in candidate_files() {
        let Ok(metadata) = fs::metadata(&path) else {
            continue;
        };
        if metadata.len() > MAX_HISTORY_FILE_BYTES {
            truncated = true;
            continue;
        }
        let Ok(contents) = fs::read_to_string(&path) else {
            continue;
        };
        let parsed = parse_history(source, &path, &contents);
        for entry in parsed.into_iter().rev() {
            if likely_sensitive(&entry.command) {
                continue;
            }
            if query.is_empty() || entry.command.to_lowercase().contains(&query) {
                entries.push(entry);
                if entries.len() >= limit.saturating_mul(3) {
                    break;
                }
            }
        }
    }

    entries.sort_by(|left, right| {
        history_score(&right.command, &query)
            .cmp(&history_score(&left.command, &query))
            .then_with(|| right.line_number.cmp(&left.line_number))
    });
    let mut seen = HashSet::new();
    entries.retain(|entry| seen.insert((entry.source, entry.command.trim().to_owned())));
    entries.truncate(limit);

    ShellHistoryResult {
        generation: request.generation,
        entries,
        truncated,
    }
}

fn candidate_files() -> Vec<(ShellHistorySource, PathBuf)> {
    let mut result = Vec::new();
    let home = env::var_os("HOME").map(PathBuf::from);

    if let Some(path) = env::var_os("HISTFILE").map(PathBuf::from) {
        let source = if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.contains("zsh"))
        {
            ShellHistorySource::Zsh
        } else {
            ShellHistorySource::Bash
        };
        result.push((source, path));
    }

    if let Some(home) = home {
        let zdotdir = env::var_os("ZDOTDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.clone());
        result.extend([
            (ShellHistorySource::Zsh, zdotdir.join(".zsh_history")),
            (ShellHistorySource::Zsh, zdotdir.join(".zshhistory")),
            (ShellHistorySource::Bash, home.join(".bash_history")),
        ]);
    }

    let mut seen = HashSet::new();
    result.retain(|(_, path)| seen.insert(path.clone()));
    result
}

fn parse_history(
    source: ShellHistorySource,
    path: &Path,
    contents: &str,
) -> Vec<ShellHistoryEntry> {
    contents
        .lines()
        .enumerate()
        .filter_map(|(index, raw)| {
            let command = match source {
                ShellHistorySource::Bash => {
                    if raw.starts_with('#')
                        && raw[1..].chars().all(|character| character.is_ascii_digit())
                    {
                        return None;
                    }
                    raw
                }
                ShellHistorySource::Zsh => raw
                    .strip_prefix(": ")
                    .and_then(|value| value.split_once(';').map(|(_, command)| command))
                    .unwrap_or(raw),
            }
            .trim();
            if command.is_empty() || command.contains('\0') {
                return None;
            }
            Some(ShellHistoryEntry {
                command: command.to_owned(),
                source,
                line_number: index + 1,
                path: path.to_path_buf(),
            })
        })
        .collect()
}

fn history_score(command: &str, query: &str) -> i64 {
    if query.is_empty() {
        return 0;
    }
    let command = command.to_lowercase();
    if command == query {
        20_000
    } else if command.starts_with(query) {
        15_000 - command.len() as i64
    } else if let Some(index) = command.find(query) {
        10_000 - index as i64 - command.len() as i64
    } else {
        0
    }
}

fn likely_sensitive(command: &str) -> bool {
    let lower = command.to_lowercase();
    [
        "--password",
        "--passwd",
        "--token",
        "--api-key",
        "--api_key",
        "authorization:",
        "bearer ",
        "private key",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_extended_zsh_history() {
        let entries = parse_history(
            ShellHistorySource::Zsh,
            Path::new(".zsh_history"),
            ": 1720000000:0;git status\nplain command\n",
        );
        assert_eq!(entries[0].command, "git status");
        assert_eq!(entries[0].line_number, 1);
        assert_eq!(entries[1].command, "plain command");
    }

    #[test]
    fn skips_bash_timestamp_lines() {
        let entries = parse_history(
            ShellHistorySource::Bash,
            Path::new(".bash_history"),
            "#1720000000\ncargo test\n",
        );
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].command, "cargo test");
        assert_eq!(entries[0].line_number, 2);
    }
}
