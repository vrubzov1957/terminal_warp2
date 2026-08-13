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
const ZSH_META_BYTE: u8 = 0x83;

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
            .spawn(move || worker_loop(&receiver));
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

fn worker_loop(receiver: &Receiver<ShellHistoryJob>) {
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
        let Ok(contents) = fs::read(&path) else {
            continue;
        };
        // Shell history is a byte stream, not a Rust string. In particular zsh writes its
        // history in zsh's metafied representation, where Meta (0x83) escapes the next byte as
        // `byte ^ 0x20`. Decode the source format before UTF-8 validation; applying
        // `from_utf8_lossy` here permanently corrupts valid Cyrillic UTF-8 sequences.
        let parsed = parse_shell_history_bytes(source, &path, &contents);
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
        let path = resolve_history_path(path, home.as_deref());
        let shell = env::var_os("SHELL");
        result.push((history_source_for_histfile(&path, shell.as_deref()), path));
    }

    if let Some(home) = home {
        let zdotdir = env::var_os("ZDOTDIR").map(PathBuf::from).map_or_else(
            || home.clone(),
            |path| resolve_history_path(path, Some(&home)),
        );
        result.extend([
            (ShellHistorySource::Zsh, zdotdir.join(".zsh_history")),
            (ShellHistorySource::Zsh, zdotdir.join(".zshhistory")),
            (ShellHistorySource::Zsh, zdotdir.join(".zhistory")),
            (ShellHistorySource::Bash, home.join(".bash_history")),
        ]);
    }

    let mut seen = HashSet::new();
    result.retain(|(_, path)| seen.insert(path.clone()));
    result
}

fn history_source_for_histfile(path: &Path, shell: Option<&std::ffi::OsStr>) -> ShellHistorySource {
    let shell_name = shell
        .and_then(|shell| Path::new(shell).file_name())
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if shell_name == "zsh" {
        return ShellHistorySource::Zsh;
    }
    if shell_name == "bash" {
        return ShellHistorySource::Bash;
    }
    history_source_for_path(path)
}

fn history_source_for_path(path: &Path) -> ShellHistorySource {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name.contains("zsh") || name == ".zhistory" {
        ShellHistorySource::Zsh
    } else {
        ShellHistorySource::Bash
    }
}

fn resolve_history_path(path: PathBuf, home: Option<&Path>) -> PathBuf {
    let raw = path.to_string_lossy();
    if raw == "~" {
        return home.map_or(path, Path::to_path_buf);
    }
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = home
    {
        return home.join(rest);
    }
    if path.is_relative()
        && let Some(home) = home
    {
        return home.join(path);
    }
    path
}

#[must_use]
pub fn parse_shell_history_bytes(
    source: ShellHistorySource,
    path: &Path,
    contents: &[u8],
) -> Vec<ShellHistoryEntry> {
    match source {
        ShellHistorySource::Bash => parse_bash_history_bytes(path, contents),
        ShellHistorySource::Zsh => parse_zsh_history_bytes(path, contents),
    }
}

fn parse_bash_history_bytes(path: &Path, contents: &[u8]) -> Vec<ShellHistoryEntry> {
    contents
        .split(|byte| *byte == b'\n')
        .enumerate()
        .filter_map(|(index, raw)| {
            let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
            // Bash history follows the shell locale and has no zsh-style byte escaping. On
            // modern macOS that is UTF-8. A genuinely non-UTF-8 legacy record is skipped rather
            // than replacing bytes with U+FFFD and presenting a corrupted command as executable.
            let raw = std::str::from_utf8(raw).ok()?;
            if raw.starts_with('#') && raw[1..].chars().all(|character| character.is_ascii_digit())
            {
                return None;
            }
            history_entry(raw, ShellHistorySource::Bash, index + 1, path)
        })
        .collect()
}

