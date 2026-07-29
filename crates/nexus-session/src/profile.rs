use nexus_domain::{SessionId, ShellConfig};
use portable_pty::CommandBuilder;
use std::{env, ffi::OsString, path::PathBuf};

#[derive(Clone, Debug)]
pub struct ShellProfile {
    pub executable: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: PathBuf,
    pub environment: Vec<(OsString, OsString)>,
}

impl ShellProfile {
    #[must_use]
    pub fn resolve(config: &ShellConfig, session_id: SessionId, term: &str) -> Self {
        let executable = config
            .executable
            .clone()
            .or_else(|| env::var_os("SHELL").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("/bin/zsh"));
        let shell_name = executable
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let mut args: Vec<OsString> = config.args.iter().map(OsString::from).collect();
        if config.login && args.is_empty() && matches!(shell_name, "zsh" | "bash") {
            args.push(OsString::from("-l"));
        }
        let cwd = config
            .initial_cwd
            .clone()
            .or_else(|| env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("/"));
        let mut environment = vec![
            (OsString::from("TERM"), OsString::from(term)),
            (OsString::from("COLORTERM"), OsString::from("truecolor")),
            (
                OsString::from("TERM_PROGRAM"),
                OsString::from("NexusTerminal"),
            ),
            (
                OsString::from("TERM_PROGRAM_VERSION"),
                OsString::from(env!("CARGO_PKG_VERSION")),
            ),
            (
                OsString::from("NEXUS_SESSION_ID"),
                OsString::from(session_id.to_string()),
            ),
            (OsString::from("NEXUS_TERMINAL"), OsString::from("1")),
            (
                OsString::from("NEXUS_SHELL_INTEGRATION_VERSION"),
                OsString::from("2"),
            ),
        ];
        if config.integration_enabled {
            environment.push((
                OsString::from("NEXUS_SHELL_INTEGRATION"),
                OsString::from("1"),
            ));
        }
        Self {
            executable,
            args,
            cwd,
            environment,
        }
    }

    #[must_use]
    pub fn command(&self) -> CommandBuilder {
        let mut command = CommandBuilder::new(&self.executable);
        command.args(&self.args);
        command.cwd(&self.cwd);
        for (key, value) in &self.environment {
            command.env(key, value);
        }
        command
    }
}
