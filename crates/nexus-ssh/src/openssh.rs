use crate::{
    askpass::{AskpassBroker, PromptRouter},
    model::{
        ConnectionId, ConnectionKey, ConnectionStatus, ForwardKind, ForwardSpec, HostKeyPolicy,
        OpenSshCapabilities, PasswordReference, RemoteMode, SshEvent, SshHost, SshHostPlatform,
        SshTerminalSpec,
    },
    runtime::{private_tempdir, validate_unix_socket_path},
};
use nexus_domain::{PaneKind, RemoteInteractionMode, SshConfig};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    ffi::OsString,
    fmt::Write as _,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use wait_timeout::ChildExt;

const ERROR_CAPTURE_LIMIT: usize = 64 * 1024;
const WELCOME_CAPTURE_LIMIT: usize = 32 * 1024;
const PROBE_CAPTURE_LIMIT: usize = WELCOME_CAPTURE_LIMIT + 4 * 1024;
// Enhanced Remote uses an explicit remote command, which can suppress the login/PAM MOTD that
// a plain interactive `ssh host` displays. Read only the already-generated MOTD cache before the
// Bash capability marker; never execute update-motd generators or mutate remote startup files.
// The `unset NEXUS_WINDOWS &&` guard is deliberate. OpenSSH on Windows runs this command
// through cmd/PowerShell, and those hosts may still have Git Bash or WSL's `bash` on PATH. In
// that case a bare `bash -c ...` probe can succeed with `uname` reporting Linux, after which
// the POSIX launcher is injected into a non-POSIX shell and dies on `true`. `unset` only
// succeeds inside a POSIX shell, so cmd/PowerShell short-circuit before `bash` runs and the
// host falls back to the classic terminal with its default shell.
const ENHANCED_BASH_PROBE: &str = r#"unset NEXUS_WINDOWS && bash --noprofile --norc -c 'if [ ! -e "$HOME/.hushlogin" ]; then if [ -r /run/motd.dynamic ]; then command cat /run/motd.dynamic; elif [ -r /etc/motd ]; then command cat /etc/motd; fi; fi; printf "\\nNEXUS_BASH:%s\\nNEXUS_UNAME:%s" "$BASH_VERSION" "$(uname -s 2>/dev/null)"'"#;

#[derive(Debug)]
struct BashProbe {
    version: String,
    startup_output: Vec<u8>,
}

#[derive(Debug)]
pub(crate) struct MasterConnection {
    pub id: ConnectionId,
    pub host: SshHost,
    pub socket_path: PathBuf,
    child: Mutex<Child>,
    _askpass: AskpassBroker,
    ssh: PathBuf,
    connection_welcome: Vec<u8>,
    stopped: AtomicBool,
}

impl MasterConnection {
    pub fn terminal_spec(&self) -> SshTerminalSpec {
        terminal_spec_for(
            &self.host,
            self.id,
            &self.ssh,
            Some(&self.socket_path),
            None,
            &self.connection_welcome,
        )
    }

    pub fn stop(&self) {
        if self.stopped.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = nexus_process::silent_command(&self.ssh)
            .args(control_client_args(&self.socket_path, &self.host))
            .args([OsString::from("-O"), OsString::from("exit")])
            .arg(self.host.target())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let mut child = self.child.lock();
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Build the PTY command for one SSH pane.
///
/// `socket` is the authenticated `ControlMaster`. `None` is the direct mode used when the installed
/// client cannot multiplex (in practice Windows OpenSSH): the pane runs its own `ssh -tt` and
/// authenticates in the terminal, so `BatchMode` stays off and no `-S` argument is added. The
/// options that the master normally supplies (port, identity, jump host, host-key policy, timeouts)
/// are repeated here so a direct pane behaves like the equivalent `ssh` command line.
fn terminal_spec_for(
    host: &SshHost,
    connection_id: ConnectionId,
    ssh: &Path,
    socket: Option<&Path>,
    config: Option<&SshConfig>,
    connection_welcome: &[u8],
) -> SshTerminalSpec {
    let mut args = vec![
        OsString::from("-tt"),
        OsString::from("-o"),
        OsString::from("ControlMaster=no"),
        OsString::from("-o"),
        OsString::from("RequestTTY=force"),
        OsString::from("-o"),
        OsString::from("EscapeChar=none"),
    ];
    match socket {
        Some(socket) => {
            args.push(OsString::from("-o"));
            args.push(OsString::from("BatchMode=yes"));
            args.extend(control_client_args(socket, host));
        }
        None => {
            args.extend(direct_client_args(host, config));
        }
    }
    args.push(OsString::from(host.target()));
    let mut startup_output = connection_welcome.to_vec();
    // Windows OpenSSH runs the remote command through PowerShell/cmd, so the POSIX Bash
    // launcher below is not executable there. Do not send it at all: the channel would open
    // and exit immediately, leaving a dead pane. Auto-detected Windows also falls back in
    // `parse_bash_probe_output`, which rejects MINGW/MSYS/CYGWIN `uname`.
    let enhanced_requested = host.remote_mode == RemoteMode::Enhanced;
    let windows_host = host.platform == SshHostPlatform::Windows;
    let (enhanced_requested, integration_detail) = if enhanced_requested && windows_host {
        tracing::info!(
            host_id = %host.id,
            "Windows SSH host uses the classic terminal; enhanced Bash integration is unavailable"
        );
        (
            false,
            "Classic SSH: enhanced Bash integration is not available for Windows hosts".to_owned(),
        )
    } else if enhanced_requested {
        match probe_ephemeral_bash(ssh, socket, host) {
            Ok(probe) => {
                let probe_welcome_bytes = probe.startup_output.len();
                append_startup_output(&mut startup_output, &probe.startup_output);
                let launcher =
                    ephemeral_bash_launcher(nexus_session::SessionCommand::SESSION_ID_PLACEHOLDER);
                tracing::info!(
                    host_id = %host.id,
                    bash_version = %probe.version,
                    connection_welcome_bytes = connection_welcome.len(),
                    probe_welcome_bytes,
                    startup_output_bytes = startup_output.len(),
                    "SSH enhanced Bash integration selected"
                );
                args.push(OsString::from(launcher));
                (
                    true,
                    format!("Enhanced Bash integration active (Bash {})", probe.version),
                )
            }
            Err(error) => {
                tracing::warn!(
                    host_id = %host.id,
                    error = %error,
                    "SSH enhanced integration unavailable; falling back to classic terminal"
                );
                (false, format!("Classic SSH fallback: {error}"))
            }
        }
    } else {
        tracing::info!(
            host_id = %host.id,
            "Classic SSH mode selected; enhanced rcfile integration was not requested"
        );
        (
            false,
            "Classic SSH mode selected; turn Blocks on for this host to use the native composer"
                .to_owned(),
        )
    };
    SshTerminalSpec {
        host: host.clone(),
        connection_id,
        executable: ssh.to_path_buf(),
        args,
        environment: Vec::new(),
        cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")),
        startup_output,
        enhanced_requested,
        integration_detail,
    }
}

/// Arguments the direct (non-multiplexed) client needs that the master would otherwise apply.
fn direct_client_args(host: &SshHost, config: Option<&SshConfig>) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("-o"),
        OsString::from("ForwardAgent=no"),
        OsString::from("-o"),
        OsString::from("ForwardX11=no"),
        OsString::from("-o"),
        OsString::from("UpdateHostKeys=yes"),
        OsString::from("-o"),
        OsString::from(format!(
            "StrictHostKeyChecking={}",
            match host.host_key_policy {
                HostKeyPolicy::Ask => "ask",
                HostKeyPolicy::AcceptNew => "accept-new",
                HostKeyPolicy::Strict => "yes",
            }
        )),
    ];
    if let Some(config) = config {
        args.extend([
            OsString::from("-o"),
            OsString::from(format!(
                "ConnectTimeout={}",
                config.connect_timeout_ms.div_ceil(1000)
            )),
            OsString::from("-o"),
            OsString::from(format!(
                "ServerAliveInterval={}",
                config.keepalive_interval_seconds
            )),
            OsString::from("-o"),
            OsString::from(format!(
                "ServerAliveCountMax={}",
                config.keepalive_count_max
            )),
        ]);
    }
    if host.ssh_config_alias.is_none() {
        args.extend([OsString::from("-p"), OsString::from(host.port.to_string())]);
        if let Some(identity) = &host.identity_file {
            args.extend([OsString::from("-i"), identity.as_os_str().to_owned()]);
        }
        if let Some(jump) = &host.proxy_jump {
            args.extend([OsString::from("-J"), OsString::from(jump)]);
        }
    }
    args
}

