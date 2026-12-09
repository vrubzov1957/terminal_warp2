use crate::context::Context;
use crate::error::{CliError, Result};
use nexus_client::{RemoteHostStore, SshEndpoint, connect_endpoint};
use serde_json::json;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

const REMOTE_BIN: &str = "$HOME/.local/bin/nexus-daemon";
const UNIT_PATH: &str = "$HOME/.config/systemd/user/nexus-daemon.service";
/// Stable, short path that works without `XDG_RUNTIME_DIR` and fits Linux `sockaddr_un`.
const REMOTE_SOCKET: &str = "$HOME/.local/state/nexus-daemon.sock";

pub fn start(context: &Context) -> Result<i32> {
    let client = if context.server.is_some() {
        // An explicit endpoint is never started implicitly: the caller owns that server.
        context.connect()?
    } else {
        context.connect_or_start()?
    };
    let status = client.status()?;
    if context.json {
        context.write_json(&json!({
            "started": true,
            "pid": status.pid,
            "endpoint": status.socket,
            "protocol": status.protocol,
            "nexus_version": status.product_version,
        }))?;
    } else {
        context.write_text(&format!(
            "Nexus daemon ready\nendpoint: {}\npid: {}\n",
            status.socket, status.pid
        ))?;
    }
    Ok(0)
}

pub fn stop(context: &Context, if_idle: bool) -> Result<i32> {
    let Some(info) = nexus_client::inspect_daemon(&context.endpoint)? else {
        if context.json {
            context.write_json(&json!({
                "stopped": false,
                "running": false,
                "endpoint": context.endpoint,
            }))?;
        } else {
            context.write_text("No Nexus daemon is running\n")?;
        }
        return Ok(0);
    };
    if if_idle && (info.alive_panes > 0 || info.clients > 0) {
        if context.json {
            context.write_json(&json!({
                "stopped": false,
                "running": true,
                "idle": false,
                "pid": info.pid,
                "alive_panes": info.alive_panes,
                "clients": info.clients,
            }))?;
        } else {
            context.write_text(&format!(
                "Nexus daemon is not idle ({} live pane(s), {} client(s)); left running\n",
                info.alive_panes, info.clients
            ))?;
        }
        // Rex treats a refused --if-idle as a command failure so scripts can react.
        return Ok(1);
    }
    let stopped = nexus_client::stop_daemon(&context.endpoint)?;
    if context.json {
        context.write_json(&json!({
            "stopped": stopped,
            "running": false,
            "endpoint": context.endpoint,
            "pid": info.pid,
            "protocol": info.protocol,
            "nexus_version": info.product_version,
        }))?;
    } else {
        context.write_text("Nexus daemon stopped; every pane it owned was terminated\n")?;
    }
    Ok(0)
}

/// Replace the local daemon with this build, even when an old daemon still owns panes. This is
/// the explicit form of the GUI's "Restart Background Sessions"; it never touches a remote host.
pub fn restart(context: &Context) -> Result<i32> {
    if context.server.is_some() || context.endpoint.starts_with("ssh://") {
        return Err(CliError::Usage(
            "`nexus server restart` only manages the local daemon; use `nexus server update` for \
             a remote helper or stop/start an explicit endpoint"
                .to_owned(),
        ));
    }
    let previous = nexus_client::inspect_local_daemon().ok().flatten();
    let client = nexus_client::restart_global()?;
    let status = client.status()?;
    if context.json {
        context.write_json(&json!({
            "restarted": true,
            "pid": status.pid,
            "endpoint": status.socket,
            "protocol": status.protocol,
            "nexus_version": status.product_version,
            "previous_pid": previous.as_ref().map(|info| info.pid),
            "previous_protocol": previous.as_ref().map(|info| info.protocol),
            "previous_alive_panes": previous.as_ref().map(|info| info.alive_panes),
        }))?;
    } else {
        context.write_text(&format!(
            "Nexus daemon restarted (PID {}). The previous daemon's panes ended; the app restores \
             its layout on the next launch.\n",
            status.pid
        ))?;
    }
    Ok(0)
}

