use flume::{Receiver, Sender};
use nexus_domain::likely_concatenated_history_commands;
use std::{
    collections::HashSet,
    env, fs,
    io::Write,
    ops::Range,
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

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ShellHistoryRepairReport {
    pub scanned_files: usize,
    pub scanned_entries: usize,
    pub changed_files: usize,
    pub removed_entries: usize,
    pub skipped_files: usize,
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
enum ShellHistoryJob {
    Search {
        request: ShellHistoryRequest,
        result: Sender<Result<ShellHistoryResult, ShellHistoryError>>,
    },
    RepairLikelyConcatenated {
        result: Sender<Result<ShellHistoryRepairReport, ShellHistoryError>>,
    },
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
            .try_send(ShellHistoryJob::Search { request, result })
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => ShellHistoryError::Busy,
                flume::TrySendError::Disconnected(_) => ShellHistoryError::Unavailable,
            })?;
        Ok(receiver)
    }

    /// Repair local bash/zsh history files using the same conservative concatenation
    /// detector as the Nexus database. Symlinks, oversized files and files that change
    /// during analysis are skipped rather than rewritten unsafely.
    pub fn repair_likely_concatenated(
        &self,
    ) -> Result<Receiver<Result<ShellHistoryRepairReport, ShellHistoryError>>, ShellHistoryError>
    {
        let (result, receiver) = flume::bounded(1);
        self.sender
            .try_send(ShellHistoryJob::RepairLikelyConcatenated { result })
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
        match job {
            ShellHistoryJob::Search { request, result } => {
                let _ = result.send(Ok(search_files(&request)));
            }
            ShellHistoryJob::RepairLikelyConcatenated { result } => {
                let _ = result.send(Ok(repair_likely_concatenated_files()));
            }
        }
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

fn repair_likely_concatenated_files() -> ShellHistoryRepairReport {
    let mut report = ShellHistoryRepairReport::default();
    for (source, path) in candidate_files() {
        let Ok(link_metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if link_metadata.file_type().is_symlink() || !link_metadata.is_file() {
            report.skipped_files = report.skipped_files.saturating_add(1);
            continue;
        }
        if link_metadata.len() > MAX_HISTORY_FILE_BYTES {
            report.skipped_files = report.skipped_files.saturating_add(1);
            continue;
        }
        let Ok(contents) = fs::read(&path) else {
            report.skipped_files = report.skipped_files.saturating_add(1);
            continue;
        };
        report.scanned_files = report.scanned_files.saturating_add(1);
        let entries = parse_shell_history_bytes(source, &path, &contents);
        report.scanned_entries = report.scanned_entries.saturating_add(entries.len());
        let suspicious = likely_concatenated_history_commands(
            entries.iter().map(|entry| entry.command.as_str()),
        );
        if suspicious.is_empty() {
            continue;
        }
        let ranges = suspicious_record_ranges(source, &contents, &entries, &suspicious);
        if ranges.is_empty() {
            continue;
        }
        let cleaned = remove_byte_ranges(&contents, ranges);
        let removed = entries
            .iter()
            .filter(|entry| suspicious.contains(entry.command.trim()))
            .count();
        match replace_history_file_if_unchanged(&path, &link_metadata, &contents, &cleaned) {
            Ok(true) => {
                report.changed_files = report.changed_files.saturating_add(1);
                report.removed_entries = report.removed_entries.saturating_add(removed);
            }
            Ok(false) => {
                report.skipped_files = report.skipped_files.saturating_add(1);
                tracing::warn!(path = %path.display(), "shell history changed during repair; skipped rewrite");
            }
            Err(error) => {
                report.skipped_files = report.skipped_files.saturating_add(1);
                tracing::warn!(path = %path.display(), %error, "shell history repair rewrite failed");
            }
        }
    }
    report
}

fn suspicious_record_ranges(
    source: ShellHistorySource,
    contents: &[u8],
    entries: &[ShellHistoryEntry],
    suspicious: &std::collections::BTreeSet<String>,
) -> Vec<Range<usize>> {
    let lines = physical_line_ranges(contents);
    let mut ranges = Vec::new();
    for entry in entries {
        if !suspicious.contains(entry.command.trim()) || entry.line_number == 0 {
            continue;
        }
        let mut start_line = entry.line_number - 1;
        let mut end_line = start_line;
        match source {
            ShellHistorySource::Bash => {
                if start_line > 0 {
                    let previous = trim_line_ending(&contents[lines[start_line - 1].clone()]);
                    if let Some(timestamp) = previous.strip_prefix(b"#")
                        && timestamp.iter().all(u8::is_ascii_digit)
                    {
                        start_line -= 1;
                    }
                }
            }
            ShellHistorySource::Zsh => {
                while end_line + 1 < lines.len()
                    && zsh_physical_line_continues(&contents[lines[end_line].clone()])
                {
                    end_line += 1;
                }
            }
        }
        let Some(start) = lines.get(start_line).map(|range| range.start) else {
            continue;
        };
        let Some(end) = lines.get(end_line).map(|range| range.end) else {
            continue;
        };
        ranges.push(start..end);
    }
    merge_ranges(ranges)
}

fn physical_line_ranges(contents: &[u8]) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0usize;
    for (index, byte) in contents.iter().enumerate() {
        if *byte == b'\n' {
            ranges.push(start..index + 1);
            start = index + 1;
        }
    }
    if start < contents.len() {
        ranges.push(start..contents.len());
    }
    ranges
}

fn trim_line_ending(mut line: &[u8]) -> &[u8] {
    if let Some(value) = line.strip_suffix(b"\n") {
        line = value;
    }
    line.strip_suffix(b"\r").unwrap_or(line)
}

fn zsh_physical_line_continues(raw: &[u8]) -> bool {
    let raw = trim_line_ending(raw);
    let Some(decoded) = unmetafy_zsh(raw) else {
        return false;
    };
    let Ok(decoded) = std::str::from_utf8(&decoded) else {
        return false;
    };
    decoded.ends_with('\\') && !decoded.ends_with("\\\\")
}

fn merge_ranges(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        if let Some(last) = merged.last_mut()
            && range.start <= last.end
        {
            last.end = last.end.max(range.end);
        } else {
            merged.push(range);
        }
    }
    merged
}