fn parse_zsh_history_bytes(path: &Path, contents: &[u8]) -> Vec<ShellHistoryEntry> {
    // Decode each physical line independently. Keeping an empty physical line for an invalid
    // record preserves subsequent line numbers and, more importantly, prevents one malformed
    // legacy record from poisoning the rest of an otherwise valid history file.
    let mut decoded = String::with_capacity(contents.len());
    for raw in contents.split(|byte| *byte == b'\n') {
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        if let Some(unmetafied) = unmetafy_zsh(raw)
            && let Ok(line) = String::from_utf8(unmetafied)
        {
            decoded.push_str(&line);
        }
        decoded.push('\n');
    }
    parse_zsh_history(path, &decoded)
}

fn unmetafy_zsh(contents: &[u8]) -> Option<Vec<u8>> {
    let mut decoded = Vec::with_capacity(contents.len());
    let mut index = 0usize;
    while index < contents.len() {
        let byte = contents[index];
        if byte == ZSH_META_BYTE {
            let escaped = *contents.get(index + 1)?;
            decoded.push(escaped ^ 0x20);
            index += 2;
        } else {
            decoded.push(byte);
            index += 1;
        }
    }
    Some(decoded)
}

fn parse_zsh_history(path: &Path, contents: &str) -> Vec<ShellHistoryEntry> {
    let mut entries = Vec::new();
    let mut command = String::new();
    let mut command_line = 0usize;
    let mut continuation = false;

    for (index, raw) in contents.lines().enumerate() {
        let line_number = index + 1;
        let raw = raw.trim_matches('\0');
        let value = if continuation {
            raw
        } else {
            raw.strip_prefix(": ")
                .and_then(|value| value.split_once(';').map(|(_, command)| command))
                .unwrap_or(raw)
        };

        if command.is_empty() {
            command_line = line_number;
        } else {
            command.push('\n');
        }
        // With `EXTENDED_HISTORY`, zsh stores a logical newline as a trailing
        // backslash plus a physical newline. Restore that newline in the draft
        // instead of flattening it, because flattening can change shell semantics.
        let has_continuation = value.ends_with('\\') && !value.ends_with("\\\\");
        if has_continuation {
            command.push_str(value.strip_suffix('\\').unwrap_or(value));
            continuation = true;
            continue;
        }
        command.push_str(value);
        continuation = false;
        if let Some(entry) = history_entry(&command, ShellHistorySource::Zsh, command_line, path) {
            entries.push(entry);
        }
        command.clear();
    }

    if !command.is_empty()
        && let Some(entry) = history_entry(&command, ShellHistorySource::Zsh, command_line, path)
    {
        entries.push(entry);
    }
    entries
}

fn history_entry(
    raw: &str,
    source: ShellHistorySource,
    line_number: usize,
    path: &Path,
) -> Option<ShellHistoryEntry> {
    let command = raw.trim();
    if command.is_empty() || command.contains('\0') {
        return None;
    }
    Some(ShellHistoryEntry {
        command: command.to_owned(),
        source,
        line_number,
        path: path.to_path_buf(),
    })
}