/// Check (and when idle, replace) the Linux helper on one host or every stored host.
///
/// This is the explicit form of the app's background updater. The comparison is the helper
/// digest, so a local rebuild with an unchanged version string is still deployed. `--force`
/// replaces the helper even when the remote daemon owns live panes.
pub fn update(context: &Context, endpoint: Option<&str>, all: bool, force: bool) -> Result<i32> {
    let policy = if force {
        nexus_client::HelperUpdatePolicy::Force
    } else {
        nexus_client::HelperUpdatePolicy::IdleOnly
    };
    let mut targets: Vec<(String, String)> = Vec::new();
    if all {
        let store = RemoteHostStore::open_default().map_err(|error| {
            CliError::Command(format!("cannot open the Nexus host inventory: {error}"))
        })?;
        for host in store.load().map_err(|error| {
            CliError::Command(format!("cannot read the Nexus host inventory: {error}"))
        })? {
            if let Some(endpoint) = host.endpoint().map(str::to_owned) {
                targets.push((host.label, endpoint));
            }
        }
    } else {
        let target = endpoint.ok_or_else(|| {
            CliError::Usage(
                "name a host, an ssh:// endpoint, or pass --all: `nexus server update HOST`"
                    .to_owned(),
            )
        })?;
        let resolved = if target.starts_with("ssh://") {
            target.to_owned()
        } else {
            RemoteHostStore::open_default()
                .ok()
                .and_then(|store| store.resolve(target))
                .unwrap_or_else(|| target.to_owned())
        };
        if !resolved.starts_with("ssh://") {
            return Err(CliError::Usage(format!(
                "{target:?} is not a remote ssh:// host; the local helper is the app itself and \
                 is replaced by installing a new Nexus build"
            )));
        }
        targets.push((target.to_owned(), resolved));
    }
    if targets.is_empty() {
        context.write_text("No remote hosts to update.\n")?;
        return Ok(0);
    }

    let mut rows = vec![vec![
        "HOST".to_owned(),
        "STATUS".to_owned(),
        "VERSION".to_owned(),
        "DETAIL".to_owned(),
    ]];
    let mut records = Vec::new();
    let mut failed = false;
    for (label, endpoint) in targets {
        match nexus_client::update_remote_helper(&endpoint, policy) {
            Ok(update) => {
                records.push(json!({
                    "label": label,
                    "endpoint": endpoint,
                    "updated": update.updated,
                    "deferred": update.deferred,
                    "up_to_date": update.up_to_date,
                    "protocol": update.protocol,
                    "version": update.version,
                    "digest": update.digest,
                    "previous_digest": update.previous_digest,
                    "detail": update.detail,
                }));
                rows.push(vec![
                    label,
                    if update.updated {
                        "updated".to_owned()
                    } else if update.deferred {
                        "deferred".to_owned()
                    } else {
                        "current".to_owned()
                    },
                    update.version.unwrap_or_default(),
                    update.detail,
                ]);
            }
            Err(error) => {
                failed = true;
                records.push(json!({
                    "label": label,
                    "endpoint": endpoint,
                    "updated": false,
                    "error": error.to_string(),
                }));
                rows.push(vec![
                    label,
                    "failed".to_owned(),
                    String::new(),
                    error.to_string(),
                ]);
            }
        }
    }
    if context.json {
        context.write_json(&json!({"hosts": records, "all_updated": !failed}))?;
    } else {
        crate::context::write_table(&rows);
    }
    Ok(i32::from(failed))
}

#[derive(Debug, Default)]
pub struct InstallOptions {
    pub endpoint: Option<String>,
    pub label: Option<String>,
    pub daemon_binary: Option<PathBuf>,
    pub user_only: bool,
}

