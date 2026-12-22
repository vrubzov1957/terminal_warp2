//! End-to-end daemon/client contract.
//!
//! Spawns a real `nexus-daemon` against an isolated `HOME`, attaches a pane through
//! `nexus-client`, proves that output and input cross the socket, closes the client (the GUI
//! quitting) and reattaches the same `pane_key` to prove the PTY outlived it.
//!
//! Runs on macOS, Linux and Windows. Windows uses an `AF_UNIX` socket in the isolated profile's
//! temp directory; the shell and commands are chosen per platform.

use nexus_client::{DaemonClient, control_daemon, inspect_daemon};
use nexus_domain::{
    LayoutAxis, LayoutCommand, LayoutPane, LayoutPaneKind, SessionEndpoint, ShellConfig,
    TerminalDimensions, VtEngineKind,
};
use nexus_ipc::{ControlAction, PaneMeta, PaneSpawnSpec, TerminalLaunchSettings};
use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const PANE_KEY: &str = "pane-156-integration";

struct DaemonProcess {
    child: Child,
}

impl DaemonProcess {
    fn wait_for_exit(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(_)) => return true,
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => return false,
            }
        }
        false
    }
}

impl Drop for DaemonProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Keep the daemon's record, config, cache and runtime endpoint inside the test profile. On
/// Windows `HOME` alone is not enough because the path resolver prefers `NEXUS_*`/`LOCALAPPDATA`.
fn isolate_home(command: &mut Command, home: &Path) {
    command
        .env("HOME", home)
        .env("NEXUS_DATA_DIR", home.join("data"))
        .env("NEXUS_CONFIG_DIR", home.join("config"))
        .env("NEXUS_CACHE_DIR", home.join("cache"))
        .env_remove("XDG_DATA_HOME");
}

