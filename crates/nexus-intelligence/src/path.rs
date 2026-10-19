use nexus_domain::{ByteRange, ShellFamily};
use serde::{Deserialize, Serialize};
use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use thiserror::Error;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathValidationState {
    ExistingFile,
    ExistingDirectory,
    ExistingExecutable,
    ExistingSymlink,
    BrokenSymlink,
    PermissionDenied,
    NotFound,
    TimedOut,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PathToken {
    pub range: ByteRange,
    pub raw: String,
    pub expanded: Option<PathBuf>,
    pub explicit_directory: Option<PathBuf>,
    pub probable: bool,
}

#[derive(Clone, Debug)]
pub struct PathDecoration {
    pub range: ByteRange,
    pub state: PathValidationState,
    pub resolved: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct QuoteContext {
    pub inside_single_quotes: bool,
    pub inside_double_quotes: bool,
    pub append_separator: bool,
}

#[derive(Debug, Error)]
pub enum QuoteError {
    #[error("path contains a NUL byte")]
    Nul,
    #[error("paths containing a newline are not accepted by the native picker")]
    Newline,
    #[error("shell family is not supported for native path quoting")]
    UnsupportedShell,
}

pub trait ShellQuoter: Send + Sync {
    fn quote_path(&self, path: &OsStr, context: QuoteContext) -> Result<String, QuoteError>;

    fn join_multiple(
        &self,
        paths: &[OsString],
        context: QuoteContext,
    ) -> Result<String, QuoteError> {
        paths
            .iter()
            .map(|path| self.quote_path(path, context))
            .collect::<Result<Vec<_>, _>>()
            .map(|values| values.join(" "))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PosixShellQuoter;

impl ShellQuoter for PosixShellQuoter {
    fn quote_path(&self, path: &OsStr, context: QuoteContext) -> Result<String, QuoteError> {
        let value = path.to_string_lossy();
        if value.contains('\0') {
            return Err(QuoteError::Nul);
        }
        if value.contains('\n') || value.contains('\r') {
            return Err(QuoteError::Newline);
        }
        let mut value = value.into_owned();
        if context.append_separator && !value.ends_with('/') {
            value.push('/');
        }
        if context.inside_single_quotes {
            return Ok(value.replace('\'', "'\\''"));
        }
        if context.inside_double_quotes {
            return Ok(value
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('$', "\\$")
                .replace('`', "\\`"));
        }
        if value.chars().all(|ch| {
            ch.is_ascii_alphanumeric()
                || matches!(ch, '/' | '.' | '_' | '-' | ':' | '@' | '+' | ',')
        }) {
            return Ok(value);
        }
        Ok(format!("'{}'", value.replace('\'', "'\\''")))
    }
}

#[must_use]
pub fn quoter_for(shell: ShellFamily) -> Option<Box<dyn ShellQuoter>> {
    match shell {
        ShellFamily::Zsh | ShellFamily::Bash | ShellFamily::Unknown => {
            Some(Box::new(PosixShellQuoter))
        }
        // No POSIX quoter for fish, PowerShell or cmd.exe. An unknown Windows executable must
        // never receive POSIX quoting, so `Unknown` is handled by the POSIX arm only for
        // backwards compatibility with existing macOS callers.
        ShellFamily::Fish | ShellFamily::PowerShell | ShellFamily::Cmd => None,
    }
}

fn extract_path_tokens_with_cursor_policy(
    buffer: &str,
    cursor_byte: usize,
    cwd: Option<&Path>,
    safe_env_expansion: bool,
    include_cursor_token: bool,
) -> Vec<PathToken> {
    tokenize_shell_like(buffer)
        .into_iter()
        .filter_map(|range| {
            let raw = buffer.get(range.start..range.end)?.to_owned();
            let probable = looks_like_path(&raw)
                || include_cursor_token && range.start <= cursor_byte && cursor_byte <= range.end;
            if !probable {
                return None;
            }
            let expanded = expand_safe_path(&raw, cwd, safe_env_expansion);
            let explicit_directory = token_directory(&raw, cwd, safe_env_expansion);
            Some(PathToken {
                range,
                raw,
                expanded,
                explicit_directory,
                probable,
            })
        })
        .collect()
}

/// Extract path candidates for cursor-driven completion/navigation.
///
/// The token under the cursor is intentionally returned even before it looks path-like so
/// completion can offer files while the user is still typing a bare relative name. Semantic
/// path highlighting must use [`extract_path_highlight_tokens`] instead.
#[must_use]
pub fn extract_path_tokens(
    buffer: &str,
    cursor_byte: usize,
    cwd: Option<&Path>,
    safe_env_expansion: bool,
) -> Vec<PathToken> {
    extract_path_tokens_with_cursor_policy(buffer, cursor_byte, cwd, safe_env_expansion, true)
}

/// Extract only lexically path-like tokens for semantic foreground validation.
///
/// Unlike completion, highlighting must never reinterpret the active command/argument merely
/// because the cursor sits inside it. That would schedule filesystem work for every keypress and
/// could let a `NotFound` path result override an otherwise valid command prefix.
#[must_use]
pub fn extract_path_highlight_tokens(
    buffer: &str,
    cwd: Option<&Path>,
    safe_env_expansion: bool,
) -> Vec<PathToken> {
    extract_path_tokens_with_cursor_policy(buffer, usize::MAX, cwd, safe_env_expansion, false)
}

#[must_use]
pub fn token_at_cursor(
    buffer: &str,
    cursor_byte: usize,
    cwd: Option<&Path>,
    safe_env_expansion: bool,
) -> Option<PathToken> {
    extract_path_tokens(buffer, cursor_byte, cwd, safe_env_expansion)
        .into_iter()
        .find(|token| token.range.start <= cursor_byte && cursor_byte <= token.range.end)
}

#[must_use]
pub fn validate_path(path: &Path, deadline: Instant) -> PathValidationState {
    if Instant::now() >= deadline {
        return PathValidationState::TimedOut;
    }
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return if path.exists() {
                    PathValidationState::ExistingSymlink
                } else {
                    PathValidationState::BrokenSymlink
                };
            }
            if metadata.is_dir() {
                PathValidationState::ExistingDirectory
            } else if metadata.is_file() {
                if is_executable(&metadata) {
                    PathValidationState::ExistingExecutable
                } else {
                    PathValidationState::ExistingFile
                }
            } else {
                PathValidationState::Unknown
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => PathValidationState::NotFound,
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            PathValidationState::PermissionDenied
        }
        Err(_) => PathValidationState::Unknown,
    }
}

#[must_use]
pub fn validate_tokens(tokens: &[PathToken], timeout: Duration) -> Vec<PathDecoration> {
    let started = Instant::now();
    tokens
        .iter()
        .map(|token| {
            let deadline = started + timeout;
            let state = token
                .expanded
                .as_deref()
                .map_or(PathValidationState::Unknown, |path| {
                    validate_path(path, deadline)
                });
            PathDecoration {
                range: token.range,
                state,
                resolved: token.expanded.clone(),
            }
        })
        .collect()
}

fn tokenize_shell_like(buffer: &str) -> Vec<ByteRange> {
    let mut ranges = Vec::new();
    let mut start = None;
    let mut quote = None;
    let mut escaped = false;
    for (index, ch) in buffer.char_indices() {
        if escaped {
            escaped = false;
            start.get_or_insert(index);
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escaped = true;
            start.get_or_insert(index);
            continue;
        }
        if matches!(ch, '\'' | '"') {
            start.get_or_insert(index);
            quote = if quote == Some(ch) {
                None
            } else if quote.is_none() {
                Some(ch)
            } else {
                quote
            };
            continue;
        }
        if quote.is_none() && (ch.is_whitespace() || matches!(ch, '|' | ';' | '&' | '<' | '>')) {
            if let Some(token_start) = start.take() {
                ranges.push(ByteRange::new(token_start, index));
            }
        } else {
            start.get_or_insert(index);
        }
    }
    if let Some(token_start) = start {
        ranges.push(ByteRange::new(token_start, buffer.len()));
    }
    ranges
}

/// `\` is a path separator only on Windows. On Unix it introduces an escape sequence and may
/// be part of a filename, so recognizing it as a separator there would change long-standing
/// behavior; every use below is therefore Windows-gated.
fn is_windows_separator(character: char) -> bool {
    cfg!(windows) && character == '\\'
}

fn contains_windows_separator(value: &str) -> bool {
    value.chars().any(is_windows_separator)
}

/// A Windows drive path (`C:\…`, `C:/…`) or a UNC path (`\\server\share`).
fn is_windows_absolute_path(value: &str) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let mut chars = value.chars();
    if let (Some(drive), Some(':')) = (chars.next(), chars.next()) {
        return drive.is_ascii_alphabetic();
    }
    value.starts_with("\\\\")
}

fn looks_like_path(raw: &str) -> bool {
    let unquoted = strip_outer_quotes(raw);
    if unquoted.starts_with('/')
        || unquoted.starts_with("./")
        || unquoted.starts_with("../")
        || unquoted.starts_with("~/")
        || (cfg!(windows) && unquoted.starts_with("~\\"))
        || is_windows_absolute_path(unquoted)
    {
        return true;
    }
    if !(unquoted.contains('/') || contains_windows_separator(unquoted)) || unquoted.contains("://")
    {
        return false;
    }

    // A bare slash somewhere inside an arbitrary quoted program/script body is not enough to
    // schedule filesystem validation. Keep relative paths (including quoted paths with spaces)
    // eligible, but reject common shell/program punctuation that strongly indicates code rather
    // than a path. Semantic path highlighting is conservative: a false negative stays neutral.
    !unquoted.chars().any(|ch| {
        matches!(
            ch,
            ';' | '|' | '&' | '<' | '>' | '(' | ')' | '{' | '}' | '\n' | '\r'
        )
    })
}

fn expand_safe_path(raw: &str, cwd: Option<&Path>, safe_env_expansion: bool) -> Option<PathBuf> {
    let mut value = unescape_conservative(strip_outer_quotes(raw))?;
    if contains_unsafe_expansion(&value) {
        return None;
    }
    let home_relative = value.strip_prefix("~/").or_else(|| {
        if cfg!(windows) {
            value.strip_prefix("~\\")
        } else {
            None
        }
    });
    if let Some(rest) = home_relative {
        let home = env::var_os("HOME")?;
        value = PathBuf::from(home)
            .join(rest)
            .to_string_lossy()
            .into_owned();
    } else if value == "~" {
        value = env::var_os("HOME")?.to_string_lossy().into_owned();
    }
    if safe_env_expansion {
        value = expand_simple_environment(&value)?;
    } else if value.contains('$') {
        return None;
    }
    let path = PathBuf::from(value);
    if path.is_absolute() {
        Some(path)
    } else {
        cwd.map(|cwd| cwd.join(path))
    }
}

fn token_directory(raw: &str, cwd: Option<&Path>, safe_env_expansion: bool) -> Option<PathBuf> {
    let expanded = expand_safe_path(raw, cwd, safe_env_expansion)?;
    if raw.ends_with('/') || raw.chars().next_back().is_some_and(is_windows_separator) {
        return Some(expanded);
    }
    expanded.parent().map(Path::to_path_buf)
}

fn strip_outer_quotes(value: &str) -> &str {
    if value.len() >= 2 {
        let bytes = value.as_bytes();
        if matches!(
            (bytes[0], bytes[value.len() - 1]),
            (b'\'', b'\'') | (b'"', b'"')
        ) {
            return &value[1..value.len() - 1];
        }
    }
    value
}

fn unescape_conservative(value: &str) -> Option<String> {
    let mut result = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if is_windows_separator(ch) {
                // On Windows a backslash separates path components rather than escaping the next
                // character; keeping it verbatim is what lets drive/UNC paths survive expansion.
                result.push(ch);
            } else {
                let next = chars.next()?;
                result.push(next);
            }
        } else {
            result.push(ch);
        }
    }
    Some(result)
}