/// Install the remote helper by copying a static binary over the user's SSH connection.
///
/// There is deliberately no package repository: Nexus ships one self-contained Linux executable
/// per architecture, and the same file works on musl or glibc hosts. The user's SSH keys and
/// `~/.ssh/config` are the only credentials involved.
pub fn install(context: &Context, options: &InstallOptions) -> Result<i32> {
    let endpoint = match options.endpoint.as_deref() {
        Some(endpoint) if endpoint.starts_with("ssh://") => endpoint.to_owned(),
        Some(endpoint) => {
            return Err(CliError::Usage(format!(
                "{endpoint:?} is not a remote endpoint; remote install expects ssh://[user@]host"
            )));
        }
        None => {
            return Err(CliError::Usage(
                "remote install needs an endpoint: nexus server install ssh://user@host".to_owned(),
            ));
        }
    };
    let ssh = SshEndpoint::parse(&endpoint).map_err(|error| CliError::Usage(error.to_string()))?;
    let arch = remote_arch(&ssh)?;
    let helper = find_helper(options.daemon_binary.as_deref(), &arch)?;
    let bytes = fs::metadata(&helper).map_or(0, |meta| meta.len());

    upload_helper(&ssh, &helper)?;
    write_unit(&ssh)?;
    // Enable linger before the first `systemctl --user` call: a fresh account reached over a
    // non-interactive ssh connection may not have a running user manager yet.
    let linger = enable_linger(&ssh, options.user_only)?;
    start_service(&ssh)?;
    let remote_endpoint = remote_endpoint(&ssh)?;

    // Verify through the same tunnel a normal client uses, not by trusting systemctl output.
    let client = connect_endpoint(&endpoint, "nexus-install").map_err(|error| {
        CliError::Unavailable(format!("installed, but the tunnel failed: {error}"))
    })?;
    let status = client.status()?;
    client.close();

    let label = options
        .label
        .clone()
        .unwrap_or_else(|| ssh.destination.clone());
    let host = match RemoteHostStore::open_default() {
        Ok(store) => match store.add(&label, vec![endpoint.clone()]) {
            Ok(host) => Some(host),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => store.find(&label),
            Err(error) => {
                return Err(CliError::Command(format!(
                    "the helper is installed, but the host inventory could not be updated: {error}"
                )));
            }
        },
        Err(error) => {
            return Err(CliError::Command(format!(
                "the helper is installed, but the host inventory is unavailable: {error}"
            )));
        }
    };

    if context.json {
        context.write_json(&json!({
            "installed": true,
            "endpoint": endpoint,
            "label": label,
            "host_id": host.as_ref().map(|host| host.id.clone()),
            "remote_endpoint": remote_endpoint,
            "arch": arch,
            "helper": helper.display().to_string(),
            "helper_bytes": bytes,
            "version": status.product_version,
            "protocol": status.protocol,
            "linger": linger,
        }))?;
    } else {
        context.write_text(&format!(
            "Installed Nexus daemon on {}\n\
             helper: {}\n\
             remote endpoint: {}\n\
             version: {} (protocol {})\n\
             linger: {}\n\
             host: {}\n\
             Reach it with: nexus -S {}\n",
            ssh.destination,
            helper.display(),
            remote_endpoint,
            status.product_version,
            status.protocol,
            linger,
            label,
            label,
        ))?;
    }
    Ok(0)
}

pub fn uninstall(context: &Context, endpoint: &str) -> Result<i32> {
    let ssh = SshEndpoint::parse(endpoint).map_err(|error| CliError::Usage(error.to_string()))?;
    let script = format!(
        "systemctl --user disable --now nexus-daemon.service >/dev/null 2>&1 || true; \
         rm -f {UNIT_PATH} {REMOTE_BIN} \"$HOME/.config/nexus/remote-endpoint\"; \
         systemctl --user daemon-reload >/dev/null 2>&1 || true; \
         echo removed"
    );
    run_ssh(&ssh, &script)?;
    if context.json {
        context.write_json(&json!({"uninstalled": true, "endpoint": endpoint}))?;
    } else {
        context.write_text(&format!(
            "Removed the Nexus helper and user service from {}\n\
             The host entry was kept; remove it with: nexus hosts remove {}\n",
            ssh.destination, ssh.destination
        ))?;
    }
    Ok(0)
}

