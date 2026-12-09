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
