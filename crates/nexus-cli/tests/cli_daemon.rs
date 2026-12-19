//! End-to-end contract: a real daemon, a real PTY and the real `nexus` binary.
//!
//! `cargo test -p nexus-cli` alone may not have built `nexus-daemon`, so the test skips with a
//! diagnostic in that case. The full workspace gate builds every binary and runs it.
//!
//! Runs on macOS, Linux and Windows. The shell and a few commands are chosen per platform.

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

fn isolate_home(command: &mut Command, home: &Path) {
    command
        .env("HOME", home)
        .env("NEXUS_DATA_DIR", home.join("data"))
        .env("NEXUS_CONFIG_DIR", home.join("config"))
        .env("NEXUS_CACHE_DIR", home.join("cache"))
        .env_remove("XDG_DATA_HOME");
}

fn start_daemon(binary: &Path, endpoint: &Path, home: &Path) -> Daemon {
    let mut command = Command::new(binary);
    command
        .arg("run")
        .arg("--socket")
        .arg(endpoint)
        .arg("--idle-timeout")
        .arg("60")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    isolate_home(&mut command, home);
    let child = command.spawn().expect("daemon starts");
    Daemon { child }
}

#[cfg(unix)]
fn shell_config() -> ShellConfig {
    ShellConfig {
        executable: Some(PathBuf::from("/bin/sh")),
        login: false,
        integration_enabled: false,
        integration_timeout_ms: 1_000,
        ..ShellConfig::default()
    }
}

#[cfg(windows)]
fn shell_config() -> ShellConfig {
    ShellConfig {
        executable: Some(PathBuf::from("powershell.exe")),
        args: vec!["-NoLogo".to_owned(), "-NoProfile".to_owned()],
        login: false,
        integration_enabled: false,
        integration_timeout_ms: 1_000,
        ..ShellConfig::default()
    }
}

#[cfg(unix)]
fn ok_command() -> &'static str {
    "true"
}

#[cfg(windows)]
fn ok_command() -> &'static str {
    "Write-Output ok"
}

#[cfg(unix)]
fn echo_command(text: &str) -> String {
    format!("printf '{text}\\n'")
}