fn contains_unsafe_expansion(value: &str) -> bool {
    value.contains("$(")
        || value.contains('`')
        || value.contains("<(")
        || value.contains(">(")
        || value.contains("$((")
        || value.contains('*')
        || value.contains('?')
        || value.contains('[')
        || value.contains(']')
}

fn expand_simple_environment(value: &str) -> Option<String> {
    let mut output = String::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'$' {
            let ch = value[index..].chars().next()?;
            output.push(ch);
            index += ch.len_utf8();
            continue;
        }
        if index + 1 >= bytes.len() {
            output.push('$');
            break;
        }
        let (name, consumed) = if bytes[index + 1] == b'{' {
            let end = value[index + 2..].find('}')? + index + 2;
            (&value[index + 2..end], end - index + 1)
        } else {
            let mut end = index + 1;
            while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                end += 1;
            }
            if end == index + 1 {
                output.push('$');
                index += 1;
                continue;
            }
            (&value[index + 1..end], end - index)
        };
        if !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return None;
        }
        let variable = env::var_os(name)?;
        output.push_str(&variable.to_string_lossy());
        index += consumed;
    }
    Some(output)
}

#[cfg(unix)]
fn is_executable(metadata: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_metadata: &fs::Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_substitution_is_never_expanded() {
        assert!(expand_safe_path("$(pwd)/secret", Some(Path::new("/tmp")), true).is_none());
    }

    #[test]
    fn semantic_path_extraction_ignores_script_literals_with_slashes() {
        let buffer = r#"python3 -c "print('64 MB/s'); value=(64/2)""#;
        assert!(extract_path_highlight_tokens(buffer, None, false).is_empty());
    }

    #[test]
    fn semantic_path_extraction_keeps_quoted_relative_paths_with_spaces() {
        let buffer = r#"cat "reports/today result.txt""#;
        let tokens = extract_path_highlight_tokens(buffer, None, false);
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].raw, r#""reports/today result.txt""#);
    }

    #[test]
    fn semantic_path_extraction_ignores_plain_cursor_token() {
        let completion = extract_path_tokens("freebuff", 8, Some(Path::new("/tmp")), true);
        assert_eq!(completion.len(), 1);
        assert_eq!(completion[0].raw, "freebuff");

        let semantic = extract_path_highlight_tokens("freebuff", Some(Path::new("/tmp")), true);
        assert!(semantic.is_empty());
    }

    #[test]
    fn semantic_path_extraction_keeps_explicit_paths_only() {
        let tokens = extract_path_highlight_tokens(
            "uv run summaries ./subtitles/ --modes default#mistral",
            Some(Path::new("/repo")),
            true,
        );
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].raw, "./subtitles/");
        assert_eq!(tokens[0].expanded, Some(PathBuf::from("/repo/subtitles")));
    }

    #[test]
    fn semantic_path_validation_reports_existing_directory() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock after Unix epoch")
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "nexus-semantic-path-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).expect("create semantic path fixture");

        let buffer = directory.to_string_lossy().into_owned();
        let tokens = extract_path_highlight_tokens(&buffer, None, true);
        assert_eq!(tokens.len(), 1);
        let decorations = validate_tokens(&tokens, Duration::from_millis(100));
        assert_eq!(decorations.len(), 1);
        assert_eq!(decorations[0].state, PathValidationState::ExistingDirectory);

        fs::remove_dir_all(directory).expect("remove semantic path fixture");
    }

    #[test]
    fn posix_quoter_handles_spaces_and_quotes() {
        let quoter = PosixShellQuoter;
        assert_eq!(
            quoter
                .quote_path(OsStr::new("a b'c"), QuoteContext::default())
                .expect("quote"),
            "'a b'\\''c'"
        );
    }

    #[test]
    fn token_at_cursor_resolves_explicit_directory() {
        let token =
            token_at_cursor("cat ./src/ut", 12, Some(Path::new("/repo")), true).expect("token");
        assert_eq!(token.explicit_directory, Some(PathBuf::from("/repo/src")));
    }
}

