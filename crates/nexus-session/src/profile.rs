#[cfg(not(windows))]
use crate::bootstrap;
use nexus_domain::{PaneKind, SessionId, ShellConfig, ShellFamily, ShellRuntime};
use portable_pty::CommandBuilder;
#[cfg(not(windows))]
use std::{cmp, env};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tempfile::TempDir;

#[derive(Clone, Debug)]
pub struct SessionCommand {
    pub executable: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: PathBuf,
    pub environment: Vec<(OsString, OsString)>,
    pub environment_remove: Vec<OsString>,
    pub pane_kind: PaneKind,
    pub integration_timeout: Duration,
    /// Shell identity resolved once at launch. The UI reads this instead of re-deriving the family
    /// from a configured executable (which guessed Zsh for Windows local sessions).
    pub shell_family: ShellFamily,
    /// Coarse runtime behind [`SessionCommand::shell_family`].
    pub shell_runtime: ShellRuntime,
    /// Trusted-by-boundary bytes that should be projected before the child PTY emits its
    /// first byte. SSH uses this for the connection-level server Banner consumed by the
    /// `ControlMaster` handshake so it remains visible as remote startup output.
    pub startup_output: Vec<u8>,
    bootstrap_guard: Option<Arc<TempDir>>,
}

impl SessionCommand {
    pub const SESSION_ID_PLACEHOLDER: &'static str = "__NEXUS_SESSION_ID__";

    #[must_use]
    pub fn external(
        executable: impl Into<PathBuf>,
        args: impl IntoIterator<Item = OsString>,
        cwd: impl Into<PathBuf>,
        pane_kind: PaneKind,
    ) -> Self {
        Self {
            executable: executable.into(),
            args: args.into_iter().collect(),
            cwd: cwd.into(),
            environment: Vec::new(),
            environment_remove: Vec::new(),
            pane_kind,
            integration_timeout: Duration::from_secs(1),
            // SSH and other external tools are not local shells: they never inherit local shell
            // integration capabilities.
            shell_family: ShellFamily::Unknown,
            shell_runtime: ShellRuntime::Other,
            startup_output: Vec::new(),
            bootstrap_guard: None,
        }
    }

    #[must_use]
    pub fn with_environment(
        mut self,
        environment: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Self {
        self.environment.extend(environment);
        self
    }

    #[must_use]
    pub fn with_environment_remove(mut self, names: impl IntoIterator<Item = OsString>) -> Self {
        self.environment_remove.extend(names);
        self
    }

    #[must_use]
    pub fn with_integration_timeout(mut self, timeout: Duration) -> Self {
        self.integration_timeout = timeout;
        self
    }

    #[must_use]
    pub fn with_startup_output(mut self, output: impl Into<Vec<u8>>) -> Self {
        self.startup_output = output.into();
        self
    }

    pub(crate) fn bind_runtime(&mut self, session_id: SessionId, term: &str) {
        let session_id = session_id.to_string();
        for argument in &mut self.args {
            let Some(value) = argument.to_str() else {
                continue;
            };
            if value.contains(Self::SESSION_ID_PLACEHOLDER) {
                *argument =
                    OsString::from(value.replace(Self::SESSION_ID_PLACEHOLDER, &session_id));
            }
        }
        self.environment.extend([
            (
                OsString::from("NEXUS_SESSION_ID"),
                OsString::from(session_id),
            ),
            (OsString::from("TERM"), OsString::from(term)),
            (OsString::from("COLORTERM"), OsString::from("truecolor")),
            (
                OsString::from("TERM_PROGRAM"),
                OsString::from("NexusTerminal"),
            ),
        ]);
    }

    #[must_use]
    pub fn command(&self) -> CommandBuilder {
        let mut command = CommandBuilder::new(&self.executable);
        command.args(&self.args);
        command.cwd(&self.cwd);
        for key in &self.environment_remove {
            command.env_remove(key);
        }
        for (key, value) in &self.environment {
            command.env(key, value);
        }
        command
    }

    pub(crate) fn bootstrap_guard(&self) -> Option<Arc<TempDir>> {
        self.bootstrap_guard.clone()
    }
}

#[derive(Clone, Debug)]
pub struct ShellProfile {
    command: SessionCommand,
}

impl ShellProfile {
    #[cfg(not(windows))]
    const MIN_MANAGED_INTEGRATION_WARMUP: Duration = Duration::from_secs(5);

    pub fn resolve(config: &ShellConfig) -> anyhow::Result<Self> {
        Ok(Self {
            command: command_for(config, None, Vec::new(), Vec::new())?,
        })
    }

    pub fn local_workspace(
        config: &ShellConfig,
        cwd: impl Into<PathBuf>,
        environment: impl IntoIterator<Item = (OsString, OsString)>,
        environment_remove: impl IntoIterator<Item = OsString>,
    ) -> anyhow::Result<SessionCommand> {
        let cwd = cwd.into();
        command_for(
            config,
            Some(cwd.as_path()),
            environment.into_iter().collect(),
            environment_remove.into_iter().collect(),
        )
    }

