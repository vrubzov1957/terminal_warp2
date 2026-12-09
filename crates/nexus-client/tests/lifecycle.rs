//! Lifecycle/update contract: inspect, stop and refuse to replace a daemon across a protocol
//! boundary. These tests use a small in-process socket server so they do not need an old binary.
#![cfg(unix)]

use nexus_client::{DaemonError, control_daemon, inspect_daemon, stop_daemon};
use nexus_ipc::paths::DaemonPaths;
use nexus_ipc::{
    CONTROL_API_VERSION, ClientMessage, ControlAction, ControlReply, PROTOCOL_VERSION, Request,
    Response, ServerMessage, ServerStatus, ShutdownMode, Welcome, read_client_message,
    write_server_message,
};
use std::{
    os::unix::net::UnixListener,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
enum Mode {
    /// A pre-control daemon: protocol 2, no `Control` variant.
    Legacy,
    /// A newer daemon that rejects the current terminal protocol but keeps control API v1.
    Control { protocol: u32 },
}

struct Fake {
    home: tempfile::TempDir,
    endpoint: String,
}

fn fake_daemon(mode: Mode, alive_panes: usize, stopped: Arc<AtomicBool>) -> Fake {
    let home = tempfile::tempdir().expect("temp dir");
    let endpoint = home.path().join("d.sock").display().to_string();
    let listener = UnixListener::bind(&endpoint).expect("bind fake daemon");
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let first = read_client_message(&mut stream);
            match first {
                Ok(Some(ClientMessage::Control { action })) => match mode {
                    Mode::Control { protocol } => {
                        let is_idle = alive_panes == 0;
                        let (ok, message) = match action {
                            ControlAction::Status => (true, String::new()),
                            ControlAction::Shutdown => {
                                stopped.store(true, Ordering::Release);
                                (true, String::new())
                            }
                            ControlAction::ShutdownIfIdle => {
                                if is_idle {
                                    stopped.store(true, Ordering::Release);
                                    (true, String::new())
                                } else {
                                    (false, "not idle".to_owned())
                                }
                            }
                        };
                        let _ = write_server_message(
                            &mut stream,
                            &ServerMessage::Control(ControlReply {
                                ok,
                                control_api: CONTROL_API_VERSION,
                                protocol,
                                product_version: "9.0.0".to_owned(),
                                pid: 4242,
                                panes: alive_panes,
                                alive_panes,
                                clients: 0,
                                idle_timeout_secs: 15,
                                message,
                            }),
                        );
                    }
                    Mode::Legacy => {
                        // An old daemon cannot decode `Control`; closing is what the real one did.
                    }
                },
                Ok(Some(ClientMessage::Request {
                    id,
                    request: Request::Hello { protocol, .. },
                })) => {
                    let speaks = match mode {
                        Mode::Legacy => 2,
                        Mode::Control { protocol } => protocol,
                    };
                    if protocol != speaks {
                        let _ = write_server_message(
                            &mut stream,
                            &ServerMessage::Response {
                                id,
                                response: Response::Error {
                                    code: nexus_ipc::ErrorCode::Protocol,
                                    message: format!(
                                        "protocol {protocol} is not supported; this daemon speaks \
                                         {speaks}"
                                    ),
                                },
                            },
                        );
                        continue;
                    }
                    let _ = write_server_message(
                        &mut stream,
                        &ServerMessage::Response {
                            id,
                            response: Response::Welcome(Welcome {
                                protocol: speaks,
                                product_version: "0.2.0".to_owned(),
                                pid: 4242,
                                socket: String::new(),
                                started_at_unix_ms: 0,
                            }),
                        },
                    );
                    loop {
                        match read_client_message(&mut stream) {
                            Ok(Some(ClientMessage::Request {
                                id,
                                request: Request::ServerStatus,
                            })) => {
                                let _ = write_server_message(
                                    &mut stream,
                                    &ServerMessage::Response {
                                        id,
                                        response: Response::ServerStatus(ServerStatus {
                                            pid: 4242,
                                            socket: String::new(),
                                            protocol: speaks,
                                            product_version: "0.2.0".to_owned(),
                                            started_at_unix_ms: 0,
                                            panes: alive_panes,
                                            alive_panes,
                                            // Includes the inspection client.
                                            clients: 2,
                                            idle_timeout_secs: 15,
                                        }),
                                    },
                                );
                            }
                            Ok(Some(ClientMessage::Request {
                                id,
                                request: Request::Shutdown { mode },
                            })) => {
                                assert!(matches!(mode, ShutdownMode::KillAll));
                                stopped.store(true, Ordering::Release);
                                let _ = write_server_message(
                                    &mut stream,
                                    &ServerMessage::Response {
                                        id,
                                        response: Response::Ok,
                                    },
                                );
                                return;
                            }
                            // The inspection client disconnects; keep the daemon listening.
                            _ => break,
                        }
                    }
                }
                _ => {}
            }
        }
    });
    Fake { home, endpoint }
}