fn probe_ephemeral_bash(
    ssh: &Path,
    socket: Option<&Path>,
    host: &SshHost,
) -> anyhow::Result<BashProbe> {
    let mut command = nexus_process::silent_command(ssh);
    if let Some(socket) = socket {
        command.args(control_client_args(socket, host));
    } else if host.ssh_config_alias.is_none() {
        command.args(["-p", &host.port.to_string()]);
    }
    command
        .arg("-o")
        .arg("BatchMode=yes")
        .arg(host.target())
        .arg(ENHANCED_BASH_PROBE)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn()?;
    let mut stdout_reader = if let Some(pipe) = child.stdout.take() {
        match spawn_bounded_capture_reader(
            format!("nexus-ssh-probe-stdout-{}", host.id),
            pipe,
            PROBE_CAPTURE_LIMIT,
        ) {
            Ok(reader) => Some(reader),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.into());
            }
        }
    } else {
        None
    };
    let mut stderr_reader = if let Some(pipe) = child.stderr.take() {
        match spawn_bounded_capture_reader(
            format!("nexus-ssh-probe-stderr-{}", host.id),
            pipe,
            PROBE_CAPTURE_LIMIT,
        ) {
            Ok(reader) => Some(reader),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = join_bounded_capture_reader(stdout_reader.take());
                return Err(error.into());
            }
        }
    } else {
        None
    };
    let status = match child.wait_timeout(Duration::from_secs(4)) {
        Ok(Some(status)) => status,
        Ok(None) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = join_bounded_capture_reader(stdout_reader.take());
            let _ = join_bounded_capture_reader(stderr_reader.take());
            anyhow::bail!("Bash capability probe timed out");
        }
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = join_bounded_capture_reader(stdout_reader.take());
            let _ = join_bounded_capture_reader(stderr_reader.take());
            return Err(error.into());
        }
    };
    let stdout_bytes = join_bounded_capture_reader(stdout_reader)?;
    let stderr_bytes = join_bounded_capture_reader(stderr_reader)?;
    let stdout = String::from_utf8_lossy(&stdout_bytes);
    let stderr = String::from_utf8_lossy(&stderr_bytes);
    if !status.success() {
        let detail = stderr
            .lines()
            .next()
            .unwrap_or("bash is unavailable")
            .trim();
        anyhow::bail!("Bash probe failed: {detail}");
    }
    parse_bash_probe_output(&stdout, &stderr)
}

fn parse_bash_probe_output(stdout: &str, stderr: &str) -> anyhow::Result<BashProbe> {
    let marker = "NEXUS_BASH:";
    let marker_offset = stdout
        .rfind(marker)
        .ok_or_else(|| anyhow::anyhow!("Bash probe returned an invalid response"))?;
    let version = stdout[marker_offset + marker.len()..]
        .lines()
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow::anyhow!("Bash probe returned an invalid response"))?;
    if !version.chars().all(|character| {
        character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '(' | ')' | '_')
    }) {
        anyhow::bail!("Bash probe returned an unsafe version string");
    }
    // Git Bash on a Windows OpenSSH server answers the Bash probe, but the server executes the
    // enhanced launcher through PowerShell. Treat MINGW/MSYS/CYGWIN as unsupported so the pane
    // keeps a live classic shell instead of exiting during bootstrap.
    let uname = stdout
        .lines()
        .filter_map(|line| line.trim().strip_prefix("NEXUS_UNAME:"))
        .map(str::trim)
        .find(|value| !value.is_empty())
        .unwrap_or("unix");
    let uname_lower = uname.to_ascii_lowercase();
    if uname_lower.starts_with("mingw")
        || uname_lower.starts_with("msys")
        || uname_lower.starts_with("cygwin")
    {
        anyhow::bail!(
            "Windows OpenSSH host detected ({uname}); enhanced Bash integration is not available"
        );
    }
    let mut startup_output = filtered_connection_welcome(&stdout.as_bytes()[..marker_offset]);
    append_startup_output(
        &mut startup_output,
        &filtered_connection_welcome(stderr.as_bytes()),
    );
    Ok(BashProbe {
        version: version.to_owned(),
        startup_output,
    })
}

fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

const REMOTE_BASH_RCFILE: &str = r#"source /etc/bash.bashrc 2>/dev/null || true
source ~/.bashrc 2>/dev/null || true

[[ $- == *i* ]] || return 0
export NEXUS_REMOTE=1
export TERM_PROGRAM=NexusTerminal
export NEXUS_SESSION_ID='__NEXUS_REMOTE_SESSION__'
export NEXUS_INTEGRATION_VERSION=2
NEXUS_REMOTE_PLATFORM="$(uname -s 2>/dev/null | tr '[:upper:]' '[:lower:]' | tr -cd '[:alnum:]_.-' | cut -c1-64)"
if [[ -r /etc/os-release ]]; then
    __NEXUS_OS_ID="$(sed -n 's/^ID=//p' /etc/os-release | head -n 1 | tr -d '"' | tr '[:upper:]' '[:lower:]' | tr -cd '[:alnum:]_.-' | cut -c1-64)"
    [[ -n "$__NEXUS_OS_ID" ]] && NEXUS_REMOTE_PLATFORM="$__NEXUS_OS_ID"
fi
export NEXUS_REMOTE_PLATFORM
case ":${HISTCONTROL:-}:" in
    *:ignorespace:*|*:ignoreboth:*) ;;
    *) HISTCONTROL="${HISTCONTROL:+${HISTCONTROL}:}ignorespace" ;;
esac
export HISTCONTROL
__NEXUS_COMMAND_ACTIVE=0
__NEXUS_IN_PROMPT=0
__NEXUS_CHAINED_DEBUG_TRAP=""

__nexus_osc() {
    printf '\033]%s\033\\' "$1"
}

__nexus_private_event() {
    local event="$1"
    local caps="${2:-${__NEXUS_DEFAULT_CAPS:-osc133,osc7,line-clear}}"
    __nexus_osc "633;Nexus;session=${NEXUS_SESSION_ID};version=${NEXUS_INTEGRATION_VERSION};shell=bash;platform=${NEXUS_REMOTE_PLATFORM};event=${event};caps=${caps}"
}