#[cfg(windows)]
fn echo_command(text: &str) -> String {
    format!("Write-Output '{text}'")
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
    // `nexus whoami` runs inside the pane, so the CLI binary directory must be on PATH even when
    // the test runner did not export it.
    let mut paths = Vec::new();
    if let Some(directory) = Path::new(env!("CARGO_BIN_EXE_nexus")).parent() {
        paths.push(directory.to_path_buf());
    }
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    let path =
        std::env::join_paths(paths).map_or_default(|joined| joined.to_string_lossy().into_owned());
    PaneSpawnSpec::LocalShell {
        shell: shell_config(),
        cwd: home.to_path_buf(),
        environment: vec![("PATH".to_owned(), path)],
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

    let echo = echo_command("CLI-E2E-OK");
    let sent = nexus(&endpoint, &["send", "--pane", PANE_KEY, "--submit", &echo]);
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
fn agent_report_updates_the_pane_snapshot_and_inspect_json() {
    let Some(daemon_binary) = daemon_binary() else {
        eprintln!("skipping CLI e2e: build nexus-daemon first (full workspace test does)");
        return;
    };
    let home = tempfile::tempdir().expect("isolated HOME");
    let endpoint = home.path().join("agent.sock");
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

    let report = nexus(
        &endpoint,
        &[
            "agent",
            "report",
            "--pane",
            PANE_KEY,
            "--state",
            "blocked",
            "--agent",
            "opencode",
            "--title",
            "Fix login flow",
            "--kind",
            "permission",
            "--message",
            "Needs approval",
            "--progress",
            "40",
            "--session-id",
            "ses_1",
            "--json",
        ],
    );
    assert!(
        report.status.success(),
        "agent report failed: {}",
        String::from_utf8_lossy(&report.stderr)
    );
    let report_json: serde_json::Value =
        serde_json::from_slice(&report.stdout).expect("report JSON");
    assert_eq!(report_json["reported"], true);
    assert_eq!(report_json["state"], "blocked");

    let inspect = nexus(&endpoint, &["inspect", "--pane", PANE_KEY, "--json"]);
    assert!(
        inspect.status.success(),
        "inspect failed: {}",
        String::from_utf8_lossy(&inspect.stderr)
    );
    let inspect_json: serde_json::Value =
        serde_json::from_slice(&inspect.stdout).expect("inspect JSON");
    let agent = &inspect_json["agent_status"];
    assert_eq!(agent["state"], "blocked");
    assert_eq!(agent["app"], "opencode");
    assert_eq!(agent["title"], "Fix login flow");
    assert_eq!(agent["message"], "Needs approval");
    assert_eq!(agent["kind"], "permission");
    assert_eq!(agent["progress"], 40);
    assert_eq!(agent["session_id"], "ses_1");

    let clear = nexus(
        &endpoint,
        &[
            "agent", "report", "--pane", PANE_KEY, "--state", "clear", "--json",
        ],
    );
    assert!(clear.status.success());
    let inspect = nexus(&endpoint, &["inspect", "--pane", PANE_KEY, "--json"]);
    let inspect_json: serde_json::Value =
        serde_json::from_slice(&inspect.stdout).expect("inspect JSON after clear");
    assert!(inspect_json["agent_status"].is_null());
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
fn layout_new_run_split_and_survive_a_daemon_restart() {
    let Some(daemon_binary) = daemon_binary() else {
        eprintln!("skipping CLI e2e: build nexus-daemon first (full workspace test does)");
        return;
    };
    let home = tempfile::tempdir().expect("isolated HOME");
    let endpoint = home.path().join("layout.sock");
    let daemon = start_daemon(&daemon_binary, &endpoint, home.path());
    // The daemon binds its socket asynchronously; wait for it before the CLI's first command,
    // otherwise a fast CLI can race the bind and report a missing endpoint.
    drop(connect_with_retry(&endpoint));

    let new = nexus(&endpoint, &["new", "--json", "studio", "--", ok_command()]);
    assert!(
        new.status.success(),
        "new failed: {}",
        String::from_utf8_lossy(&new.stderr)
    );
    let new: serde_json::Value = serde_json::from_slice(&new.stdout).expect("new JSON");
    let session_id = new["session_id"].as_str().expect("session id").to_owned();
    let first_tab = new["tab_id"].as_str().expect("tab id").to_owned();
    let first_pane = new["pane_key"].as_str().expect("pane key").to_owned();

    let run = nexus(
        &endpoint,
        &["run", "--json", "-p", &first_pane, "--", ok_command()],
    );
    assert!(
        run.status.success(),
        "run failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let run: serde_json::Value = serde_json::from_slice(&run.stdout).expect("run JSON");
    let second_pane = run["pane_key"].as_str().expect("run pane").to_owned();
    assert_ne!(second_pane, first_pane);

    let split = nexus(
        &endpoint,
        &[
            "split",
            "--json",
            &first_pane,
            "--direction",
            "down",
            "--",
            ok_command(),
        ],
    );
    assert!(
        split.status.success(),
        "split failed: {}",
        String::from_utf8_lossy(&split.stderr)
    );
    let split: serde_json::Value = serde_json::from_slice(&split.stdout).expect("split JSON");
    let split_pane = split["pane_key"].as_str().expect("split pane").to_owned();
    assert_ne!(split_pane, first_pane);

    let assert_layout = |client: &DaemonClient| {
        let layout = client.layout().expect("layout").layout;
        assert_eq!(
            layout.active_session.map(|id| id.to_string()),
            Some(session_id.clone()),
            "CLI creation must not steal the app-wide active session"
        );
        let session = layout
            .sessions
            .iter()
            .find(|session| session.id.to_string() == session_id)
            .expect("session");
        assert_eq!(session.tabs.len(), 2, "run must add one tab");
        let first = session
            .tabs
            .iter()
            .find(|tab| tab.id.to_string() == first_tab)
            .expect("first tab");
        assert_eq!(first.panes.len(), 2, "split must add one pane");
        assert!(first.panes.iter().any(|pane| pane.pane_key == split_pane));
        assert!(matches!(
            first.split,
            Some(nexus_domain::LayoutSplit::Axis {
                axis: nexus_domain::LayoutAxis::Vertical,
                ..
            })
        ));
        let second = session
            .tabs
            .iter()
            .find(|tab| tab.id.to_string() != first_tab)
            .expect("run tab");
        assert_eq!(second.panes.len(), 1);
        assert_eq!(second.panes[0].pane_key, second_pane);
    };

    {
        let client = connect_with_retry(&endpoint);
        assert_layout(&client);
    }
    drop(daemon);

    // The CLI layout is daemon-owned state: a restart must not lose it.
    let _daemon = start_daemon(&daemon_binary, &endpoint, home.path());
    let client = connect_with_retry(&endpoint);
    assert_layout(&client);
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

#[test]
fn cli_server_stop_ends_the_daemon() {
    let Some(daemon_binary) = daemon_binary() else {
        eprintln!("skipping CLI e2e: build nexus-daemon first (full workspace test does)");
        return;
    };
    let home = tempfile::tempdir().expect("isolated HOME");
    let endpoint = home.path().join("stop.sock");
    let _daemon = start_daemon(&daemon_binary, &endpoint, home.path());
    let client = connect_with_retry(&endpoint);
    drop(client);

    let status = nexus(&endpoint, &["status", "--json"]);
    assert!(status.status.success(), "status before stop must succeed");

    let stop = nexus(&endpoint, &["server", "stop"]);
    assert!(
        stop.status.success(),
        "server stop failed: {}",
        String::from_utf8_lossy(&stop.stderr)
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let after = nexus(&endpoint, &["status"]);
        if after.status.code() == Some(4) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "daemon did not stop after `nexus server stop`: {}",
            String::from_utf8_lossy(&after.stderr)
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}