fn wait_for_stop(stopped: &AtomicBool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if stopped.load(Ordering::Acquire) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn an_old_protocol_daemon_is_inspected_and_stopped_through_the_legacy_handshake() {
    let stopped = Arc::new(AtomicBool::new(false));
    let daemon = fake_daemon(Mode::Legacy, 1, Arc::clone(&stopped));

    let info = inspect_daemon(&daemon.endpoint)
        .expect("inspect")
        .expect("the fake daemon is listening");
    assert_eq!(info.protocol, 2);
    assert_eq!(info.required_protocol, PROTOCOL_VERSION);
    assert_eq!(info.alive_panes, 1);
    assert_eq!(info.clients, 1, "the inspection connection is excluded");
    assert!(info.is_outdated());

    assert!(stop_daemon(&daemon.endpoint).expect("stop"));
    assert!(wait_for_stop(&stopped), "legacy shutdown was not sent");
}

#[test]
fn a_newer_protocol_daemon_is_controlled_through_the_stable_channel() {
    let stopped = Arc::new(AtomicBool::new(false));
    let daemon = fake_daemon(Mode::Control { protocol: 5 }, 0, Arc::clone(&stopped));

    let info = inspect_daemon(&daemon.endpoint)
        .expect("inspect")
        .expect("the fake daemon is listening");
    assert_eq!(info.protocol, 5);
    assert!(info.is_newer());
    assert!(!info.is_outdated());

    let status = control_daemon(&daemon.endpoint, ControlAction::Status).expect("control status");
    assert_eq!(status.control_api, CONTROL_API_VERSION);
    assert!(stop_daemon(&daemon.endpoint).expect("stop"));
    assert!(wait_for_stop(&stopped), "control shutdown was not sent");
}

#[test]
fn an_idle_only_start_refuses_a_busy_older_daemon_without_spawning() {
    let stopped = Arc::new(AtomicBool::new(false));
    let daemon = fake_daemon(Mode::Control { protocol: 3 }, 1, Arc::clone(&stopped));
    let mut paths = DaemonPaths::under(daemon.home.path());
    paths.endpoint = daemon.endpoint.clone();
    paths.endpoint_directory = None;

    let error = nexus_client::DaemonClient::connect_or_spawn_at(&paths)
        .expect_err("a busy old daemon must not be replaced automatically");
    match error {
        DaemonError::Outdated { alive_panes, .. } => assert_eq!(alive_panes, 1),
        other => panic!("expected Outdated, got {other:?}"),
    }
    assert!(!stopped.load(Ordering::Acquire), "the daemon was stopped");
}

#[test]
fn a_missing_endpoint_is_reported_as_not_running() {
    let home = tempfile::tempdir().expect("temp dir");
    let endpoint = home.path().join("missing.sock").display().to_string();
    assert!(inspect_daemon(&endpoint).expect("inspect").is_none());
    assert!(!stop_daemon(&endpoint).expect("stop"));
}
