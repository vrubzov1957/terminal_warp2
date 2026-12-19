//! `nexus`: thin, scriptable client of the local Nexus daemon.
//!
//! The binary contains argument parsing, target resolution and presentation only. It never opens
//! a PTY, never parses terminal escape sequences and never links GPUI; the daemon owns all session
//! and terminal state.

mod capture;
mod commands;
mod context;
mod error;
mod keymap;
mod target;

use clap::{Args, Parser, Subcommand};
use context::{Context, parse_duration};
use error::Result;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;
use target::Selection;

#[derive(Parser, Debug)]
#[command(
    name = "nexus",
    version,
    about = "Control Nexus Terminal sessions",
    long_about = "A thin command-line client of the local Nexus daemon. IDs are immutable; labels \
                  are for humans. Commands work while the GUI is closed."
)]
struct Cli {
    /// Machine-readable output. JSON is compact in a pipe and pretty in a terminal.
    #[arg(long, global = true)]
    json: bool,
    /// Daemon endpoint or host label (defaults to `NEXUS_SERVER`, then the local daemon path).
    #[arg(long, short = 'S', global = true, value_name = "SERVER")]
    server: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Print version and protocol information.
    Version,
    /// Show daemon status (PID, endpoint, panes, clients).
    Status,
    /// Show the server and the pane/session/tab this shell belongs to.
    Whoami,
    /// Create a session with one tab and one pane.
    New {
        /// Human label for the session.
        label: Option<String>,
        /// Title for the first tab.
        #[arg(long, value_name = "TITLE")]
        window: Option<String>,
        /// Working directory for the first pane.
        #[arg(short = 'c', long, value_name = "DIR")]
        cwd: Option<PathBuf>,
        /// Environment entry. `NAME=VALUE` sets it; a bare `NAME` copies it.
        #[arg(long = "env", value_name = "NAME[=VALUE]")]
        environment: Vec<String>,
        /// Shell executable for this pane (defaults to the configured shell).
        #[arg(long, value_name = "SHELL")]
        shell: Option<String>,
        /// Keep the shell open after a `-- COMMAND` exits.
        #[arg(long)]
        keep_open: bool,
        /// Command to run in the first pane.
        #[arg(trailing_var_arg = true)]
        command: Vec<String>,
    },
    /// Run a command in a new tab (or split next to a target).
    Run {
        /// Open the command in a split instead of a new tab.
        #[arg(long, value_enum, value_name = "DIRECTION")]
        split: Option<commands::layout::SplitDirection>,
        /// New split share in percent (5-95).
        #[arg(long, value_name = "PERCENT")]
        ratio: Option<f32>,
        /// Move the GUI's focus to the new pane.
        #[arg(long)]
        focus: bool,
        /// Keep the shell open after the command exits.
        #[arg(long)]
        keep_open: bool,
        /// Wait for the command and exit with its code.
        #[arg(long)]
        wait: bool,
        /// Working directory for the new pane.
        #[arg(short = 'c', long, value_name = "DIR")]
        cwd: Option<PathBuf>,
        /// Environment entry. `NAME=VALUE` sets it; a bare `NAME` copies it.
        #[arg(long = "env", value_name = "NAME[=VALUE]")]
        environment: Vec<String>,
        /// Shell executable for this pane.
        #[arg(long, value_name = "SHELL")]
        shell: Option<String>,
        #[command(flatten)]
        selectors: Selectors,
        /// Command to run.
        #[arg(trailing_var_arg = true)]
        command: Vec<String>,
    },
    /// Split a pane and run a shell or command in the new leaf.
    Split {
        /// Pane, tab or session to split. Defaults to the active pane.
        target: Option<String>,
        /// Direction of the new pane.
        #[arg(long, value_enum, default_value = "right")]
        direction: commands::layout::SplitDirection,
        /// New split share in percent (5-95).
        #[arg(long, value_name = "PERCENT")]
        ratio: Option<f32>,
        /// Move the GUI's focus to the new pane.
        #[arg(long)]
        focus: bool,
        /// Keep the shell open after the command exits.
        #[arg(long)]
        keep_open: bool,
        /// Wait for the command and exit with its code.
        #[arg(long)]
        wait: bool,
        /// Working directory for the new pane.
        #[arg(short = 'c', long, value_name = "DIR")]
        cwd: Option<PathBuf>,
        /// Environment entry. `NAME=VALUE` sets it; a bare `NAME` copies it.
        #[arg(long = "env", value_name = "NAME[=VALUE]")]
        environment: Vec<String>,
        /// Shell executable for this pane.
        #[arg(long, value_name = "SHELL")]
        shell: Option<String>,
        #[command(flatten)]
        selectors: Selectors,
        /// Command to run.
        #[arg(trailing_var_arg = true)]
        command: Vec<String>,
    },
    /// List sessions (or panes with --panes).
    Ls {
        /// List panes instead of sessions.
        #[arg(long)]
        panes: bool,
    },
    /// Inspect a session or a pane.
    Inspect {
        /// Session or pane id/label. Without it, the pane from `NEXUS_PANE_KEY` is used.
        target: Option<String>,
        #[command(flatten)]
        selectors: Selectors,
    },
    /// Send text or raw bytes to a pane.
    Send {
        /// Text to send. Without it, read stdin.
        #[arg(value_name = "TEXT")]
        text: Option<String>,
        /// Read the payload from stdin.
        #[arg(long)]
        stdin: bool,
        /// Submit the text as one command (semantic command path, records a block).
        #[arg(long)]
        submit: bool,
        #[command(flatten)]
        selectors: Selectors,
    },
    /// Send named keys, e.g. Enter, Tab, C-c, Up, F5.
    SendKey {
        #[arg(value_name = "KEY", required = true)]
        keys: Vec<String>,
        #[command(flatten)]
        selectors: Selectors,
    },
    /// Print a pane's screen and scrollback.
    Capture {
        /// Output format.
        #[arg(long, value_enum, default_value_t = capture::CaptureFormat::Text)]
        format: capture::CaptureFormat,
        /// Drop trailing blank lines.
        #[arg(long)]
        trim: bool,
        #[command(flatten)]
        selectors: Selectors,
    },
    /// Wait for a pane's command to finish and exit with its code.
    Wait {
        /// Pane (or a session with exactly one pane).
        target: Option<String>,
        /// Give up after this duration.
        #[arg(long = "for", value_name = "DURATION", value_parser = parse_duration)]
        timeout: Option<Duration>,
        #[command(flatten)]
        selectors: Selectors,
    },
    /// Stream daemon events as NDJSON or one line per event.
    Events {
        /// Only events for panes in this session.
        #[arg(long, value_name = "SESSION")]
        session: Option<String>,
        /// Include viewport frame and projection snapshot events.
        #[arg(long)]
        frames: bool,
    },
    /// Manage the local or remote daemon.
    Server {
        #[command(subcommand)]
        command: ServerCommand,
    },
    /// List or change the remote hosts reachable with `--server`.
    Hosts {
        #[command(subcommand)]
        command: Option<HostsCommand>,
    },
    /// Report coding-agent state and session title for a pane.
    Agent {
        #[command(subcommand)]
        command: AgentCommand,
    },
    /// Install, inspect or remove the Nexus skill and hooks for coding agents.
    Skill {
        #[command(subcommand)]
        command: SkillCommand,
    },
    /// Internal integration commands used by agent skills and hooks.
    #[command(name = "__internal", hide = true)]
    Internal {
        #[command(subcommand)]
        command: InternalCommand,
    },
    /// Generate shell completion.
    Completion {
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
}

#[derive(Subcommand, Debug)]
enum ServerCommand {
    /// Start the daemon if it is not running.
    Start,
    /// Show daemon status.
    Status,
    /// Stop the daemon and end every pane it owns. With --if-idle, leave a busy daemon alone.
    Stop {
        #[arg(long)]
        if_idle: bool,
    },
    /// Replace the local daemon with this build, including an older protocol.
    Restart,
    /// Check or update the Linux helper on a remote host (background by default in the app).
    Update {
        /// Host label or ssh://[user@]host. Omit with --all.
        endpoint: Option<String>,
        /// Update every host in the inventory.
        #[arg(long)]
        all: bool,
        /// Replace even when the remote daemon still owns live panes.
        #[arg(long)]
        force: bool,
    },
    /// Install or update the helper on a remote Linux host over ssh.
    Install {
        /// Remote endpoint: ssh://[user@]host[:port].
        endpoint: Option<String>,
        /// Host label to add to the inventory (defaults to the ssh destination).
        #[arg(long)]
        label: Option<String>,
        /// Static Linux nexus-daemon binary; defaults to the app bundle or target/release.
        #[arg(long, value_name = "PATH")]
        daemon_binary: Option<PathBuf>,
        /// Start the service on login instead of at boot (accepted for parity).
        #[arg(long)]
        user: bool,
        /// Do not prompt (installs are non-interactive today).
        #[arg(long)]
        yes: bool,
    },
    /// Stop and remove the helper and user service from a remote host.
    Uninstall {
        /// Remote endpoint: ssh://[user@]host[:port].
        endpoint: String,
    },
}

#[derive(Subcommand, Debug)]
enum AgentCommand {
    /// Report agent state for one pane. Targets `NEXUS_PANE_KEY` by default.
    Report {
        /// State to report: idle, working, done, blocked, error or clear.
        #[arg(long, value_enum)]
        state: commands::agent::ReportState,
        /// Stable program id, for example `opencode` or `claude-code`.
        #[arg(long, value_name = "NAME")]
        agent: Option<String>,
        /// Human session title shown in the tab while the agent is active.
        #[arg(long, value_name = "TITLE")]
        title: Option<String>,
        /// Short human-readable detail for the tooltip.
        #[arg(long, value_name = "TEXT")]
        message: Option<String>,
        /// Blocked kind: permission, question or auth.
        #[arg(long, value_name = "KIND")]
        kind: Option<String>,
        /// Optional progress percentage (0-100).
        #[arg(long, value_name = "PERCENT")]
        progress: Option<u8>,
        /// The agent's own session id.
        #[arg(long, value_name = "ID")]
        session_id: Option<String>,
        #[command(flatten)]
        selectors: Selectors,
    },
}

#[derive(Subcommand, Debug)]
enum SkillCommand {
    /// Install the skill stub, `SessionStart` hooks and `OpenCode` plugin.
    Setup {
        /// Agent to configure; repeat or omit for all supported agents.
        #[arg(long, value_enum)]
        agent: Vec<commands::skill::AgentKind>,
        /// Show what would change without writing files.
        #[arg(long)]
        dry_run: bool,
        /// Replace a foreign skill or plugin file.
        #[arg(long)]
        force: bool,
    },
    /// Show the installed skill and integration state per agent.
    Status {
        /// Agent to inspect; repeat or omit for all supported agents.
        #[arg(long, value_enum)]
        agent: Vec<commands::skill::AgentKind>,
    },
    /// Remove Nexus skill entries, hooks and plugins without touching user entries.
    Remove {
        /// Agent to clean; repeat or omit for all supported agents.
        #[arg(long, value_enum)]
        agent: Vec<commands::skill::AgentKind>,
        /// Show what would change without writing files.
        #[arg(long)]
        dry_run: bool,
    },
    /// Print the current agent guide.
    Show,
}

#[derive(Subcommand, Debug)]
enum InternalCommand {
    /// Print the current agent guide.
    Skill,
    /// Print the short `SessionStart` context for a hook.
    SessionStart {
        /// Agent name from the installed hook.
        #[arg(long, default_value = "unknown")]
        agent: String,
    },
}

#[derive(Subcommand, Debug)]
enum HostsCommand {
    /// List the remote hosts.
    List,
    /// Add a host. Endpoints are tried in order.
    Add {
        label: String,
        #[arg(value_name = "ENDPOINT", required = true)]
        endpoints: Vec<String>,
    },
    /// Remove a host by label, id or endpoint.
    Remove { target: String },
    /// Test every stored host.
    Check,
}

#[derive(Args, Debug, Default, Clone)]
struct Selectors {
    /// Session id, label, 1-based position or unique id suffix.
    #[arg(short = 's', long, value_name = "SESSION", global = true)]
    session: Option<String>,
    /// Tab id, label, 1-based position or unique id suffix.
    #[arg(short = 't', long, value_name = "TAB", global = true)]
    tab: Option<String>,
    /// Pane key, label, 1-based position or unique id suffix.
    #[arg(short = 'p', long, value_name = "PANE", global = true)]
    pane: Option<String>,
}

impl From<&Selectors> for Selection {
    fn from(value: &Selectors) -> Self {
        Self {
            session: value.session.clone(),
            tab: value.tab.clone(),
            pane: value.pane.clone(),
        }
    }
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => error.exit(),
    };
    let context = match Context::new(cli.json, cli.server) {
        Ok(context) => context,
        Err(error) => {
            eprintln!("nexus: {error}");
            return ExitCode::from(error.exit_code().to_unsigned());
        }
    };
    match run(&context, cli.command) {
        Ok(code) => ExitCode::from(code.clamp(0, 255).to_unsigned()),
        Err(error) => {
            eprintln!("nexus: {error}");
            ExitCode::from(error.exit_code().to_unsigned())
        }
    }
}