fn remove_byte_ranges(contents: &[u8], ranges: Vec<Range<usize>>) -> Vec<u8> {
    let removed = ranges
        .iter()
        .map(|range| range.end.saturating_sub(range.start))
        .sum::<usize>();
    let mut cleaned = Vec::with_capacity(contents.len().saturating_sub(removed));
    let mut cursor = 0usize;
    for range in ranges {
        if range.start > cursor {
            cleaned.extend_from_slice(&contents[cursor..range.start]);
        }
        cursor = cursor.max(range.end);
    }
    cleaned.extend_from_slice(&contents[cursor..]);
    cleaned
}

fn replace_history_file_if_unchanged(
    path: &Path,
    original: &fs::Metadata,
    original_contents: &[u8],
    replacement: &[u8],
) -> std::io::Result<bool> {
    let current = fs::symlink_metadata(path)?;
    if current.file_type().is_symlink()
        || current.len() != original.len()
        || current.modified().ok() != original.modified().ok()
    {
        return Ok(false);
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("history");
    let mut counter = 0u32;
    let (temporary_path, mut temporary) = loop {
        let candidate = parent.join(format!(
            ".{file_name}.nexus-repair-{}-{counter}",
            std::process::id()
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => break (candidate, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                counter = counter.saturating_add(1);
            }
            Err(error) => return Err(error),
        }
    };
    let result = (|| {
        temporary.set_permissions(original.permissions())?;
        temporary.write_all(replacement)?;
        temporary.sync_all()?;
        drop(temporary);
        let current = fs::symlink_metadata(path)?;
        if current.file_type().is_symlink()
            || current.len() != original.len()
            || current.modified().ok() != original.modified().ok()
        {
            return Ok(false);
        }
        // Metadata granularity can be coarse enough for a shell to append and restore the
        // same length/mtime while the scan is running. Compare bytes immediately before the
        // rename so changes already visible at replacement time cause a safe skip.
        if fs::read(path)? != original_contents {
            return Ok(false);
        }
        fs::rename(&temporary_path, path)?;
        // Best-effort directory sync makes the atomic replacement durable across a crash on
        // filesystems that require the containing directory entry to be flushed separately.
        if let Ok(directory) = fs::File::open(parent) {
            let _ = directory.sync_all();
        }
        Ok(true)
    })();
    if temporary_path.exists() {
        let _ = fs::remove_file(&temporary_path);
    }
    result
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
    fn repair_ranges_remove_glued_bash_command_and_its_timestamp_only() {
        let path = Path::new(".bash_history");
        let bytes = b"#1720000000\njust dev\n#1720000001\njust devjust dev\n#1720000002\necho ok\n";
        let entries = parse_shell_history_bytes(ShellHistorySource::Bash, path, bytes);
        let suspicious = likely_concatenated_history_commands(
            entries.iter().map(|entry| entry.command.as_str()),
        );
        let ranges =
            suspicious_record_ranges(ShellHistorySource::Bash, bytes, &entries, &suspicious);
        let cleaned = remove_byte_ranges(bytes, ranges);
        assert_eq!(cleaned, b"#1720000000\njust dev\n#1720000002\necho ok\n");
    }

    #[test]
    fn repair_ranges_preserve_neighboring_multiline_zsh_records() {
        let path = Path::new(".zsh_history");
        let bytes = b": 1720000000:0;just dev\n: 1720000001:0;just devjust dev\n: 1720000002:0;printf one \\\ncontinued\n";
        let entries = parse_shell_history_bytes(ShellHistorySource::Zsh, path, bytes);
        let suspicious = likely_concatenated_history_commands(
            entries.iter().map(|entry| entry.command.as_str()),
        );
        let ranges =
            suspicious_record_ranges(ShellHistorySource::Zsh, bytes, &entries, &suspicious);
        let cleaned = remove_byte_ranges(bytes, ranges);
        assert_eq!(
            cleaned,
            b": 1720000000:0;just dev\n: 1720000002:0;printf one \\\ncontinued\n"
        );
    }

    #[test]
    fn decodes_zsh_metafied_cyrillic_before_utf8() {
        // `В` is UTF-8 D0 92. zsh stores the 0x92 byte as Meta (0x83), 0x92 ^ 0x20
        // (0xB2). Lossy UTF-8 decoding of D0 83 B2 produces exactly the observed `Ѓ�`.
        let mut bytes = b": 1720000000:0;uv run /Users/example/Desktop/".to_vec();
        bytes.extend_from_slice(&[0xD0, ZSH_META_BYTE, 0xB2]);
        bytes.extend_from_slice("идео/subtitles/".as_bytes());
        bytes.push(b'\n');

        let entries =
            parse_shell_history_bytes(ShellHistorySource::Zsh, Path::new(".zsh_history"), &bytes);
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].command,
            "uv run /Users/example/Desktop/Видео/subtitles/"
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
