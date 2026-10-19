use crate::binary::ResolvedBinary;
use std::{
    env,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use wait_timeout::ChildExt as _;

const MAX_ARGUMENTS: usize = 4_096;
const MAX_ARGUMENT_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessRunRecord {
    pub binary_id: String,
    pub program: String,
    pub executable: String,
    pub arguments: Vec<String>,
    pub success: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub output_truncated: bool,
    pub duration: Duration,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ProcessError {
    #[error("command line is empty")]
    EmptyCommand,
    #[error(
        "shell operators and substitutions are not supported; pass argv through host.process.run"
    )]
    ShellSyntaxForbidden,
    #[error("command line contains an unterminated quote or escape")]
    UnterminatedCommand,
    #[error("process argument contains a NUL or newline")]
    InvalidArgument,
    #[error("process argument budget exceeded")]
    ArgumentBudgetExceeded,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub(crate) fn invoke_declared_binary(
    binary: &ResolvedBinary,
    arguments: &[String],
    cwd: &Path,
    timeout: Duration,
    output_limit: usize,
) -> Result<ProcessRunRecord, ProcessError> {
    validate_arguments(arguments)?;
    let raw = run_command_bounded(&binary.path, arguments, cwd, timeout, output_limit)?;
    Ok(ProcessRunRecord {
        binary_id: binary.id.clone(),
        program: binary.program.clone(),
        executable: binary.path.display().to_string(),
        arguments: arguments.to_vec(),
        success: raw.status_success && !raw.timed_out,
        exit_code: raw.exit_code,
        stdout: raw.stdout,
        stderr: raw.stderr,
        timed_out: raw.timed_out,
        output_truncated: raw.output_truncated,
        duration: raw.duration,
    })
}

pub(crate) fn parse_command_line(command: &str) -> Result<(String, Vec<String>), ProcessError> {
    if command.trim().is_empty() {
        return Err(ProcessError::EmptyCommand);
    }
    if command.len() > MAX_ARGUMENT_BYTES
        || command
            .chars()
            .any(|character| matches!(character, '\0' | '\n' | '\r'))
    {
        return Err(ProcessError::InvalidArgument);
    }
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut field_started = false;
    let mut characters = command.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\\' && quote != Some('\'') {
            let Some(next) = characters.peek().copied() else {
                return Err(ProcessError::UnterminatedCommand);
            };
            if next.is_whitespace()
                || matches!(
                    next,
                    '\\' | '\'' | '"' | ';' | '|' | '&' | '`' | '<' | '>' | '$'
                )
            {
                current.push(characters.next().expect("peeked character"));
            } else {
                current.push('\\');
            }
            field_started = true;
            continue;
        }
        if matches!(character, '\'' | '"') {
            if quote == Some(character) {
                quote = None;
            } else if quote.is_none() {
                quote = Some(character);
            } else {
                current.push(character);
            }
            field_started = true;
            continue;
        }
        if quote.is_none() && character.is_whitespace() {
            if field_started {
                fields.push(std::mem::take(&mut current));
                field_started = false;
                if fields.len() > MAX_ARGUMENTS.saturating_add(1) {
                    return Err(ProcessError::ArgumentBudgetExceeded);
                }
            }
            continue;
        }
        if quote.is_none() && matches!(character, ';' | '|' | '&' | '`' | '<' | '>') {
            return Err(ProcessError::ShellSyntaxForbidden);
        }
        if quote.is_none() && character == '$' {
            return Err(ProcessError::ShellSyntaxForbidden);
        }
        current.push(character);
        field_started = true;
    }
    if quote.is_some() {
        return Err(ProcessError::UnterminatedCommand);
    }
    if field_started {
        fields.push(current);
    }
    let Some((program, arguments)) = fields.split_first() else {
        return Err(ProcessError::EmptyCommand);
    };
    if program.is_empty() {
        return Err(ProcessError::EmptyCommand);
    }
    validate_arguments(arguments)?;
    Ok((program.clone(), arguments.to_vec()))
}

pub(crate) fn detect_network_targets(arguments: &[String]) -> Vec<String> {
    const SCHEMES: &[&str] = &[
        "http://", "https://", "ftp://", "ftps://", "sftp://", "tcp://", "udp://", "rtsp://",
        "rtmp://", "smb://", "nfs://", "ssh://",
    ];
    let mut targets = Vec::new();
    for value in argument_values(arguments) {
        let lower = value.to_ascii_lowercase();
        if SCHEMES.iter().any(|scheme| lower.starts_with(scheme))
            && !targets.iter().any(|known| known == value)
        {
            targets.push(value.to_owned());
        }
    }
    targets
}

pub(crate) fn path_like_arguments(arguments: &[String]) -> Vec<String> {
    argument_values(arguments)
        .filter(|value| {
            !value.is_empty()
                && !value.contains("://")
                && (value.starts_with('.')
                    || value.starts_with('~')
                    || value.starts_with('/')
                    || value.contains('/')
                    || value.contains('\\'))
        })
        .map(ToOwned::to_owned)
        .collect()
}

