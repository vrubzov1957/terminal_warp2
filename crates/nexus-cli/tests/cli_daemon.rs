//! End-to-end contract: a real daemon, a real PTY and the real `nexus` binary.
//!
//! `cargo test -p nexus-cli` alone may not have built `nexus-daemon`, so the test skips with a
//! diagnostic in that case. The full workspace gate builds every binary and runs it.
//!
//! Unix only: the test uses `/bin/sh`, and the Windows named-pipe transport is still
//! `Unsupported` (see `nexus-ipc::platform`). The portable unit tests still run on every target.
#![cfg(unix)]

use nexus_client::DaemonClient;
use nexus_domain::{ShellConfig, TerminalDimensions, VtEngineKind};
use nexus_ipc::{PaneMeta, PaneSpawnSpec, TerminalLaunchSettings};
use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const PANE_KEY: &str = "pane-cli-e2e";

struct Daemon {
    child: Child,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn daemon_binary() -> Option<PathBuf> {
    let test_binary = std::env::current_exe().ok()?;
    let debug = test_binary.parent()?.parent()?;
    let daemon = debug.join(format!("nexus-daemon{}", std::env::consts::EXE_SUFFIX));
    daemon.is_file().then_some(daemon)
}

fn start_daemon(binary: &Path, endpoint: &Path, home: &Path) -> Daemon {
    let child = Command::new(binary)
        .arg("run")
        .arg("--socket")
        .arg(endpoint)
        .arg("--idle-timeout")
        .arg("60")
        .env("HOME", home)
        .env_remove("XDG_DATA_HOME")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("daemon starts");
    Daemon { child }
}

fn connect_with_retry(endpoint: &Path) -> DaemonClient {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match DaemonClient::connect_to(&endpoint.display().to_string()) {
            Ok(client) => return client,
            Err(error) => {
                assert!(
                    Instant::now() < deadline,
                    "daemon did not accept a client: {error}"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn shell_spec(home: &Path) -> PaneSpawnSpec {
    PaneSpawnSpec::LocalShell {
        shell: ShellConfig {
            executable: Some(PathBuf::from("/bin/sh")),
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

fn launch_settings() -> TerminalLaunchSettings {
    TerminalLaunchSettings {
        scrollback_lines: 2_000,
        max_live_lines: 500,
        vt_engine: VtEngineKind::Alacritty,
    }
}

fn nexus(endpoint: &Path, arguments: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_nexus"))
        .arg("--server")
        .arg(endpoint)
        .args(arguments)
        .output()
        .expect("nexus binary starts")
}

fn capture_text(endpoint: &Path) -> String {
    let output = nexus(
        endpoint,
        &["capture", "--pane", PANE_KEY, "--format", "text", "--trim"],
    );
    assert!(
        output.status.success(),
        "capture failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn wait_for_text(endpoint: &Path, needle: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if capture_text(endpoint).contains(needle) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

#[test]
fn cli_reads_types_and_waits_without_a_gui() {
    let Some(daemon_binary) = daemon_binary() else {
        eprintln!("skipping CLI e2e: build nexus-daemon first (full workspace test does)");
        return;
    };
    let home = tempfile::tempdir().expect("isolated HOME");
    let endpoint = home.path().join("d.sock");
    let _daemon = start_daemon(&daemon_binary, &endpoint, home.path());

    let client = connect_with_retry(&endpoint);
    let attachment = client
        .attach_or_create(
            PANE_KEY,
            shell_spec(home.path()),
            launch_settings(),
            TerminalDimensions {
                cols: 80,
                rows: 24,
                pixel_width: 640,
                pixel_height: 384,
            },
            "merino-dark".to_owned(),
            PaneMeta {
                workspace_session_id: "sess-e2e".to_owned(),
                workspace_session_label: "E2E".to_owned(),
                tab_id: "tab-e2e".to_owned(),
                tab_label: "e2e-tab".to_owned(),
                pane_label: "e2e".to_owned(),
            },
        )
        .expect("pane attach");
    drop(attachment.io);
    drop(client);

    let status = nexus(&endpoint, &["status", "--json"]);
    assert!(status.status.success());
    let status: serde_json::Value = serde_json::from_slice(&status.stdout).expect("status JSON");
    assert_eq!(status["protocol"], nexus_ipc::PROTOCOL_VERSION);
    assert_eq!(status["alive_panes"], 1);

    let panes = nexus(&endpoint, &["ls", "--panes", "--json"]);
    assert!(panes.status.success());
    let panes: serde_json::Value = serde_json::from_slice(&panes.stdout).expect("panes JSON");
    assert_eq!(panes["panes"][0]["pane_key"], PANE_KEY);
    assert_eq!(panes["panes"][0]["session_id"], "sess-e2e");
    assert_eq!(panes["panes"][0]["tab_id"], "tab-e2e");

    let sessions = nexus(&endpoint, &["ls", "--json"]);
    assert!(sessions.status.success());
    let sessions: serde_json::Value =
        serde_json::from_slice(&sessions.stdout).expect("sessions JSON");
    assert_eq!(sessions["sessions"][0]["session_id"], "sess-e2e");
    assert_eq!(sessions["sessions"][0]["label"], "E2E");
    assert_eq!(sessions["sessions"][0]["panes"], 1);

    let sent = nexus(
        &endpoint,
        &[
            "send",
            "--pane",
            PANE_KEY,
            "--submit",
            "printf 'CLI-E2E-OK\\n'",
        ],
    );
    assert!(
        sent.status.success(),
        "send failed: {}",
        String::from_utf8_lossy(&sent.stderr)
    );
    assert!(
        wait_for_text(&endpoint, "CLI-E2E-OK"),
        "capture never showed the submitted command output"
    );

    let whoami = nexus(
        &endpoint,
        &["send", "--pane", PANE_KEY, "--submit", "nexus whoami"],
    );
    assert!(whoami.status.success());
    let saw_pane = wait_for_text(&endpoint, "pane: pane-cli-e2e");
    let saw_tab = wait_for_text(&endpoint, "tab: tab-e2e");
    let saw_session = wait_for_text(&endpoint, "session: sess-e2e");
    assert!(
        saw_pane && saw_tab && saw_session,
        "the daemon shell did not report NEXUS_PANE_KEY/NEXUS_TAB_ID or the workspace session:\n{}",
        capture_text(&endpoint)
    );

    let exit = nexus(
        &endpoint,
        &["send", "--pane", PANE_KEY, "--submit", "exit 2"],
    );
    assert!(exit.status.success());
    let waited = nexus(&endpoint, &["wait", "--pane", PANE_KEY, "--for", "10s"]);
    assert_eq!(
        waited.status.code(),
        Some(2),
        "wait must return the child code, even when it collides with a CLI error code"
    );
}

#[test]
fn events_streams_ndjson_and_flushes() {
    use std::io::{BufRead, BufReader};

    let Some(daemon_binary) = daemon_binary() else {
        eprintln!("skipping CLI e2e: build nexus-daemon first (full workspace test does)");
        return;
    };
    let home = tempfile::tempdir().expect("isolated HOME");
    let endpoint = home.path().join("events.sock");
    let _daemon = start_daemon(&daemon_binary, &endpoint, home.path());
    let client = connect_with_retry(&endpoint);
    let attachment = client
        .attach_or_create(
            PANE_KEY,
            shell_spec(home.path()),
            launch_settings(),
            TerminalDimensions {
                cols: 80,
                rows: 24,
                pixel_width: 640,
                pixel_height: 384,
            },
            "merino-dark".to_owned(),
            PaneMeta::default(),
        )
        .expect("pane attach");
    drop(attachment.io);
    drop(client);

    let mut child = Command::new(env!("CARGO_BIN_EXE_nexus"))
        .arg("--server")
        .arg(&endpoint)
        .args(["events", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("events process starts");
    let stdout = child.stdout.take().expect("stdout");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    std::thread::sleep(Duration::from_millis(300));

    let _ = nexus(
        &endpoint,
        &["send", "--pane", PANE_KEY, "--submit", "exit 3"],
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut saw_exit = false;
    while Instant::now() < deadline {
        let Ok(line) = rx.recv_timeout(Duration::from_millis(250)) else {
            continue;
        };
        let value: serde_json::Value = serde_json::from_str(&line).expect("NDJSON line");
        if value["type"] == "pane_event" && value["exit_code"] == 3 {
            saw_exit = true;
            break;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    assert!(saw_exit, "events never streamed the child exit record");
}

#[test]
fn missing_daemon_is_exit_4() {
    let missing = tempfile::tempdir()
        .expect("temp")
        .path()
        .join("nothing.sock");
    let output = nexus(&missing, &["status"]);
    assert_eq!(output.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&output.stderr).contains("cannot reach"));
}