__nexus_emit_marker() {
    local event="$1"
    local extra="${2:-}"
    __nexus_private_event "$event"
    if [[ -n "$extra" ]]; then
        __nexus_osc "133;${event};${extra}"
    else
        __nexus_osc "133;${event}"
    fi
}

__nexus_uri_escape() {
    local value="$1"
    local index character encoded=""
    local LC_ALL=C
    for ((index = 0; index < ${#value}; index++)); do
        character="${value:index:1}"
        case "$character" in
            [a-zA-Z0-9.~_/-]) encoded+="$character" ;;
            *) printf -v character '%%%02X' "'$character"; encoded+="$character" ;;
        esac
    done
    printf '%s' "$encoded"
}

__nexus_emit_cwd() {
    local host="${HOSTNAME:-remote}"
    local escaped
    escaped="$(__nexus_uri_escape "$PWD")"
    __nexus_osc "7;file://${host}${escaped}"
}

# Nexus native submissions clear the remote Readline buffer through a private
# key sequence before injecting command bytes. Install it after the user rc so
# the binding is stable and does not replace any ordinary shortcut. The second
# private sequence answers a completion request with the current buffer: the
# composer sends the draft plus Tab, then asks Readline what it completed to,
# so host-native completion can be mirrored back without guessing at echo.
__nexus_report_line() {
    local __nexus_line="${READLINE_LINE:-}"
    local __nexus_encoded
    __nexus_encoded="$(printf '%s' "$__nexus_line" | base64 2>/dev/null | tr -d '\n')"
    __nexus_osc "633;Nexus;session=${NEXUS_SESSION_ID};version=${NEXUS_INTEGRATION_VERSION};shell=bash;platform=${NEXUS_REMOTE_PLATFORM};event=line;line=${__nexus_encoded}"
}
for __nexus_keymap in emacs-standard emacs-meta vi-insert; do
    bind -m "$__nexus_keymap" '"\e[99;78~": kill-whole-line' 2>/dev/null || true
done
for __nexus_keymap in vi-command vi-move; do
    bind -m "$__nexus_keymap" '"\e[99;78~": "0Di"' 2>/dev/null || true
done
# bash 3.2 rejects `bind -x` on a CSI sequence ("cannot find keymap for command"),
# so the report uses a private Meta-Control sequence instead. The binding is installed
# at the first prompt by __nexus_prompt_command; see the comment there.
unset __nexus_keymap

__nexus_preexec() {
    [[ "$__NEXUS_IN_PROMPT" == "1" ]] && return
    [[ "$BASH_COMMAND" == __nexus_* ]] && return
    if [[ "$__NEXUS_COMMAND_ACTIVE" != "1" ]]; then
        __NEXUS_COMMAND_ACTIVE=1
        # Chain a pre-existing DEBUG trap action (bash-preexec style) so a
        # foreign framework keeps working instead of silently losing its hook.
        if [[ -n "$__NEXUS_CHAINED_DEBUG_TRAP" ]]; then
            eval "$__NEXUS_CHAINED_DEBUG_TRAP"
        fi
        __nexus_emit_marker C
    fi
}

__NEXUS_DEFAULT_CAPS="osc133,osc7,line-clear"
__NEXUS_LINE_REPORT_BOUND=0
__nexus_prompt_command() {
    local status=$?
    # A `bind -x` installed straight from the rcfile runs without the line buffer on
    # bash 3.2, so install it at the first real prompt and advertise the capability only
    # after the binding exists. Older shells without command bindings keep the base caps.
    if [[ "${BASH_VERSINFO[0]:-0}" -ge 4 ]] \
        && [[ "$__NEXUS_LINE_REPORT_BOUND" != "1" ]] \
        && bind -x '"\e\C-_": __nexus_report_line' 2>/dev/null; then
        bind -m vi-insert -x '"\e\C-_": __nexus_report_line' 2>/dev/null || true
        __NEXUS_LINE_REPORT_BOUND=1
        __NEXUS_DEFAULT_CAPS="osc133,osc7,line-clear,line-report"
    fi
    __NEXUS_IN_PROMPT=1
    if [[ "$__NEXUS_COMMAND_ACTIVE" == "1" ]]; then
        __nexus_emit_marker D "$status"
        __NEXUS_COMMAND_ACTIVE=0
    fi
    __nexus_emit_cwd
    __nexus_emit_marker A
    return "$status"
}

# Keep __NEXUS_IN_PROMPT set while the user's own PROMPT_COMMAND hooks run:
# the DEBUG trap fires for each hook command, and resetting the flag inside
# __nexus_prompt_command (before those hooks run) would let the trap emit a
# phantom 133;C with no command submitted, desynchronizing block tracking.
# The trailing reset runs after the last hook; the trap still sees the flag
# set when it fires for that assignment, so it stays suppressed.
if declare -p PROMPT_COMMAND 2>/dev/null | grep -q '^declare -a '; then
    PROMPT_COMMAND=(__nexus_prompt_command "${PROMPT_COMMAND[@]}" '__NEXUS_IN_PROMPT=0')
elif [[ -n "${PROMPT_COMMAND:-}" ]]; then
    PROMPT_COMMAND="__nexus_prompt_command;${PROMPT_COMMAND};__NEXUS_IN_PROMPT=0"
else
    PROMPT_COMMAND="__nexus_prompt_command;__NEXUS_IN_PROMPT=0"
fi

# OSC sequences inside PS1 must end with BEL: an ST terminator's trailing
# backslash pairs with the readline `\]` close token and leaks a visible
# `]` into the rendered prompt, corrupting its width calculation.
PS1="${PS1:-}"$'\[\033]633;Nexus;session='"${NEXUS_SESSION_ID}"$';version=2;shell=bash;event=bootstrap-prompt-ready;caps=bootstrap\a\033]633;Nexus;session='"${NEXUS_SESSION_ID}"$';version=2;shell=bash;event=B;caps='"\${__NEXUS_DEFAULT_CAPS}"$'\a\033]133;B\a\]'

# Bash offers no fully composable DEBUG trap API. Chain instead of drop: save
# a pre-existing DEBUG trap action, install ours, and re-eval the saved action
# from __nexus_preexec at real command start. Installed after the PS1
# assignment so the trap cannot fire a phantom 133;C for that statement.
if [[ -z "$(trap -p DEBUG)" ]]; then
    trap '__nexus_preexec' DEBUG
else
    __NEXUS_CHAINED_DEBUG_TRAP="$(trap -p DEBUG)"
    __NEXUS_CHAINED_DEBUG_TRAP="${__NEXUS_CHAINED_DEBUG_TRAP#trap -- }"
    __NEXUS_CHAINED_DEBUG_TRAP="${__NEXUS_CHAINED_DEBUG_TRAP#trap }"
    __NEXUS_CHAINED_DEBUG_TRAP="${__NEXUS_CHAINED_DEBUG_TRAP% DEBUG}"
    __NEXUS_CHAINED_DEBUG_TRAP="${__NEXUS_CHAINED_DEBUG_TRAP#\'}"
    __NEXUS_CHAINED_DEBUG_TRAP="${__NEXUS_CHAINED_DEBUG_TRAP%\'}"
    trap '__nexus_preexec' DEBUG
fi
"#;

fn ephemeral_bash_launcher(session_placeholder: &str) -> String {
    let rc = REMOTE_BASH_RCFILE.replace("__NEXUS_REMOTE_SESSION__", session_placeholder);
    let inner = format!(
        "exec bash --noprofile --rcfile <(printf '%s' {}) -i",
        shell_single_quote(&rc)
    );
    format!(
        "NEXUS_REMOTE=1 TERM_PROGRAM=NexusTerminal bash --noprofile --norc -c {}",
        shell_single_quote(&inner)
    )
}

impl Drop for MasterConnection {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug)]
pub(crate) struct ForwardProcess {
    child: Child,
}