fn start_daemon(endpoint: &str, home: &std::path::Path, idle_timeout_secs: u64) -> DaemonProcess {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nexus-daemon"));
    command
        .arg("run")
        .arg("--socket")
        .arg(endpoint)
        .arg("--idle-timeout")
        .arg(idle_timeout_secs.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    isolate_home(&mut command, home);
    let child = command.spawn().expect("the daemon test binary must start");
    DaemonProcess { child }
}

fn connect_with_retry(endpoint: &str) -> DaemonClient {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match DaemonClient::connect_to(endpoint) {
            Ok(client) => return client,
            Err(error) => {
                assert!(
                    Instant::now() < deadline,
                    "daemon did not accept a client in time: {error}"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn wait_for_text(io: &nexus_session::SessionIo, needle: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        while io.terminal_wakeups.try_recv().is_ok() {}
        if let Some(frame) = io.terminal.try_frame_for_viewport() {
            let text = frame
                .lines
                .iter()
                .map(nexus_domain::StyledLine::plain_text)
                .collect::<Vec<_>>()
                .join("\n");
            if text.contains(needle) {
                return true;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

fn launch_settings() -> TerminalLaunchSettings {
    TerminalLaunchSettings {
        scrollback_lines: 2_000,
        max_live_lines: 500,
        vt_engine: VtEngineKind::Alacritty,
    }
}

#[cfg(unix)]
fn persistent_shell() -> ShellConfig {
    ShellConfig {
        executable: Some(PathBuf::from("/bin/sh")),
        args: vec![
            "-c".to_owned(),
            "printf 'nexus-daemon-test\\n'; cat".to_owned(),
        ],
        login: false,
        integration_enabled: false,
        integration_timeout_ms: 1_000,
        ..ShellConfig::default()
    }
}

#[cfg(windows)]
fn persistent_shell() -> ShellConfig {
    let executable = std::env::var_os("COMSPEC")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    ShellConfig {
        executable: Some(executable),
        args: vec![
            "/Q".to_owned(),
            "/K".to_owned(),
            "echo nexus-daemon-test".to_owned(),
        ],
        login: false,
        integration_enabled: false,
        integration_timeout_ms: 1_000,
        ..ShellConfig::default()
    }
}

#[cfg(unix)]
fn exiting_shell() -> ShellConfig {
    ShellConfig {
        executable: Some(PathBuf::from("/bin/sh")),
        args: vec!["-c".to_owned(), "exit 0".to_owned()],
        login: false,
        integration_enabled: false,
        integration_timeout_ms: 1_000,
        ..ShellConfig::default()
    }
}

#[cfg(windows)]
fn exiting_shell() -> ShellConfig {
    let executable = std::env::var_os("COMSPEC")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    ShellConfig {
        executable: Some(executable),
        args: vec!["/Q".to_owned(), "/C".to_owned(), "exit 0".to_owned()],
        login: false,
        integration_enabled: false,
        integration_timeout_ms: 1_000,
        ..ShellConfig::default()
    }
}

fn shell_spec(home: &std::path::Path) -> PaneSpawnSpec {
    PaneSpawnSpec::LocalShell {
        shell: persistent_shell(),
        cwd: home.to_path_buf(),
        environment: Vec::new(),
        environment_remove: Vec::new(),
    }
}

fn exiting_shell_spec(home: &std::path::Path) -> PaneSpawnSpec {
    PaneSpawnSpec::LocalShell {
        shell: exiting_shell(),
        cwd: home.to_path_buf(),
        environment: Vec::new(),
        environment_remove: Vec::new(),
    }
}

fn dimensions() -> TerminalDimensions {
    TerminalDimensions {
        cols: 80,
        rows: 24,
        pixel_width: 640,
        pixel_height: 384,
    }
}

#[test]
fn daemon_survives_client_close_and_reattaches_the_same_pane() {
    let home = tempfile::tempdir().expect("isolated HOME");
    let endpoint = home.path().join("daemon.sock").display().to_string();
    let mut daemon = start_daemon(&endpoint, home.path(), 60);

    let client = connect_with_retry(&endpoint);
    let status = client.status().expect("server status");
    assert_eq!(status.protocol, nexus_ipc::PROTOCOL_VERSION);
    assert_eq!(status.clients, 1);

    let attachment = client
        .attach_or_create(
            PANE_KEY,
            shell_spec(home.path()),
            launch_settings(),
            dimensions(),
            "merino-dark".to_owned(),
            PaneMeta::default(),
        )
        .expect("pane attach");
    assert!(!attachment.reused, "first attach must spawn the pane");
    let io = attachment.io;

    assert!(
        wait_for_text(&io, "nexus-daemon-test"),
        "the shell's startup output never crossed the daemon socket"
    );

    // cmd.exe needs a carriage return to submit an interactive line; the Unix shell accepts LF.
    #[cfg(unix)]
    let input = b"echo nexus-input-test\n".to_vec();
    #[cfg(windows)]
    let input = b"echo nexus-input-test\r\n".to_vec();
    io.handle.write_raw(input).expect("input write");
    assert!(
        wait_for_text(&io, "nexus-input-test"),
        "input written by the client never reached the pane and came back as a frame"
    );

    let panes = client.list_panes().expect("pane listing");
    let pane = panes
        .iter()
        .find(|pane| pane.pane_key == PANE_KEY)
        .expect("the pane must be listed");
    assert!(pane.alive, "the pane must still be alive");
    assert_eq!(pane.dimensions.cols, 80);
    assert_eq!(pane.dimensions.rows, 24);

    // Simulate the GUI quitting: close the socket without killing panes.
    client.close();
    drop(io);
    drop(client);
    std::thread::sleep(Duration::from_millis(200));

    // A brand-new connection must find the same live PTY and the same scrollback.
    let client = connect_with_retry(&endpoint);
    let attachment = client
        .attach_or_create(
            PANE_KEY,
            shell_spec(home.path()),
            launch_settings(),
            dimensions(),
            "merino-dark".to_owned(),
            PaneMeta::default(),
        )
        .expect("pane reattach");
    assert!(attachment.reused, "reattach must reuse the live pane");
    assert!(
        wait_for_text(&attachment.io, "nexus-daemon-test"),
        "reattached pane lost its scrollback"
    );

    client.kill_all().expect("Quit & Kill");
    assert!(
        daemon.wait_for_exit(Duration::from_secs(10)),
        "KillAll must stop the daemon process"
    );
}

#[test]
fn daemon_reattaches_a_dead_pane_without_wedging() {
    let home = tempfile::tempdir().expect("isolated HOME");
    let endpoint = home.path().join("dead-pane.sock").display().to_string();
    let mut daemon = start_daemon(&endpoint, home.path(), 60);

    let client = connect_with_retry(&endpoint);
    let attachment = client
        .attach_or_create(
            PANE_KEY,
            exiting_shell_spec(home.path()),
            launch_settings(),
            dimensions(),
            "merino-dark".to_owned(),
            PaneMeta::default(),
        )
        .expect("first attach");
    drop(attachment.io);

    // Wait until the daemon has observed the child exit. A GUI restoring this tab then asks to
    // attach the same pane key; before the fix, create_or_attach held panes.read() while
    // remove_pane() wanted panes.write(), wedging the whole daemon.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let pane = client
            .list_panes()
            .expect("pane listing")
            .into_iter()
            .find(|pane| pane.pane_key == PANE_KEY);
        if pane.is_some_and(|pane| !pane.alive) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the daemon never observed the short-lived pane exit"
        );
        std::thread::sleep(Duration::from_millis(25));
    }

    let (tx, rx) = std::sync::mpsc::channel();
    let reattach = client.clone();
    let cwd = home.path().to_path_buf();
    std::thread::spawn(move || {
        let result = reattach.attach_or_create(
            PANE_KEY,
            shell_spec(&cwd),
            launch_settings(),
            dimensions(),
            "merino-dark".to_owned(),
            PaneMeta::default(),
        );
        let _ = tx.send(result.map(|attachment| attachment.reused));
    });
    let reused = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("reattaching a dead pane must not deadlock the daemon")
        .expect("the dead pane must be replaced");
    assert!(!reused, "a dead pane must be respawned, not reused");
    assert!(
        client.status().is_ok(),
        "the daemon must stay responsive after replacing a dead pane"
    );

    client.kill_all().expect("Quit & Kill");
    assert!(
        daemon.wait_for_exit(Duration::from_secs(10)),
        "KillAll must stop the daemon process"
    );
}

#[test]
fn daemon_closes_a_live_pane_without_wedging() {
    let home = tempfile::tempdir().expect("isolated HOME");
    let endpoint = home.path().join("close-pane.sock").display().to_string();
    let mut daemon = start_daemon(&endpoint, home.path(), 60);

    let client = connect_with_retry(&endpoint);
    let attachment = client
        .attach_or_create(
            PANE_KEY,
            shell_spec(home.path()),
            launch_settings(),
            dimensions(),
            "merino-dark".to_owned(),
            PaneMeta::default(),
        )
        .expect("pane attach");
    drop(attachment.io);
    assert!(wait_for_text(
        &client
            .attach_or_create(
                PANE_KEY,
                shell_spec(home.path()),
                launch_settings(),
                dimensions(),
                "merino-dark".to_owned(),
                PaneMeta::default(),
            )
            .expect("pane reattach")
            .io,
        "nexus-daemon-test"
    ));

    // ClosePane used to hold panes.read() across remove_pane(), which needs panes.write().
    let (tx, rx) = std::sync::mpsc::channel();
    let closer = client.clone();
    std::thread::spawn(move || {
        let _ = tx.send(closer.close_pane(PANE_KEY));
    });
    rx.recv_timeout(Duration::from_secs(10))
        .expect("closing a live pane must not deadlock the daemon")
        .expect("close pane");
    assert!(
        client.status().is_ok(),
        "the daemon must stay responsive after closing a pane"
    );
    assert!(
        client
            .list_panes()
            .expect("pane listing")
            .iter()
            .all(|pane| pane.pane_key != PANE_KEY),
        "the closed pane must be gone"
    );

    client.kill_all().expect("Quit & Kill");
    assert!(
        daemon.wait_for_exit(Duration::from_secs(10)),
        "KillAll must stop the daemon process"
    );
}

#[test]
fn daemon_exits_after_the_idle_timeout_with_no_panes() {
    let home = tempfile::tempdir().expect("isolated HOME");
    let endpoint = home.path().join("idle.sock").display().to_string();
    let mut daemon = start_daemon(&endpoint, home.path(), 1);

    let client = connect_with_retry(&endpoint);
    assert_eq!(client.status().expect("server status").panes, 0);
    client.close();
    drop(client);

    assert!(
        daemon.wait_for_exit(Duration::from_secs(10)),
        "a daemon with no clients and no live panes must exit after the idle timeout"
    );
}

fn layout_pane(key: &str) -> LayoutPane {
    LayoutPane {
        pane_key: key.to_owned(),
        title: key.to_owned(),
        kind: LayoutPaneKind::Shell,
        cwd: None,
        git_review_root: None,
    }
}

#[test]
fn layout_mutations_persist_and_reload_after_a_daemon_restart() {
    let home = tempfile::tempdir().expect("isolated HOME");
    let endpoint = home.path().join("layout.sock").display().to_string();
    {
        let mut daemon = start_daemon(&endpoint, home.path(), 30);
        let client = connect_with_retry(&endpoint);
        assert_eq!(client.layout().unwrap().revision, 0);

        let created = client
            .mutate_layout(
                None,
                Some("layout-session"),
                LayoutCommand::CreateSession {
                    id: None,
                    label: "studio".to_owned(),
                    endpoint: SessionEndpoint::Local,
                    root_cwd: None,
                    project_workspace_id: None,
                    focus: true,
                },
            )
            .unwrap();
        let session_id = created.created.session_id.unwrap();
        assert_eq!(created.revision, 1);

        let created = client
            .mutate_layout(
                Some(1),
                Some("layout-tab"),
                LayoutCommand::CreateTab {
                    id: None,
                    session_id,
                    title: "shell".to_owned(),
                    tab_lineage_id: None,
                    focus: true,
                },
            )
            .unwrap();
        let tab_id = created.created.tab_id.unwrap();
        assert_eq!(created.revision, 2);

        client
            .mutate_layout(
                Some(2),
                None,
                LayoutCommand::AddPane {
                    session_id,
                    tab_id,
                    pane: layout_pane("layout-pane-1"),
                    focus: true,
                },
            )
            .unwrap();
        let split = client
            .mutate_layout(
                Some(3),
                None,
                LayoutCommand::SplitPane {
                    target_pane: "layout-pane-1".to_owned(),
                    axis: LayoutAxis::Vertical,
                    pane: layout_pane("layout-pane-2"),
                    ratio: Some(0.25),
                    focus: true,
                },
            )
            .unwrap();
        assert_eq!(split.revision, 4);
        assert_eq!(split.layout.sessions[0].tabs[0].panes.len(), 2);
        split.layout.validate().unwrap();

        // A stale writer must not overwrite the newer revision.
        let conflict = client
            .mutate_layout(
                Some(0),
                None,
                LayoutCommand::RenameSession {
                    session_id,
                    label: "stale".to_owned(),
                },
            )
            .unwrap_err();
        assert!(conflict.to_string().contains("conflict") || conflict.to_string().contains("rev"));
        assert_eq!(client.layout().unwrap().revision, 4);

        // The same idempotency key returns the first reply instead of adding a second session.
        let replay = client
            .mutate_layout(
                None,
                Some("layout-session"),
                LayoutCommand::CreateSession {
                    id: None,
                    label: "studio".to_owned(),
                    endpoint: SessionEndpoint::Local,
                    root_cwd: None,
                    project_workspace_id: None,
                    focus: true,
                },
            )
            .unwrap();
        assert_eq!(replay.revision, 1);
        assert_eq!(client.layout().unwrap().layout.sessions.len(), 1);

        client.close();
        drop(client);
        let _ = daemon.wait_for_exit(Duration::from_secs(2));
    }

    // Same HOME, new process: the lean layout must reload, not the GUI topology.
    let mut daemon = start_daemon(&endpoint, home.path(), 30);
    let client = connect_with_retry(&endpoint);
    let layout = client.layout().unwrap();
    assert_eq!(layout.revision, 4);
    assert_eq!(layout.layout.sessions[0].label, "studio");
    assert_eq!(layout.layout.sessions[0].tabs[0].panes.len(), 2);
    assert_eq!(
        layout.layout.sessions[0].tabs[0].focused_pane.as_deref(),
        Some("layout-pane-2")
    );
    layout.layout.validate().unwrap();
    client.close();
    drop(client);
    daemon.child.kill().ok();
}

#[test]
fn lifecycle_control_reports_and_stops_a_real_daemon() {
    let home = tempfile::tempdir().expect("isolated HOME");
    let endpoint = home.path().join("control.sock").display().to_string();
    let mut daemon = start_daemon(&endpoint, home.path(), 60);
    // Wait for the socket before the control-only connection (it does not retry by itself).
    connect_with_retry(&endpoint).close();

    let status = control_daemon(&endpoint, ControlAction::Status).expect("control status");
    assert_eq!(status.protocol, nexus_ipc::PROTOCOL_VERSION);
    assert_eq!(status.control_api, nexus_ipc::CONTROL_API_VERSION);
    assert!(status.ok);

    let shutdown = control_daemon(&endpoint, ControlAction::Shutdown).expect("control shutdown");
    assert!(shutdown.ok);
    assert!(
        daemon.wait_for_exit(Duration::from_secs(5)),
        "the daemon did not exit after a control shutdown"
    );
}

#[test]
fn an_idle_daemon_with_an_old_protocol_is_replaced_automatically() {
    let home = tempfile::tempdir().expect("isolated HOME");
    let data_dir = home.path().join("data");
    let mut command = Command::new(env!("CARGO_BIN_EXE_nexus-daemon"));
    command
        .arg("run")
        .arg("--data-dir")
        .arg(&data_dir)
        .arg("--idle-timeout")
        .arg("60")
        .env("NEXUS_DAEMON_PROTOCOL_OVERRIDE", "2")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    isolate_home(&mut command, home.path());
    let mut old = DaemonProcess {
        child: command.spawn().expect("old daemon starts"),
    };
    let paths = nexus_ipc::paths::DaemonPaths::under(&data_dir);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match inspect_daemon(&paths.endpoint) {
            Ok(Some(info)) if info.protocol == 2 => break,
            _ if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            other => panic!("the old daemon did not appear: {other:?}"),
        }
    }

    // The client finds this test build's daemon via `current_exe`'s parent (`target/debug`),
    // because integration-test binaries live one level deeper in `deps/`.
    let client = DaemonClient::connect_or_spawn_at(&paths).expect("replace the old daemon");
    assert_eq!(client.protocol(), nexus_ipc::PROTOCOL_VERSION);
    assert_eq!(client.product_version(), env!("CARGO_PKG_VERSION"));
    assert!(
        old.wait_for_exit(Duration::from_secs(5)),
        "the old daemon was not retired"
    );
    client.kill_all().expect("stop the replacement");
    client.close();
}
