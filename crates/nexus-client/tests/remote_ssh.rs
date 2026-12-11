//! Opt-in end-to-end check of the `ssh -L` remote transport.
//!
//! The normal test suite has no SSH host, so this test is skipped unless
//! `NEXUS_REMOTE_TEST_ENDPOINT` is set to an installed endpoint:
//!
//! ```text
//! NEXUS_REMOTE_TEST_ENDPOINT=ssh://root@host cargo test -p nexus-client \
//!     --test remote_ssh -- --nocapture
//! ```
//!
//! It proves that a pane created through the tunnel keeps running when the client detaches, and
//! that a second client reattaches to the same `pane_key` with a fresh snapshot.

use nexus_client::{connect_endpoint, connect_endpoint_via};
use nexus_domain::config::VtEngineKind;
use nexus_domain::{ShellConfig, TerminalDimensions};
use nexus_ipc::{PaneMeta, PaneSpawnSpec, TerminalLaunchSettings};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn launch_settings() -> TerminalLaunchSettings {
    TerminalLaunchSettings {
        scrollback_lines: 2_000,
        max_live_lines: 500,
        vt_engine: VtEngineKind::Alacritty,
    }
}

fn shell_spec() -> PaneSpawnSpec {
    PaneSpawnSpec::LocalShell {
        shell: ShellConfig {
            executable: Some(PathBuf::from("/bin/sh")),
            args: vec![
                "-c".to_owned(),
                "printf 'nexus-remote-ok\\n'; cat".to_owned(),
            ],
            login: false,
            integration_enabled: false,
            integration_timeout_ms: 1_000,
            ..ShellConfig::default()
        },
        cwd: PathBuf::from("/tmp"),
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

#[test]
fn remote_pane_survives_detach_and_reattaches() {
    let Ok(endpoint) = std::env::var("NEXUS_REMOTE_TEST_ENDPOINT") else {
        eprintln!("skipping remote ssh e2e: NEXUS_REMOTE_TEST_ENDPOINT is not set");
        return;
    };
    let pane_key = format!("remote-test-{}", uuid::Uuid::new_v4());

    let client = connect_endpoint(&endpoint, "nexus-remote-test").expect("connect remote");
    let first = client
        .attach_or_create(
            &pane_key,
            shell_spec(),
            launch_settings(),
            dimensions(),
            "nexus".to_owned(),
            PaneMeta::default(),
        )
        .expect("spawn remote pane");
    assert!(!first.reused, "a fresh remote pane must not claim reuse");
    assert!(
        wait_for_text(&first.io, "nexus-remote-ok"),
        "remote pane did not print its startup marker"
    );

    client.detach_pane(&pane_key);
    client.close();

    // A new connection proves the remote daemon, not this client, owns the PTY.
    let client = connect_endpoint(&endpoint, "nexus-remote-test").expect("reconnect remote");
    let second = client
        .attach_or_create(
            &pane_key,
            shell_spec(),
            launch_settings(),
            dimensions(),
            "nexus".to_owned(),
            PaneMeta::default(),
        )
        .expect("reattach remote pane");
    assert!(second.reused, "the second attach must reuse the live pane");
    assert!(
        wait_for_text(&second.io, "nexus-remote-ok"),
        "reattached pane lost its screen"
    );

    let capture = client.capture_pane(&pane_key).expect("capture remote pane");
    let text = capture.viewport.as_ref().map_or_default(|frame| {
        frame
            .lines
            .iter()
            .map(nexus_domain::StyledLine::plain_text)
            .collect::<Vec<_>>()
            .join("\n")
    });
    assert!(text.contains("nexus-remote-ok"), "capture was {text:?}");

    let _ = second.io.handle.terminate();
    client.detach_pane(&pane_key);
    client.close();
}

/// Proves the app-level `ssh -J <jump>` path, not just a direct connection.
///
/// Set the jump host and a target that only exists behind it (the jump host's own loopback is a
/// good choice):
///
/// ```text
/// NEXUS_REMOTE_PROXY_TEST_ENDPOINT=ssh://root@jump.example \
/// NEXUS_REMOTE_PROXY_TEST_TARGET=ssh://root@127.0.0.2 \
///     cargo test -p nexus-client --test remote_ssh -- --nocapture
/// ```
///
/// The target must be reachable from the jump host and its host key must already be in
/// `known_hosts`, exactly like a real user's first connection. The test then creates a pane and
/// reads its marker back, which can only happen if the tunnel was opened through the jump.
#[test]
fn remote_pane_reaches_a_host_through_the_ssh_jump() {
    let Ok(proxy) = std::env::var("NEXUS_REMOTE_PROXY_TEST_ENDPOINT") else {
        eprintln!("skipping ssh jump e2e: NEXUS_REMOTE_PROXY_TEST_ENDPOINT is not set");
        return;
    };
    let target = std::env::var("NEXUS_REMOTE_PROXY_TEST_TARGET")
        .unwrap_or_else(|_| "ssh://root@127.0.0.2".to_owned());
    let pane_key = format!("remote-proxy-test-{}", uuid::Uuid::new_v4());

    let client = connect_endpoint_via(&target, Some(&proxy), "nexus-proxy-test")
        .expect("connect through the ssh jump host");
    let attached = client
        .attach_or_create(
            &pane_key,
            shell_spec(),
            launch_settings(),
            dimensions(),
            "nexus".to_owned(),
            PaneMeta::default(),
        )
        .expect("spawn remote pane through the jump");
    assert!(
        wait_for_text(&attached.io, "nexus-remote-ok"),
        "pane opened through the jump never printed its marker"
    );

    let capture = client
        .capture_pane(&pane_key)
        .expect("capture pane through the jump");
    let text = capture.viewport.as_ref().map_or_default(|frame| {
        frame
            .lines
            .iter()
            .map(nexus_domain::StyledLine::plain_text)
            .collect::<Vec<_>>()
            .join("\n")
    });
    assert!(
        text.contains("nexus-remote-ok"),
        "capture through the jump was {text:?}"
    );

    let _ = attached.io.handle.terminate();
    client.detach_pane(&pane_key);
    client.close();
}