fn argument_values(arguments: &[String]) -> impl Iterator<Item = &str> {
    arguments.iter().map(|argument| {
        argument
            .strip_prefix("file://")
            .or_else(|| argument.split_once('=').map(|(_, value)| value))
            .unwrap_or(argument)
    })
}

fn validate_arguments(arguments: &[String]) -> Result<(), ProcessError> {
    if arguments.len() > MAX_ARGUMENTS {
        return Err(ProcessError::ArgumentBudgetExceeded);
    }
    let mut bytes = 0_usize;
    for argument in arguments {
        if argument.contains('\0') || argument.contains('\n') || argument.contains('\r') {
            return Err(ProcessError::InvalidArgument);
        }
        bytes = bytes.saturating_add(argument.len());
        if bytes > MAX_ARGUMENT_BYTES {
            return Err(ProcessError::ArgumentBudgetExceeded);
        }
    }
    Ok(())
}

pub(crate) struct BoundedCommandOutput {
    pub status_success: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub output_truncated: bool,
    pub duration: Duration,
}

pub(crate) fn run_command_bounded(
    executable: &Path,
    arguments: &[String],
    cwd: &Path,
    timeout: Duration,
    output_limit: usize,
) -> Result<BoundedCommandOutput, std::io::Error> {
    let started = Instant::now();
    // A skill command is bookkeeping from Nexus' point of view: it must never allocate its own
    // console window on Windows.
    let mut command = nexus_process::silent_command(executable);
    command
        .args(arguments)
        .current_dir(cwd)
        .env_clear()
        .env("LANG", "C.UTF-8")
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // The exact executable is already resolved. PATH is retained only for
    // platform launchers and tools that delegate to sibling executables; HOME,
    // credentials and temporary-directory variables are intentionally absent.
    copy_safe_environment(&mut command, "PATH");

    let mut child = command.spawn()?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| std::io::Error::other("child stdout pipe is unavailable"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| std::io::Error::other("child stderr pipe is unavailable"))?;
    let stdout_reader = thread::Builder::new()
        .name("host-skill-stdout".to_owned())
        .spawn(move || read_limited(stdout, output_limit))?;
    let stderr_reader = thread::Builder::new()
        .name("host-skill-stderr".to_owned())
        .spawn(move || read_limited(stderr, output_limit))?;

    let (status, timed_out) = if let Some(status) = child.wait_timeout(timeout)? {
        (status, false)
    } else {
        let _ = child.kill();
        (child.wait()?, true)
    };
    let (stdout_bytes, stdout_truncated) = stdout_reader
        .join()
        .map_err(|_| std::io::Error::other("stdout reader panicked"))??;
    let (stderr_bytes, stderr_truncated) = stderr_reader
        .join()
        .map_err(|_| std::io::Error::other("stderr reader panicked"))??;
    Ok(BoundedCommandOutput {
        status_success: status.success(),
        exit_code: status.code(),
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
        timed_out,
        output_truncated: stdout_truncated || stderr_truncated,
        duration: started.elapsed(),
    })
}

fn copy_safe_environment(command: &mut Command, name: &str) {
    if let Some(value) = env::var_os(name) {
        command.env(name, value);
    }
}

fn read_limited(mut reader: impl Read, limit: usize) -> Result<(Vec<u8>, bool), std::io::Error> {
    let mut output = Vec::with_capacity(limit.min(64 * 1024));
    let mut buffer = [0_u8; 16 * 1024];
    let mut truncated = false;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        let remaining = limit.saturating_sub(output.len());
        if remaining > 0 {
            output.extend_from_slice(&buffer[..read.min(remaining)]);
        }
        if read > remaining {
            truncated = true;
        }
    }
    Ok((output, truncated))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_parser_supports_quotes_without_using_a_shell() {
        let (program, arguments) =
            parse_command_line("example-tool -i 'a b.data' out.data").expect("parse");
        assert_eq!(program, "example-tool");
        assert_eq!(
            arguments,
            vec![
                "-i".to_owned(),
                "a b.data".to_owned(),
                "out.data".to_owned()
            ]
        );
    }

    #[test]
    fn command_parser_preserves_empty_arguments_and_windows_paths() {
        let (program, arguments) =
            parse_command_line(r#"example-tool "" "C:\Users\Name\file.txt""#).expect("parse");
        assert_eq!(program, "example-tool");
        assert_eq!(
            arguments,
            vec![String::new(), r"C:\Users\Name\file.txt".to_owned()]
        );
    }

    #[test]
    fn extracts_embedded_network_and_path_values() {
        let arguments = vec![
            "--source=https://example.invalid/file".to_owned(),
            "--output=../outside.data".to_owned(),
        ];
        assert_eq!(
            detect_network_targets(&arguments),
            vec!["https://example.invalid/file".to_owned()]
        );
        assert_eq!(
            path_like_arguments(&arguments),
            vec!["../outside.data".to_owned()]
        );
    }

    #[test]
    fn command_parser_rejects_shell_chaining() {
        assert!(matches!(
            parse_command_line("example-tool --version | first-line"),
            Err(ProcessError::ShellSyntaxForbidden)
        ));
    }
}