impl ForwardProcess {
    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Debug)]
pub(crate) struct ConnectionBroker {
    config: SshConfig,
    capabilities: OpenSshCapabilities,
    /// Whether the discovered client can share one authenticated master.
    ///
    /// Windows OpenSSH does not support `ControlMaster`, so the broker opens a direct `ssh -tt`
    /// session per pane instead of refusing to start. The advisory capability probe and the host
    /// list keep working in both modes.
    multiplexed: bool,
    socket_directory: tempfile::TempDir,
    connections: HashMap<ConnectionKey, Arc<MasterConnection>>,
    forwards: HashMap<crate::model::ForwardId, ForwardProcess>,
    event_tx: flume::Sender<SshEvent>,
    prompt_router: Arc<PromptRouter>,
}

impl ConnectionBroker {
    pub fn new(
        config: SshConfig,
        event_tx: flume::Sender<SshEvent>,
        prompt_router: Arc<PromptRouter>,
    ) -> anyhow::Result<Self> {
        let capabilities = discover_openssh(config.openssh_path.as_deref())?;
        let multiplexed = capabilities.control_master;
        if !multiplexed {
            tracing::info!(
                executable = %capabilities.executable.display(),
                version = %capabilities.version,
                "OpenSSH client cannot multiplex; using direct per-pane sessions"
            );
        }
        let socket_directory = private_tempdir("nxs-")?;
        Ok(Self {
            config,
            capabilities,
            multiplexed,
            socket_directory,
            connections: HashMap::new(),
            forwards: HashMap::new(),
            event_tx,
            prompt_router,
        })
    }

    /// Whether sessions share a `ControlMaster`. `false` means one direct `ssh` process per pane.
    #[must_use]
    pub fn multiplexed(&self) -> bool {
        self.multiplexed
    }

    /// Build the terminal command for a direct session.
    ///
    /// Used when the client cannot multiplex: there is no master to authenticate once, so the
    /// pane's own `ssh -tt` performs authentication and the terminal shows the usual password or
    /// host-key prompt. Remote edits and forwards need a master and stay unavailable.
    pub fn direct_terminal_spec(&self, host: &SshHost) -> SshTerminalSpec {
        let connection_id = ConnectionId::new();
        let _ = self.event_tx.try_send(SshEvent::ConnectionStatus {
            host_id: host.id,
            connection_id: Some(connection_id),
            status: ConnectionStatus::Connected,
            detail: Some(
                "Direct OpenSSH session (this client does not support ControlMaster)".to_owned(),
            ),
        });
        terminal_spec_for(
            host,
            connection_id,
            &self.capabilities.executable,
            None,
            Some(&self.config),
            &[],
        )
    }

    #[must_use]
    pub fn capabilities(&self) -> OpenSshCapabilities {
        self.capabilities.clone()
    }

    pub fn connect(&mut self, host: &SshHost) -> anyhow::Result<Arc<MasterConnection>> {
        let key = connection_key(host);
        if let Some(connection) = self.connections.get(&key) {
            if connection.host.remote_mode == host.remote_mode && self.check(connection) {
                return Ok(Arc::clone(connection));
            }
            tracing::info!(
                host_id = %host.id,
                previous_mode = ?connection.host.remote_mode,
                requested_mode = ?host.remote_mode,
                "restarting SSH ControlMaster because the effective remote mode changed"
            );
            connection.stop();
        }
        self.connections.remove(&key);
        if self.connections.len() >= self.config.max_connections {
            anyhow::bail!("SSH connection limit reached")
        }

        let connection_id = ConnectionId::new();
        let _ = self.event_tx.try_send(SshEvent::ConnectionStatus {
            host_id: host.id,
            connection_id: Some(connection_id),
            status: ConnectionStatus::Resolving,
            detail: Some("Preparing the OpenSSH profile and private control socket".to_owned()),
        });
        let socket_path = self.socket_directory.path().join(control_socket_name(&key));
        validate_unix_socket_path(&socket_path)?;
        let _ = fs::remove_file(&socket_path);
        let askpass = AskpassBroker::start(
            host.id,
            Some(connection_id),
            &PasswordReference::for_host(host),
            self.event_tx.clone(),
            &self.prompt_router,
        )?;
        let _ = self.event_tx.try_send(SshEvent::ConnectionStatus {
            host_id: host.id,
            connection_id: Some(connection_id),
            status: ConnectionStatus::Authenticating,
            detail: Some(
                "Starting OpenSSH ControlMaster and waiting for host-key/authentication".to_owned(),
            ),
        });
        let mut command = nexus_process::silent_command(&self.capabilities.executable);
        command
            .args(["-M", "-N"])
            .args(master_args(host, &socket_path, &self.config))
            .arg(host.target())
            .env("SSH_ASKPASS", std::env::current_exe()?)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env("NEXUS_ASKPASS_SOCKET", askpass.socket_path())
            .env("DISPLAY", "nexus:0")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        let stderr_capture = Arc::new(Mutex::new(Vec::new()));
        if let Some(stderr) = child.stderr.take() {
            spawn_stderr_drain(host.id, stderr, Arc::clone(&stderr_capture));
        }
        let deadline = Instant::now() + Duration::from_millis(self.config.connect_timeout_ms);
        let mut socket_stage_emitted = false;
        loop {
            // Avoid spawning `ssh -O check` repeatedly before OpenSSH has even
            // created the control socket. This also makes connection startup
            // noticeably less process-heavy on macOS.
            if socket_path.exists() {
                if !socket_stage_emitted {
                    socket_stage_emitted = true;
                    let _ = self.event_tx.try_send(SshEvent::ConnectionStatus {
                        host_id: host.id,
                        connection_id: Some(connection_id),
                        status: ConnectionStatus::Authenticating,
                        detail: Some(
                            "Control socket created; verifying the authenticated master".to_owned(),
                        ),
                    });
                }
                if self.check_socket(&socket_path, host) {
                    break;
                }
            }
            if let Some(status) = child.try_wait()? {
                let diagnostic = captured_stderr(&stderr_capture);
                anyhow::bail!(
                    "OpenSSH master exited with {status}: {}",
                    if diagnostic.is_empty() {
                        "no diagnostic output"
                    } else {
                        diagnostic.as_str()
                    }
                );
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                let diagnostic = captured_stderr(&stderr_capture);
                anyhow::bail!(
                    "timed out waiting for OpenSSH master connection{}",
                    if diagnostic.is_empty() {
                        String::new()
                    } else {
                        format!(": {diagnostic}")
                    }
                )
            }
            thread::sleep(Duration::from_millis(25));
        }
        // The authenticated control socket can become visible a few scheduler ticks before
        // the dedicated stderr drain has copied the last Banner bytes. Give that already-live
        // drain one bounded scheduling opportunity; this is connection setup, never UI work.
        thread::sleep(Duration::from_millis(10));
        let connection_welcome = captured_connection_welcome(&stderr_capture);
        let connection = Arc::new(MasterConnection {
            id: connection_id,
            host: host.clone(),
            socket_path,
            child: Mutex::new(child),
            _askpass: askpass,
            ssh: self.capabilities.executable.clone(),
            connection_welcome,
            stopped: AtomicBool::new(false),
        });
        self.connections.insert(key, Arc::clone(&connection));
        let _ = self.event_tx.send(SshEvent::ConnectionStatus {
            host_id: host.id,
            connection_id: Some(connection_id),
            status: ConnectionStatus::Connected,
            detail: Some("Authenticated OpenSSH master is ready".to_owned()),
        });
        Ok(connection)
    }

