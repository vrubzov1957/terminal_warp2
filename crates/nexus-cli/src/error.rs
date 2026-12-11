//! Stable CLI errors and their documented exit codes.

use nexus_client::DaemonError;

/// Exit codes shared with the GUI documentation and `tmp/REX_CLI_RESEARCH.md`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Exit {
    Command = 1,
    Usage = 2,
    Target = 3,
    Unavailable = 4,
}

#[derive(Debug)]
pub enum CliError {
    /// Command-line shape that clap could not express; exits 2.
    Usage(String),
    /// Target not found, or more than one match; exits 3.
    Target(String),
    /// The daemon is not running, unreachable, or speaks another protocol; exits 4.
    Unavailable(String),
    /// The command ran but failed; exits 1.
    Command(String),
}

impl CliError {
    #[must_use]
    pub const fn exit_code(&self) -> i32 {
        match self {
            Self::Usage(_) => Exit::Usage as i32,
            Self::Target(_) => Exit::Target as i32,
            Self::Unavailable(_) => Exit::Unavailable as i32,
            Self::Command(_) => Exit::Command as i32,
        }
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Usage(message)
            | Self::Target(message)
            | Self::Unavailable(message)
            | Self::Command(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for CliError {}

impl From<DaemonError> for CliError {
    fn from(value: DaemonError) -> Self {
        match value {
            DaemonError::Unavailable(message) => Self::Unavailable(message),
            DaemonError::Io(error) => Self::Unavailable(error.to_string()),
            DaemonError::Timeout => Self::Unavailable(
                "the daemon did not answer in time; run `nexus status` and check the daemon log"
                    .to_owned(),
            ),
            DaemonError::Protocol(message) => Self::Unavailable(format!(
                "the running daemon speaks an incompatible protocol ({message}); restart it"
            )),
            DaemonError::Incompatible { daemon, required } => Self::Unavailable(format!(
                "the running daemon speaks protocol {daemon}; this build requires {required}. \
                 Run `nexus server restart` to replace a local daemon, or reinstall a remote \
                 helper with `nexus server install ssh://user@host`"
            )),
            other @ (DaemonError::Outdated { .. } | DaemonError::Newer { .. }) => {
                Self::Unavailable(other.to_string())
            }
            DaemonError::Remote { message, .. } => Self::Command(message),
            DaemonError::RemoteFailure(failure) => Self::Unavailable(failure.detail),
            DaemonError::Unexpected => {
                Self::Command("the daemon returned an unexpected response".to_owned())
            }
        }
    }
}

pub type Result<T> = std::result::Result<T, CliError>;