const PATH_WORKER_COUNT: usize = 4;
const PATH_REQUEST_CAPACITY: usize = 64;

#[derive(Clone, Debug)]
pub struct PathValidationRequest {
    pub session_id: nexus_domain::SessionId,
    pub generation: u64,
    pub tokens: Vec<PathToken>,
    pub timeout: Duration,
    pub cancellation: crate::CancellationToken,
}

#[derive(Clone, Debug)]
pub struct PathValidationBatch {
    pub session_id: nexus_domain::SessionId,
    pub generation: u64,
    pub decorations: Vec<PathDecoration>,
}

#[derive(Clone)]
pub struct PathIntelligenceService {
    sender: flume::Sender<(PathValidationRequest, flume::Sender<PathValidationBatch>)>,
}

impl std::fmt::Debug for PathIntelligenceService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PathIntelligenceService")
            .finish_non_exhaustive()
    }
}

impl Default for PathIntelligenceService {
    fn default() -> Self {
        let (sender, receiver) = flume::bounded::<(
            PathValidationRequest,
            flume::Sender<PathValidationBatch>,
        )>(PATH_REQUEST_CAPACITY);
        for index in 0..PATH_WORKER_COUNT {
            let receiver = receiver.clone();
            std::thread::Builder::new()
                .name(format!("nexus-path-{index}"))
                .spawn(move || {
                    while let Ok((request, response)) = receiver.recv() {
                        if request.cancellation.is_cancelled() {
                            continue;
                        }
                        let started = Instant::now();
                        let deadline = started + request.timeout;
                        let mut decorations = Vec::with_capacity(request.tokens.len());
                        for token in &request.tokens {
                            if request.cancellation.is_cancelled() {
                                break;
                            }
                            let state = token
                                .expanded
                                .as_deref()
                                .map_or(PathValidationState::Unknown, |path| {
                                    validate_path(path, deadline)
                                });
                            decorations.push(PathDecoration {
                                range: token.range,
                                state,
                                resolved: token.expanded.clone(),
                            });
                            if Instant::now() >= deadline {
                                for remaining in request.tokens.iter().skip(decorations.len()) {
                                    decorations.push(PathDecoration {
                                        range: remaining.range,
                                        state: PathValidationState::TimedOut,
                                        resolved: remaining.expanded.clone(),
                                    });
                                }
                                break;
                            }
                        }
                        let _ = response.try_send(PathValidationBatch {
                            session_id: request.session_id,
                            generation: request.generation,
                            decorations,
                        });
                    }
                })
                .expect("spawn path intelligence worker");
        }
        Self { sender }
    }
}

impl PathIntelligenceService {
    pub fn validate(
        &self,
        request: PathValidationRequest,
    ) -> Result<flume::Receiver<PathValidationBatch>, flume::TrySendError<()>> {
        let (tx, rx) = flume::bounded(1);
        self.sender
            .try_send((request, tx))
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => flume::TrySendError::Full(()),
                flume::TrySendError::Disconnected(_) => flume::TrySendError::Disconnected(()),
            })?;
        Ok(rx)
    }
}