    #[must_use]
    pub fn into_command(self) -> SessionCommand {
        self.command
    }
}

/// Platform dispatch for building a local shell `SessionCommand`.
fn command_for(
    config: &ShellConfig,
    workspace_cwd: Option<&Path>,
    environment: Vec<(OsString, OsString)>,
    environment_remove: Vec<OsString>,
) -> anyhow::Result<SessionCommand> {
    #[cfg(windows)]
    {
        command_for_windows(config, workspace_cwd, environment, environment_remove)
    }
    #[cfg(not(windows))]
    {
        command_for_posix(config, workspace_cwd, environment, environment_remove)
    }
}

/// Environment variables Nexus always publishes to a local shell session (never secrets).
fn base_environment(config: &ShellConfig, family: ShellFamily) -> Vec<(OsString, OsString)> {
    let mut environment = vec![
        (
            OsString::from("TERM_PROGRAM_VERSION"),
            OsString::from(env!("CARGO_PKG_VERSION")),
        ),
        (OsString::from("NEXUS_TERMINAL"), OsString::from("1")),
        (
            OsString::from("NEXUS_SHELL_INTEGRATION_VERSION"),
            OsString::from("2"),
        ),
    ];
    // The shell-integration marker is only meaningful for the POSIX shells whose wrapper exists.
    // A Windows Classic shell must not advertise integration it is not running.
    if config.integration_enabled && family.is_posix() {
        environment.push((
            OsString::from("NEXUS_SHELL_INTEGRATION"),
            OsString::from("1"),
        ));
    }
    environment
}

#[cfg(windows)]
fn command_for_windows(
    config: &ShellConfig,
    workspace_cwd: Option<&Path>,
    environment: Vec<(OsString, OsString)>,
    environment_remove: Vec<OsString>,
) -> anyhow::Result<SessionCommand> {
    let resolved = crate::windows::resolve(config, workspace_cwd)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    tracing::info!(
        shell = %resolved.executable.display(),
        family = resolved.family.as_str(),
        runtime = resolved.runtime.as_str(),
        integration = ?resolved.integration_policy,
        cwd = %resolved.cwd.display(),
        "resolved Windows local shell"
    );
    let mut session_environment = base_environment(config, resolved.family);
    session_environment.extend(environment);
    Ok(SessionCommand {
        executable: resolved.executable,
        args: resolved.args,
        cwd: resolved.cwd,
        environment: session_environment,
        environment_remove,
        pane_kind: PaneKind::LocalShell,
        integration_timeout: Duration::from_millis(config.integration_timeout_ms),
        shell_family: resolved.family,
        shell_runtime: resolved.runtime,
        startup_output: Vec::new(),
        bootstrap_guard: None,
    })
}

#[cfg(not(windows))]
fn command_for_posix(
    config: &ShellConfig,
    workspace_cwd: Option<&Path>,
    environment: Vec<(OsString, OsString)>,
    environment_remove: Vec<OsString>,
) -> anyhow::Result<SessionCommand> {
    let executable = config
        .executable
        .clone()
        .or_else(|| env::var_os("SHELL").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/bin/zsh"));
    let shell_name = executable
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let configured_args: Vec<OsString> = config.args.iter().map(OsString::from).collect();
    let bootstrap = bootstrap::prepare(&executable, config, configured_args)?;
    let mut args = bootstrap.args;
    if bootstrap.guard.is_none()
        && config.login
        && args.is_empty()
        && matches!(shell_name, "zsh" | "bash")
    {
        args.push(OsString::from("-l"));
    }
    let cwd = workspace_cwd.map(Path::to_path_buf).unwrap_or_else(|| {
        config
            .initial_cwd
            .clone()
            .or_else(|| env::var_os("NEXUS_INITIAL_CWD").map(PathBuf::from))
            .or_else(|| env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("/"))
    });
    let family = ShellFamily::from_executable_path(&executable);
    let runtime =
        ShellFamily::runtime_from_executable_path(&executable).unwrap_or(ShellRuntime::Other);
    let mut session_environment = base_environment(config, family);
    session_environment.extend(bootstrap.environment);
    session_environment.extend(environment);
    let configured_integration_timeout = Duration::from_millis(config.integration_timeout_ms);
    let integration_timeout = if bootstrap.guard.is_some() {
        cmp::max(
            configured_integration_timeout,
            ShellProfile::MIN_MANAGED_INTEGRATION_WARMUP,
        )
    } else {
        configured_integration_timeout
    };
    tracing::info!(
        shell = %executable.display(),
        managed_wrapper = bootstrap.guard.is_some(),
        configured_timeout_ms = configured_integration_timeout.as_millis(),
        effective_timeout_ms = integration_timeout.as_millis(),
        "prepared shell integration warm-up policy"
    );
    Ok(SessionCommand {
        executable,
        args,
        cwd,
        environment: session_environment,
        environment_remove,
        pane_kind: PaneKind::LocalShell,
        integration_timeout,
        shell_family: family,
        shell_runtime: runtime,
        startup_output: Vec::new(),
        bootstrap_guard: bootstrap.guard,
    })
}
