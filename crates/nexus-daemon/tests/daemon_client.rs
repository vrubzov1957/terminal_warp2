//! End-to-end daemon/client contract.
//!
//! Spawns a real `nexus-daemon` against an isolated `HOME`, attaches a pane through
//! `nexus-client`, proves that output and input cross the socket, closes the client (the GUI
//! quitting) and reattaches the same `pane_key` to prove the PTY outlived it.

use nexus_client::DaemonClient;
use nexus_domain::{
    LayoutAxis, LayoutCommand, LayoutPane, LayoutPaneKind, SessionEndpoint, ShellConfig,
    TerminalDimensions, VtEngineKind,
};
use nexus_ipc::{PaneMeta, PaneSpawnSpec, TerminalLaunchSettings};
use std::{
    path::PathBuf,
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

fn start_daemon(endpoint: &str, home: &std::path::Path, idle_timeout_secs: u64) -> DaemonProcess {
    let child = Command::new(env!("CARGO_BIN_EXE_nexus-daemon"))
        .arg("run")
        .arg("--socket")
        .arg(endpoint)
        .arg("--idle-timeout")
        .arg(idle_timeout_secs.to_string())
        .env("HOME", home)
        .env_remove("XDG_DATA_HOME")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the daemon test binary must start");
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

fn shell_spec(home: &std::path::Path) -> PaneSpawnSpec {
    PaneSpawnSpec::LocalShell {
        shell: ShellConfig {
            executable: Some(PathBuf::from("/bin/sh")),
            args: vec![
                "-c".to_owned(),
                "printf 'nexus-daemon-test\\n'; cat".to_owned(),
            ],
            login: false,
            integration_enabled: false,
            integration_timeout_ms: 1_000,
            ..ShellConfig::default()
        },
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

    io.handle
        .write_raw(b"echo nexus-input-test\n".to_vec())
        .expect("input write");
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
                    label: "studio".to_owned(),
                    endpoint: SessionEndpoint::Local,
                    root_cwd: None,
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
                    session_id,
                    title: "shell".to_owned(),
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
                    label: "studio".to_owned(),
                    endpoint: SessionEndpoint::Local,
                    root_cwd: None,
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