fn remote_arch(ssh: &SshEndpoint) -> Result<String> {
    let output = run_ssh(ssh, "uname -sm")?;
    let line = String::from_utf8_lossy(&output.stdout);
    let line = line.trim();
    let arch = match line {
        "Linux x86_64" => "x86_64",
        "Linux aarch64" | "Linux arm64" => "aarch64",
        other => {
            return Err(CliError::Unavailable(format!(
                "remote host reports {other:?}; Nexus ships Linux x86_64 and aarch64 helpers"
            )));
        }
    };
    Ok(arch.to_owned())
}

fn find_helper(explicit: Option<&Path>, arch: &str) -> Result<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(path) = explicit {
        if !path.is_file() {
            return Err(CliError::Unavailable(format!(
                "helper binary {} does not exist",
                path.display()
            )));
        }
        if !is_linux_elf(path, arch) {
            return Err(CliError::Unavailable(format!(
                "{} is not a Linux {arch} ELF helper; rebuild it for the remote architecture",
                path.display()
            )));
        }
        return Ok(path.to_path_buf());
    }
    if let Ok(path) = std::env::var("NEXUS_DAEMON_BINARY") {
        let path = PathBuf::from(path);
        if path.is_file() {
            if !is_linux_elf(&path, arch) {
                return Err(CliError::Unavailable(format!(
                    "NEXUS_DAEMON_BINARY={} is not a Linux {arch} ELF helper",
                    path.display()
                )));
            }
            return Ok(path);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(directory) = exe.parent()
    {
        // Installed macOS app: Resources/linux/<arch>/nexus-daemon. Check this before the
        // sibling daemon, which is a macOS executable when the GUI runs on macOS.
        if let Some(contents) = directory.parent() {
            candidates.push(
                contents
                    .join("Resources/linux")
                    .join(arch)
                    .join("nexus-daemon"),
            );
        }
        candidates.push(directory.join("nexus-daemon"));
    }
    if let Ok(current) = std::env::current_dir() {
        candidates.push(
            current
                .join("target")
                .join(format!("{arch}-unknown-linux-musl"))
                .join("release/nexus-daemon"),
        );
        candidates.push(
            current
                .join("dist/linux-helper")
                .join(arch)
                .join("nexus-daemon"),
        );
        candidates.push(current.join("target/release/nexus-daemon"));
    }
    for candidate in candidates {
        if candidate.is_file() && is_linux_elf(&candidate, arch) {
            return Ok(candidate);
        }
    }
    Err(CliError::Unavailable(format!(
        "cannot find a Linux {arch} helper binary. Build it with `cargo zigbuild --release \
         -p nexus-daemon --target {arch}-unknown-linux-musl` or pass --daemon-binary PATH"
    )))
}

/// A local build tree can contain a macOS `nexus-daemon` next to a Linux helper, and uploading
/// the wrong file would produce a confusing remote "exec format error". Verify the ELF header and
/// machine before copying.
fn is_linux_elf(path: &Path, arch: &str) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    if bytes.len() < 20 || &bytes[..4] != b"\x7fELF" {
        return false;
    }
    let machine = u16::from_le_bytes([bytes[18], bytes[19]]);
    match arch {
        "x86_64" => machine == 0x3e,
        "aarch64" => machine == 0xb7,
        _ => false,
    }
}