    pub fn connection_for_host(
        &self,
        host_id: crate::model::SshHostId,
    ) -> Option<Arc<MasterConnection>> {
        self.connections
            .values()
            .find(|connection| connection.host.id == host_id)
            .cloned()
    }

    pub fn disconnect_host(&mut self, host_id: crate::model::SshHostId) -> bool {
        let key = self
            .connections
            .iter()
            .find_map(|(key, connection)| (connection.host.id == host_id).then(|| key.clone()));
        let Some(key) = key else {
            return false;
        };
        if let Some(connection) = self.connections.remove(&key) {
            connection.stop();
            let _ = self.event_tx.send(SshEvent::ConnectionStatus {
                host_id,
                connection_id: Some(connection.id),
                status: ConnectionStatus::Offline,
                detail: None,
            });
        }
        true
    }

    /// Probe existing `ControlMaster` sockets and publish status changes without
    /// waiting for the next user action. Network loss, server shutdown, and a
    /// remotely terminated master therefore become visible in the host panel.
    pub fn poll_connections(&mut self) {
        let dead = self
            .connections
            .iter()
            .filter(|(_, connection)| !self.check(connection))
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();
        for key in dead {
            if let Some(connection) = self.connections.remove(&key) {
                let host_id = connection.host.id;
                let connection_id = connection.id;
                connection.stop();
                let _ = self.event_tx.send(SshEvent::ConnectionStatus {
                    host_id,
                    connection_id: Some(connection_id),
                    status: ConnectionStatus::Offline,
                    detail: Some(
                        "OpenSSH master is no longer reachable; reconnect to continue".to_owned(),
                    ),
                });
            }
        }
    }

    pub fn start_forward(&mut self, spec: &ForwardSpec) -> anyhow::Result<()> {
        let connection = self
            .connection_for_host(spec.host_id)
            .ok_or_else(|| anyhow::anyhow!("host is not connected"))?;
        if spec.exposes_publicly() {
            let _ = self.event_tx.try_send(SshEvent::Warning(format!(
                "Forward {} binds to {}; verify firewall exposure",
                spec.id, spec.bind_address
            )));
        }
        let forwarding = forwarding_argument(spec)?;
        let mut command = nexus_process::silent_command(&self.capabilities.executable);
        command
            .arg("-N")
            .args(control_client_args(
                &connection.socket_path,
                &connection.host,
            ))
            .arg(forwarding.0)
            .arg(forwarding.1)
            .arg(connection.host.target())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        if let Some(stderr) = child.stderr.take() {
            let event_tx = self.event_tx.clone();
            let forward_id = spec.id;
            let _ = thread::Builder::new()
                .name(format!("nexus-ssh-forward-stderr-{forward_id}"))
                .spawn(move || {
                    let mut bytes = Vec::new();
                    let _ = stderr
                        .take(ERROR_CAPTURE_LIMIT as u64)
                        .read_to_end(&mut bytes);
                    let message = String::from_utf8_lossy(&bytes).trim().to_owned();
                    if !message.is_empty() {
                        let _ = event_tx.try_send(SshEvent::ForwardStatus {
                            id: forward_id,
                            running: false,
                            detail: Some(message),
                        });
                    }
                });
        }
        self.forwards.insert(spec.id, ForwardProcess { child });
        let _ = self.event_tx.try_send(SshEvent::ForwardStatus {
            id: spec.id,
            running: true,
            detail: None,
        });
        Ok(())
    }

    pub fn stop_forward(&mut self, id: crate::model::ForwardId) -> bool {
        let Some(mut process) = self.forwards.remove(&id) else {
            return false;
        };
        process.stop();
        let _ = self.event_tx.try_send(SshEvent::ForwardStatus {
            id,
            running: false,
            detail: None,
        });
        true
    }

    fn check(&self, connection: &MasterConnection) -> bool {
        self.check_socket(&connection.socket_path, &connection.host)
    }