fn history_score(command: &str, query: &str) -> i64 {
    if query.is_empty() {
        return 0;
    }
    let command = command.to_lowercase();
    if command == query {
        20_000
    } else if command.starts_with(query) {
        let command_len = i64::try_from(command.len()).unwrap_or(i64::MAX);
        15_000_i64.saturating_sub(command_len)
    } else if let Some(index) = command.find(query) {
        let index = i64::try_from(index).unwrap_or(i64::MAX);
        let command_len = i64::try_from(command.len()).unwrap_or(i64::MAX);
        10_000_i64.saturating_sub(index).saturating_sub(command_len)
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
        let entries = parse_shell_history_bytes(
            ShellHistorySource::Zsh,
            Path::new(".zsh_history"),
            b": 1720000000:0;git status\nplain command\n",
        );
        assert_eq!(entries[0].command, "git status");
        assert_eq!(entries[0].line_number, 1);
        assert_eq!(entries[1].command, "plain command");
    }

    #[test]
    fn skips_bash_timestamp_lines() {
        let entries = parse_shell_history_bytes(
            ShellHistorySource::Bash,
            Path::new(".bash_history"),
            b"#1720000000\ncargo test\n",
        );
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].command, "cargo test");
        assert_eq!(entries[0].line_number, 2);
    }
    #[test]
    fn restores_multiline_extended_zsh_history() {
        let entries = parse_shell_history_bytes(
            ShellHistorySource::Zsh,
            Path::new(".zsh_history"),
            b": 1720000000:0;printf '%s\\n' \\\nvalue\n",
        );
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].command, "printf '%s\\n' \nvalue");
        assert_eq!(entries[0].line_number, 1);
    }

    #[test]
    fn recognizes_common_zsh_history_names() {
        assert_eq!(
            history_source_for_path(Path::new("/Users/test/.zhistory")),
            ShellHistorySource::Zsh
        );
        assert_eq!(
            history_source_for_path(Path::new("/Users/test/.zsh_history")),
            ShellHistorySource::Zsh
        );
    }

    #[test]
    fn histfile_source_prefers_active_shell_over_custom_filename() {
        let path = Path::new("/tmp/.history");
        assert_eq!(
            history_source_for_histfile(path, Some(std::ffi::OsStr::new("/bin/zsh"))),
            ShellHistorySource::Zsh
        );
        assert_eq!(
            history_source_for_histfile(path, Some(std::ffi::OsStr::new("/bin/bash"))),
            ShellHistorySource::Bash
        );
    }

    #[test]
    fn decodes_zsh_metafied_cyrillic_before_utf8() {
        // `В` is UTF-8 D0 92. zsh stores the 0x92 byte as Meta (0x83), 0x92 ^ 0x20
        // (0xB2). Lossy UTF-8 decoding of D0 83 B2 produces exactly the observed `Ѓ�`.
        let mut bytes = b": 1720000000:0;uv run /Users/user/Desktop/".to_vec();
        bytes.extend_from_slice(&[0xD0, ZSH_META_BYTE, 0xB2]);
        bytes.extend_from_slice("алом/subtitles/".as_bytes());
        bytes.push(b'\n');

        let entries =
            parse_shell_history_bytes(ShellHistorySource::Zsh, Path::new(".zsh_history"), &bytes);
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].command,
            "uv run /Users/user/Desktop/Валом/subtitles/"
        );
        assert!(!entries[0].command.contains('�'));
    }

    #[test]
    fn decodes_zsh_metafied_soft_sign_without_replacement_character() {
        // `ь` is UTF-8 D1 8C; zsh metafication turns 8C into 83 AC. Decoding the
        // file as UTF-8 first would yield `у�`, matching the reported corruption.
        let bytes = [0xD1, ZSH_META_BYTE, 0xAC];
        assert_eq!(
            String::from_utf8(unmetafy_zsh(&bytes).unwrap()).unwrap(),
            "ь"
        );
    }

    #[test]
    fn skips_invalid_bash_record_without_corrupting_valid_utf8_neighbors() {
        let mut bytes = "echo Привет\n".as_bytes().to_vec();
        bytes.extend_from_slice(b"bad-");
        bytes.push(0xFF);
        bytes.extend_from_slice("-record\nprintf 'мир'\n".as_bytes());
        let entries =
            parse_shell_history_bytes(ShellHistorySource::Bash, Path::new(".bash_history"), &bytes);
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.command.as_str())
                .collect::<Vec<_>>(),
            vec!["echo Привет", "printf 'мир'"]
        );
    }

    #[test]
    fn malformed_trailing_zsh_meta_does_not_invent_replacement_text() {
        assert!(unmetafy_zsh(&[b'a', ZSH_META_BYTE]).is_none());
    }

    #[test]
    fn resolves_tilde_histfile_against_home() {
        assert_eq!(
            resolve_history_path(
                PathBuf::from("~/.hist/custom"),
                Some(Path::new("/Users/test"))
            ),
            PathBuf::from("/Users/test/.hist/custom")
        );
    }
}