fn run(context: &Context, command: Command) -> Result<i32> {
    match command {
        Command::Version => commands::misc::version(context),
        Command::Status => commands::status::run(context),
        Command::Whoami => commands::whoami::run(context),
        Command::New {
            label,
            window,
            cwd,
            environment,
            shell,
            keep_open,
            command,
        } => commands::layout::new(
            context,
            commands::layout::NewOptions {
                label,
                window,
                cwd,
                environment,
                shell,
                keep_open,
                command,
            },
        ),
        Command::Run {
            split,
            ratio,
            focus,
            keep_open,
            wait,
            cwd,
            environment,
            shell,
            selectors,
            command,
        } => commands::layout::run(
            context,
            commands::layout::RunOptions {
                selection: Selection::from(&selectors),
                split,
                ratio,
                focus,
                keep_open,
                wait,
                cwd,
                environment,
                shell,
                command,
            },
        ),
        Command::Split {
            target,
            direction,
            ratio,
            focus,
            keep_open,
            wait,
            cwd,
            environment,
            shell,
            selectors,
            command,
        } => commands::layout::split(
            context,
            commands::layout::SplitOptions {
                target,
                selection: Selection::from(&selectors),
                direction,
                ratio,
                focus,
                keep_open,
                wait,
                cwd,
                environment,
                shell,
                command,
            },
        ),
        Command::Ls { panes } => commands::list::run(context, panes),
        Command::Inspect { target, selectors } => {
            commands::inspect::run(context, target.as_deref(), &Selection::from(&selectors))
        }
        Command::Send {
            text,
            stdin,
            submit,
            selectors,
        } => commands::send::run(
            context,
            text.as_deref(),
            stdin,
            submit,
            &Selection::from(&selectors),
        ),
        Command::SendKey { keys, selectors } => {
            commands::send::send_keys(context, &keys, &Selection::from(&selectors))
        }
        Command::Capture {
            format,
            trim,
            selectors,
        } => commands::capture::run(context, format, trim, &Selection::from(&selectors)),
        Command::Wait {
            target,
            timeout,
            selectors,
        } => commands::wait::run(
            context,
            target.as_deref(),
            timeout,
            &Selection::from(&selectors),
        ),
        Command::Events { session, frames } => {
            commands::events::run(context, session.as_deref(), frames)
        }
        Command::Server { command } => match command {
            ServerCommand::Start => commands::server::start(context),
            ServerCommand::Status => commands::status::run(context),
            ServerCommand::Stop { if_idle } => commands::server::stop(context, if_idle),
            ServerCommand::Restart => commands::server::restart(context),
            ServerCommand::Update {
                endpoint,
                all,
                force,
            } => commands::server::update(context, endpoint.as_deref(), all, force),
            ServerCommand::Install {
                endpoint,
                label,
                daemon_binary,
                user,
                yes: _,
            } => commands::server::install(
                context,
                &commands::server::InstallOptions {
                    endpoint,
                    label,
                    daemon_binary,
                    user_only: user,
                },
            ),
            ServerCommand::Uninstall { endpoint } => {
                commands::server::uninstall(context, &endpoint)
            }
        },
        Command::Hosts { command } => match command.unwrap_or(HostsCommand::List) {
            HostsCommand::List => commands::hosts::list(context),
            HostsCommand::Add { label, endpoints } => {
                commands::hosts::add(context, &label, &endpoints)
            }
            HostsCommand::Remove { target } => commands::hosts::remove(context, &target),
            HostsCommand::Check => commands::hosts::check(context),
        },
        Command::Agent { command } => match command {
            AgentCommand::Report {
                state,
                agent,
                title,
                message,
                kind,
                progress,
                session_id,
                selectors,
            } => commands::agent::report(
                context,
                &commands::agent::ReportOptions {
                    state: Some(state),
                    agent,
                    title,
                    message,
                    kind,
                    progress,
                    session_id,
                    selection: Selection::from(&selectors),
                },
            ),
        },
        Command::Skill { command } => match command {
            SkillCommand::Setup {
                agent,
                dry_run,
                force,
            } => commands::skill::setup(
                context,
                &commands::skill::SkillOptions {
                    agents: agent,
                    dry_run,
                    force,
                },
            ),
            SkillCommand::Status { agent } => commands::skill::status(context, &agent),
            SkillCommand::Remove { agent, dry_run } => commands::skill::remove(
                context,
                &commands::skill::SkillOptions {
                    agents: agent,
                    dry_run,
                    force: false,
                },
            ),
            SkillCommand::Show => commands::skill::show(context),
        },
        Command::Internal { command } => match command {
            InternalCommand::Skill => commands::skill::show(context),
            InternalCommand::SessionStart { agent } => {
                commands::skill::session_start(context, &agent)
            }
        },
        Command::Completion { shell } => {
            commands::misc::completion(shell);
            Ok(0)
        }
    }
}

trait ToExitCode {
    fn to_unsigned(self) -> u8;
}

impl ToExitCode for i32 {
    fn to_unsigned(self) -> u8 {
        u8::try_from(self.clamp(0, 255)).unwrap_or(1)
    }
}