    fn check_socket(&self, socket_path: &Path, host: &SshHost) -> bool {
        nexus_process::silent_command(&self.capabilities.executable)
            .args(control_client_args(socket_path, host))
            .args([OsString::from("-O"), OsString::from("check")])
            .arg(host.target())
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
}

impl Drop for ConnectionBroker {
    fn drop(&mut self) {
        for (_, mut forward) in self.forwards.drain() {
            forward.stop();
        }
        for (_, connection) in self.connections.drain() {
            connection.stop();
        }
    }
}

pub(crate) fn terminal_command(spec: &SshTerminalSpec) -> nexus_session::SessionCommand {
    let remote_mode = if spec.enhanced_requested {
        RemoteInteractionMode::Enhanced
    } else {
        RemoteInteractionMode::Classic
    };
    let command = nexus_session::SessionCommand::external(
        spec.executable.clone(),
        spec.args.clone(),
        spec.cwd.clone(),
        PaneKind::Ssh {
            host_id: spec.host.id.to_string(),
            connection_id: spec.connection_id.to_string(),
            remote_mode,
        },
    )
    .with_environment(spec.environment.clone())
    .with_startup_output(spec.startup_output.clone());
    if spec.enhanced_requested {
        command.with_integration_timeout(Duration::from_secs(8))
    } else {
        command
    }
}

pub(crate) fn discover_openssh(configured: Option<&Path>) -> anyhow::Result<OpenSshCapabilities> {
    let candidates = configured.map_or_else(openssh_candidates, |path| vec![path.to_path_buf()]);
    let mut failures = Vec::new();
    for executable in candidates {
        let output = match nexus_process::silent_command(&executable)
            .arg("-V")
            .output()
        {
            Ok(output) => output,
            Err(error) => {
                failures.push(format!("{}: {error}", executable.display()));
                continue;
            }
        };
        let version = String::from_utf8_lossy(if output.stderr.is_empty() {
            &output.stdout
        } else {
            &output.stderr
        })
        .trim()
        .to_owned();
        if !output.status.success() && version.is_empty() {
            failures.push(format!("{}: version probe failed", executable.display()));
            continue;
        }
        // Only a POSIX client is probed for multiplexing. Windows OpenSSH answers `ssh -G` but
        // cannot host a ControlMaster, so asking would at best waste a process and at worst make
        // the capability report depend on an option the client silently ignores.
        #[cfg(unix)]
        let multiplex_probe = nexus_process::silent_command(&executable)
            .args([
                "-G",
                "-F",
                "/dev/null",
                "-o",
                "ControlMaster=yes",
                "-o",
                "ControlPersist=1s",
                "localhost",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        #[cfg(not(unix))]
        let multiplex_probe = false;
        return Ok(OpenSshCapabilities {
            executable,
            version,
            control_master: cfg!(unix) && multiplex_probe,
            control_persist: cfg!(unix) && multiplex_probe,
            sftp_subsystem: true,
        });
    }
    anyhow::bail!(
        "unable to locate a working OpenSSH client: {}",
        failures.join("; ")
    )
}

/// Every reasonable location for a system OpenSSH client.
///
/// The GUI process can inherit a PATH snapshot from before OpenSSH was installed or updated
/// (Explorer keeps its environment until sign-out), while the user's shell resolves `ssh`
/// normally. A Go/Electron-style PATH probe therefore produced a false "ssh is not on PATH"
/// toast on Windows. Probe the inbox and stand-alone install directories explicitly before the
/// bare name, so the capability report matches what the terminal can actually run.
fn openssh_candidates() -> Vec<PathBuf> {
    #[allow(unused_mut)]
    let mut candidates = vec![PathBuf::from("/usr/bin/ssh"), PathBuf::from("ssh")];
    #[cfg(windows)]
    {
        use std::env;
        let mut push_if = |path: Option<PathBuf>| {
            if let Some(path) = path
                && !candidates.contains(&path)
            {
                candidates.push(path);
            }
        };
        if let Some(windows_dir) = env::var_os("SystemRoot").or_else(|| env::var_os("WINDIR")) {
            push_if(Some(
                PathBuf::from(windows_dir)
                    .join("System32")
                    .join("OpenSSH")
                    .join("ssh.exe"),
            ));
        }
        if let Some(program_files) = env::var_os("ProgramFiles") {
            push_if(Some(
                PathBuf::from(&program_files)
                    .join("OpenSSH")
                    .join("ssh.exe"),
            ));
            push_if(Some(
                PathBuf::from(program_files)
                    .join("OpenSSH-Win64")
                    .join("ssh.exe"),
            ));
        }
        if let Some(program_files_x86) = env::var_os("ProgramFiles(x86)") {
            push_if(Some(
                PathBuf::from(program_files_x86)
                    .join("OpenSSH")
                    .join("ssh.exe"),
            ));
        }
        if let Some(git) = env::var_os("ProgramFiles") {
            push_if(Some(
                PathBuf::from(git)
                    .join("Git")
                    .join("usr")
                    .join("bin")
                    .join("ssh.exe"),
            ));
        }
    }
    candidates
}

fn spawn_stderr_drain(
    host_id: crate::model::SshHostId,
    mut stderr: impl Read + Send + 'static,
    capture: Arc<Mutex<Vec<u8>>>,
) {
    let _ = thread::Builder::new()
        .name(format!("nexus-ssh-master-stderr-{host_id}"))
        .spawn(move || {
            let mut buffer = [0_u8; 4 * 1024];
            loop {
                match stderr.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(amount) => {
                        let mut stored = capture.lock();
                        let remaining = ERROR_CAPTURE_LIMIT.saturating_sub(stored.len());
                        stored.extend_from_slice(&buffer[..amount.min(remaining)]);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        });
}

fn spawn_bounded_capture_reader(
    name: String,
    mut reader: impl Read + Send + 'static,
    limit: usize,
) -> io::Result<thread::JoinHandle<io::Result<Vec<u8>>>> {
    thread::Builder::new().name(name).spawn(move || {
        let mut stored = Vec::with_capacity(limit.min(8 * 1024));
        let mut buffer = [0_u8; 4 * 1024];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(amount) => {
                    let remaining = limit.saturating_sub(stored.len());
                    stored.extend_from_slice(&buffer[..amount.min(remaining)]);
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(stored)
    })
}

fn join_bounded_capture_reader(
    reader: Option<thread::JoinHandle<io::Result<Vec<u8>>>>,
) -> anyhow::Result<Vec<u8>> {
    let Some(reader) = reader else {
        return Ok(Vec::new());
    };
    reader
        .join()
        .map_err(|_| anyhow::anyhow!("SSH probe capture worker panicked"))?
        .map_err(anyhow::Error::from)
}

fn captured_stderr(capture: &Mutex<Vec<u8>>) -> String {
    let bytes = capture.lock();
    String::from_utf8_lossy(bytes.as_slice()).trim().to_owned()
}

fn captured_connection_welcome(capture: &Mutex<Vec<u8>>) -> Vec<u8> {
    let bytes = capture.lock();
    filtered_connection_welcome(bytes.as_slice())
}

fn filtered_connection_welcome(bytes: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        let text = String::from_utf8_lossy(line);
        let trimmed = text.trim();
        // This line is generated by the local OpenSSH client, not the server Banner. Host-key
        // trust is already represented by Nexus' explicit SSH trust flow and should not be
        // mislabeled as remote welcome content.
        if trimmed.starts_with("Warning: Permanently added ") {
            continue;
        }
        let remaining = WELCOME_CAPTURE_LIMIT.saturating_sub(output.len());
        if remaining == 0 {
            break;
        }
        output.extend_from_slice(&line[..line.len().min(remaining)]);
    }
    while output
        .last()
        .is_some_and(|byte| matches!(*byte, b'\r' | b'\n'))
    {
        output.pop();
    }
    if !output.is_empty() && output.len() < WELCOME_CAPTURE_LIMIT {
        output.push(b'\n');
    }
    output
}

fn append_startup_output(output: &mut Vec<u8>, additional: &[u8]) {
    if additional.is_empty() || output.as_slice() == additional {
        return;
    }
    let remaining = WELCOME_CAPTURE_LIMIT.saturating_sub(output.len());
    if remaining == 0 {
        return;
    }
    if !output.is_empty() && !output.ends_with(b"\n") {
        output.push(b'\n');
    }
    let remaining = WELCOME_CAPTURE_LIMIT.saturating_sub(output.len());
    output.extend_from_slice(&additional[..additional.len().min(remaining)]);
}

fn connection_key(host: &SshHost) -> ConnectionKey {
    ConnectionKey {
        host_id: host.id,
        target: host.target(),
        port: host.port,
        identity_file: host.identity_file.clone(),
        proxy_jump: host.proxy_jump.clone(),
        host_key_policy: host.host_key_policy,
    }
}

fn control_socket_name(key: &ConnectionKey) -> String {
    let mut hasher = Sha256::new();
    hasher.update(key.host_id.0.as_bytes());
    hasher.update(key.target.as_bytes());
    hasher.update(key.port.to_be_bytes());
    if let Some(identity) = &key.identity_file {
        hasher.update(identity.as_os_str().as_encoded_bytes());
    }
    if let Some(jump) = &key.proxy_jump {
        hasher.update(jump.as_bytes());
    }
    hasher.update([key.host_key_policy as u8]);
    let digest = hasher.finalize();
    let mut short = String::with_capacity(24);
    for byte in &digest[..12] {
        let _ = write!(&mut short, "{byte:02x}");
    }
    format!("{short}.sock")
}

fn master_args(host: &SshHost, socket: &Path, config: &SshConfig) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("-S"),
        socket.as_os_str().to_owned(),
        OsString::from("-o"),
        OsString::from("ControlMaster=yes"),
        OsString::from("-o"),
        OsString::from(format!(
            "ControlPersist={}s",
            config.control_persist_seconds
        )),
        OsString::from("-o"),
        OsString::from(format!(
            "ConnectTimeout={}",
            config.connect_timeout_ms.div_ceil(1000)
        )),
        OsString::from("-o"),
        OsString::from(format!(
            "ServerAliveInterval={}",
            config.keepalive_interval_seconds
        )),
        OsString::from("-o"),
        OsString::from(format!(
            "ServerAliveCountMax={}",
            config.keepalive_count_max
        )),
        OsString::from("-o"),
        OsString::from("ForwardAgent=no"),
        OsString::from("-o"),
        OsString::from("ForwardX11=no"),
        OsString::from("-o"),
        OsString::from("UpdateHostKeys=yes"),
        OsString::from("-o"),
        OsString::from(format!(
            "StrictHostKeyChecking={}",
            match host.host_key_policy {
                HostKeyPolicy::Ask => "ask",
                HostKeyPolicy::AcceptNew => "accept-new",
                HostKeyPolicy::Strict => "yes",
            }
        )),
    ];
    if host.ssh_config_alias.is_none() {
        args.extend([OsString::from("-p"), OsString::from(host.port.to_string())]);
        if let Some(identity) = &host.identity_file {
            args.extend([OsString::from("-i"), identity.as_os_str().to_owned()]);
        }
        if let Some(jump) = &host.proxy_jump {
            args.extend([OsString::from("-J"), OsString::from(jump)]);
        }
    }
    args
}

pub(crate) fn control_client_args(socket: &Path, host: &SshHost) -> Vec<OsString> {
    let mut args = vec![OsString::from("-S"), socket.as_os_str().to_owned()];
    if host.ssh_config_alias.is_none() {
        args.extend([OsString::from("-p"), OsString::from(host.port.to_string())]);
    }
    args
}

fn forwarding_argument(spec: &ForwardSpec) -> anyhow::Result<(OsString, OsString)> {
    let flag = match spec.kind {
        ForwardKind::Local => "-L",
        ForwardKind::Remote => "-R",
        ForwardKind::Dynamic => "-D",
    };
    let value = match spec.kind {
        ForwardKind::Dynamic => format!("{}:{}", spec.bind_address, spec.bind_port),
        ForwardKind::Local | ForwardKind::Remote => {
            let target_host = spec
                .target_host
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("forward target host is required"))?;
            let target_port = spec
                .target_port
                .ok_or_else(|| anyhow::anyhow!("forward target port is required"))?;
            format!(
                "{}:{}:{target_host}:{target_port}",
                spec.bind_address, spec.bind_port
            )
        }
    };
    Ok((OsString::from(flag), OsString::from(value)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AuthMode, SshHostDraft};
    use time::OffsetDateTime;

    fn host() -> SshHost {
        let now = OffsetDateTime::UNIX_EPOCH;
        let draft = SshHostDraft {
            label: "Test".to_owned(),
            hostname: "example.com".to_owned(),
            port: 22,
            username: "dev".to_owned(),
            auth_mode: AuthMode::Agent,
            ..SshHostDraft::default()
        };
        SshHost {
            id: draft.id.unwrap_or_default(),
            label: draft.label,
            hostname: draft.hostname,
            port: draft.port,
            username: draft.username,
            ssh_config_alias: None,
            folder: None,
            tags: Vec::new(),
            platform: crate::model::SshHostPlatform::Auto,
            favorite: false,
            auth_mode: draft.auth_mode,
            identity_file: None,
            keychain_ref: None,
            proxy_jump: None,
            initial_remote_path: None,
            remote_shell: None,
            remote_mode: RemoteMode::Classic,
            host_key_policy: HostKeyPolicy::Ask,
            color: None,
            last_connected_at: None,
            created_at: now,
            updated_at: now,
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_explicit_candidates_resolve_an_installed_openssh_client() {
        let candidates = openssh_candidates();
        assert!(
            candidates
                .iter()
                .any(|path| path.to_string_lossy().ends_with("ssh.exe")),
            "the Windows probe must include the inbox/stand-alone ssh.exe locations"
        );
        if candidates.iter().any(|path| path.exists()) {
            assert!(
                discover_openssh(None).is_ok(),
                "an installed OpenSSH client must be found without relying on the GUI PATH"
            );
        }
    }

    /// The advisory probe used to answer "SSH runtime is unavailable" on every Windows host
    /// because the broker refused to start without ControlMaster. The broker must now start in
    /// direct mode, which is what the hosts screen reports.
    #[cfg(windows)]
    #[test]
    fn windows_broker_starts_without_control_master() {
        let (event_tx, _event_rx) = flume::unbounded();
        let broker = ConnectionBroker::new(
            SshConfig::default(),
            event_tx,
            Arc::new(crate::askpass::PromptRouter::default()),
        )
        .expect("the OpenSSH broker must start with an installed client");
        assert!(
            !broker.multiplexed(),
            "Windows OpenSSH has no ControlMaster support; it must use direct sessions"
        );
        assert!(
            broker
                .direct_terminal_spec(&host())
                .args
                .iter()
                .any(|arg| arg == "-tt")
        );
    }

    #[test]
    fn direct_session_has_no_control_socket_and_keeps_password_auth() {
        let host = host();
        let spec = terminal_spec_for(
            &host,
            ConnectionId::new(),
            Path::new("ssh"),
            None,
            None,
            &[],
        );
        let args = spec
            .args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert!(args.iter().any(|arg| arg == "-tt"));
        assert!(!args.iter().any(|arg| arg == "-S"));
        assert!(
            !args.iter().any(|arg| arg == "BatchMode=yes"),
            "a direct session must be able to ask for a password in the terminal"
        );
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "-p" && pair[1] == "22")
        );
        let target = host.target();
        assert_eq!(args.last().map(String::as_str), Some(target.as_str()));
    }

    #[test]
    fn multiplexed_session_attaches_to_the_master_socket() {
        let host = host();
        let socket = Path::new("/tmp/nexus-test.sock");
        let spec = terminal_spec_for(
            &host,
            ConnectionId::new(),
            Path::new("ssh"),
            Some(socket),
            None,
            &[],
        );
        let args = spec
            .args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "-S" && pair[1] == socket.to_string_lossy())
        );
        assert!(args.iter().any(|arg| arg == "BatchMode=yes"));
    }

    #[test]
    fn socket_name_is_short_and_stable() {
        let key = connection_key(&host());
        let name = control_socket_name(&key);
        assert!(name.len() < 40);
        assert_eq!(name, control_socket_name(&key));
    }

    #[test]
    fn control_client_preserves_manual_non_default_port() {
        use std::ffi::OsStr;

        let mut host = host();
        host.port = 2_222;
        let args = control_client_args(Path::new("/tmp/nexus.sock"), &host);
        assert!(args.windows(2).any(|pair| {
            pair[0].as_os_str() == OsStr::new("-p") && pair[1].as_os_str() == OsStr::new("2222")
        }));

        host.ssh_config_alias = Some("configured-host".to_owned());
        let args = control_client_args(Path::new("/tmp/nexus.sock"), &host);
        assert!(
            !args
                .iter()
                .any(|value| value.as_os_str() == OsStr::new("-p"))
        );
    }

    #[test]
    fn public_bind_is_detected() {
        let spec = ForwardSpec {
            id: crate::model::ForwardId::new(),
            host_id: crate::model::SshHostId::new(),
            kind: ForwardKind::Local,
            bind_address: "0.0.0.0".to_owned(),
            bind_port: 8080,
            target_host: Some("127.0.0.1".to_owned()),
            target_port: Some(80),
        };
        assert!(spec.exposes_publicly());
    }

    #[test]
    fn ephemeral_launcher_emits_session_bound_nexus_protocol() {
        let launcher = ephemeral_bash_launcher("__SESSION__");
        assert!(
            launcher.starts_with(
                "NEXUS_REMOTE=1 TERM_PROGRAM=NexusTerminal bash --noprofile --norc -c "
            )
        );
        assert!(launcher.contains("exec bash --noprofile --rcfile <(printf"));
        assert!(launcher.contains("__SESSION__"));
        assert!(launcher.contains("source ~/.bashrc"));
        assert!(launcher.contains("633;Nexus;session=${NEXUS_SESSION_ID};version=${NEXUS_INTEGRATION_VERSION};shell=bash;platform=${NEXUS_REMOTE_PLATFORM};event=${event}"));
        assert!(launcher.contains("HISTCONTROL"));
        assert!(launcher.contains("ignorespace"));
        assert!(launcher.contains("/etc/os-release"));
        assert!(launcher.contains("event=bootstrap-prompt-ready"));
        assert!(launcher.contains("event=B"));
        assert!(launcher.contains("133;B"));
        // PS1 OSC sequences must end with BEL, not ST: an ST terminator's
        // trailing backslash pairs with the readline `\]` close token and
        // leaks a visible `]` into the rendered prompt.
        assert!(launcher.contains(r"caps=bootstrap\a\033]"));
        assert!(launcher.contains(r"event=B;caps="));
        assert!(launcher.contains("__NEXUS_DEFAULT_CAPS"));
        assert!(launcher.contains(r"133;B\a\]"));
        assert!(!launcher.contains(r"133;B\033\\"));
        assert!(launcher.contains("line-clear"));
        assert!(launcher.contains("line-report"));
        assert!(launcher.contains("__nexus_report_line"));
        assert!(launcher.contains(r"\e\C-_"));
        assert!(launcher.contains("kill-whole-line"));
        assert!(launcher.contains(r"\e[99;78~"));
        assert!(!launcher.contains("633;NEXUS_REMOTE;1"));
        assert!(!launcher.contains("$SHELL -l"));
        // A pre-existing DEBUG trap must be chained, not dropped: the action
        // is saved to __NEXUS_CHAINED_DEBUG_TRAP and re-eval'd from
        // __nexus_preexec, then our trap is installed unconditionally. The
        // rcfile passes through shell_single_quote twice (the printf
        // argument, then the outer bash -c), so every rcfile ' becomes
        // '\''\'\'''\'' in the launcher string; escape_like_launcher
        // reproduces that two-pass escaping exactly.
        // Two identical passes on purpose: the rcfile text is single-quoted once for the printf
        // argument and once more for the outer `bash -c`, so the escaping really is applied
        // twice. Collapsing them into one `replace` (clippy's `collapsible_str_replace`
        // suggestion) would apply it a single time and stop modelling the launcher.
        #[allow(clippy::collapsible_str_replace)]
        let escape_like_launcher = |text: &str| text.replace('\'', "'\\''").replace('\'', "'\\''");
        assert!(launcher.contains("__NEXUS_CHAINED_DEBUG_TRAP"));
        assert!(launcher.contains(r#"eval "$__NEXUS_CHAINED_DEBUG_TRAP""#));
        assert!(launcher.contains(&escape_like_launcher(r"trap '__nexus_preexec' DEBUG")));
        assert!(launcher.contains("trap -p DEBUG"));
        assert!(launcher.contains(&escape_like_launcher(
            r#"__NEXUS_CHAINED_DEBUG_TRAP="${__NEXUS_CHAINED_DEBUG_TRAP#\'}""#
        )));
        assert!(launcher.contains(&escape_like_launcher(
            r#"__NEXUS_CHAINED_DEBUG_TRAP="${__NEXUS_CHAINED_DEBUG_TRAP%\'}""#
        )));
        assert!(!launcher.contains("__NEXUS_BASH_DEBUG_TRAP_CONFLICT"));
    }

    #[test]
    fn shell_single_quote_does_not_leave_literal_quotes_open() {
        assert_eq!(shell_single_quote("a'b"), "'a'\\''b'");
    }

    #[test]
    fn bash_probe_keeps_successful_prelude_outside_the_version_marker() {
        let probe = parse_bash_probe_output(
            "Welcome to Ubuntu 24.04 LTS\r\nNEXUS_BASH:5.2.21(1)-release\n",
            "Authorized access only\n",
        )
        .expect("valid Bash probe");
        assert_eq!(probe.version, "5.2.21(1)-release");
        let startup = String::from_utf8(probe.startup_output).expect("utf8 fixture");
        assert!(startup.contains("Welcome to Ubuntu 24.04 LTS"));
        assert!(startup.contains("Authorized access only"));
        assert!(!startup.contains("NEXUS_BASH:"));
    }

    #[test]
    fn bash_probe_rejects_git_bash_behind_a_windows_openssh_server() {
        let error = parse_bash_probe_output(
            "NEXUS_BASH:5.2.26(1)-release\r\nNEXUS_UNAME:MINGW64_NT-10.0-19045\r\n",
            "",
        )
        .expect_err("Git Bash on Windows must fall back to classic SSH");
        assert!(
            error.to_string().contains("Windows OpenSSH host"),
            "{error}"
        );
    }

    #[test]
    fn bash_probe_accepts_linux_uname() {
        let probe =
            parse_bash_probe_output("NEXUS_BASH:5.2.21(1)-release\r\nNEXUS_UNAME:Linux\r\n", "")
                .expect("Linux Bash probe");
        assert_eq!(probe.version, "5.2.21(1)-release");
    }

    #[test]
    fn enhanced_probe_is_guarded_against_non_posix_shells() {
        assert!(ENHANCED_BASH_PROBE.starts_with("unset NEXUS_WINDOWS && bash "));
        assert!(ENHANCED_BASH_PROBE.contains("NEXUS_UNAME"));
    }

    #[test]
    fn enhanced_probe_reads_only_cached_motd_and_honors_hushlogin() {
        assert!(ENHANCED_BASH_PROBE.contains("/run/motd.dynamic"));
        assert!(ENHANCED_BASH_PROBE.contains("/etc/motd"));
        assert!(ENHANCED_BASH_PROBE.contains(r#"[ ! -e "$HOME/.hushlogin" ]"#));
        assert!(!ENHANCED_BASH_PROBE.contains(r#"\"$HOME/.hushlogin\""#));
        assert!(ENHANCED_BASH_PROBE.contains("NEXUS_BASH:%s"));
        assert!(!ENHANCED_BASH_PROBE.contains("update-motd"));
        assert!(!ENHANCED_BASH_PROBE.contains("run-parts"));
    }

    #[test]
    fn connection_welcome_preserves_server_banner_and_drops_local_known_hosts_notice() {
        let capture = Mutex::new(
            b"Warning: Permanently added 'example.com' (ED25519) to the list of known hosts.\r\n\
              Authorized access only\r\nWelcome to Ubuntu 24.04 LTS\r\n"
                .to_vec(),
        );
        let welcome = captured_connection_welcome(&capture);
        let welcome = String::from_utf8(welcome).expect("utf8 fixture");
        assert!(!welcome.contains("Permanently added"));
        assert!(welcome.contains("Authorized access only"));
        assert!(welcome.contains("Welcome to Ubuntu 24.04 LTS"));
        assert!(welcome.ends_with('\n'));
    }

    #[test]
    fn connection_welcome_is_bounded() {
        let capture = Mutex::new(vec![b'x'; ERROR_CAPTURE_LIMIT]);
        let welcome = captured_connection_welcome(&capture);
        assert!(welcome.len() <= WELCOME_CAPTURE_LIMIT);
    }
}