fn upload_helper(ssh: &SshEndpoint, helper: &Path) -> Result<()> {
    let script = format!(
        "mkdir -p \"$HOME/.local/bin\" && cat > {REMOTE_BIN}.new && chmod 755 {REMOTE_BIN}.new \
         && mv {REMOTE_BIN}.new {REMOTE_BIN}"
    );
    let file = fs::File::open(helper).map_err(|error| {
        CliError::Unavailable(format!("cannot open helper {}: {error}", helper.display()))
    })?;
    let mut command = ssh_command(ssh);
    command
        .arg(&ssh.destination)
        .arg(&script)
        .stdin(Stdio::from(file))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = command
        .output()
        .map_err(|error| CliError::Unavailable(error.to_string()))?;
    if !output.status.success() {
        return Err(CliError::Unavailable(format!(
            "uploading the helper to {} failed: {}",
            ssh.destination,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(())
}

fn write_unit(ssh: &SshEndpoint) -> Result<()> {
    let unit = "[Unit]\n\
         Description=Nexus terminal daemon\n\
         After=network.target\n\n\
         [Service]\n\
         ExecStartPre=-/bin/mkdir -p %h/.local/state\n\
         ExecStart=%h/.local/bin/nexus-daemon run --idle-timeout 0 \
         --socket %h/.local/state/nexus-daemon.sock\n\
         Restart=on-failure\n\
         RestartSec=1\n\
         KillMode=mixed\n\n\
         [Install]\n\
         WantedBy=default.target\n";
    let script = format!(
        "mkdir -p \"$HOME/.config/systemd/user\" \"$HOME/.config/nexus\" \"$HOME/.local/state\" && \
         printf '%s\\n' {REMOTE_SOCKET} > \"$HOME/.config/nexus/remote-endpoint\" && \
         cat > {UNIT_PATH}"
    );
    let mut command = ssh_command(ssh);
    command
        .arg(&ssh.destination)
        .arg(&script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| CliError::Unavailable(error.to_string()))?;
    child
        .stdin
        .as_mut()
        .ok_or_else(|| CliError::Unavailable("ssh stdin is unavailable".to_owned()))?
        .write_all(unit.as_bytes())
        .map_err(|error| CliError::Unavailable(error.to_string()))?;
    let output = child
        .wait_with_output()
        .map_err(|error| CliError::Unavailable(error.to_string()))?;
    if !output.status.success() {
        return Err(CliError::Unavailable(format!(
            "installing the user service on {} failed: {}",
            ssh.destination,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(())
}

fn enable_linger(ssh: &SshEndpoint, user_only: bool) -> Result<String> {
    if user_only {
        return Ok("login only (--user; not enabled at boot)".to_owned());
    }
    let script = "u=\"$(id -un)\"; s=\"$(loginctl show-user \"$u\" -p Linger --value 2>/dev/null)\"; \
                  if [ \"$s\" = \"yes\" ]; then echo yes; \
                  elif loginctl enable-linger \"$u\" >/dev/null 2>&1; then echo enabled; \
                  else echo no; fi";
    let output = run_ssh(ssh, script)?;
    let status = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok(match status.as_str() {
        "yes" => "on".to_owned(),
        "enabled" => "enabled".to_owned(),
        _ => "off (sessions stop at logout; run `loginctl enable-linger` there)".to_owned(),
    })
}

fn start_service(ssh: &SshEndpoint) -> Result<()> {
    let script = "systemctl --user daemon-reload && \
                  systemctl --user enable nexus-daemon.service && \
                  systemctl --user restart nexus-daemon.service";
    run_ssh(ssh, script).map(|_| ())
}

fn remote_endpoint(ssh: &SshEndpoint) -> Result<String> {
    let script = format!(
        "if [ -x {REMOTE_BIN} ]; then {REMOTE_BIN} --print-endpoint; \
         else echo missing; exit 127; fi"
    );
    let output = run_ssh(ssh, &script)?;
    if !output.status.success() {
        return Err(CliError::Unavailable(format!(
            "the helper on {} did not print its endpoint: {}",
            ssh.destination,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn run_ssh(ssh: &SshEndpoint, script: &str) -> Result<Output> {
    let output = ssh_command(ssh)
        .arg(&ssh.destination)
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|error| CliError::Unavailable(format!("cannot run ssh: {error}")))?;
    if !output.status.success() {
        return Err(CliError::Unavailable(format!(
            "ssh {} failed: {}",
            ssh.destination,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(output)
}

fn ssh_command(ssh: &SshEndpoint) -> Command {
    let mut command = Command::new("ssh");
    command
        .arg("-T")
        .arg("-o")
        .arg("BatchMode=yes")
        .arg("-o")
        .arg("ConnectTimeout=15");
    if let Some(port) = ssh.port {
        command.arg("-p").arg(port.to_string());
    }
    command
}
