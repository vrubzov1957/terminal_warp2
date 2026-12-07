// The native askpass broker is a Unix-domain-socket client: on Windows `AskpassBroker::start`
// returns "not implemented" and the whole worker/prompt path below is unreachable. Keep the
// public surface (`AskpassBroker`, `PromptRouter`, `maybe_run_askpass_helper`) intact, but do
// not fail the Windows `-D warnings` gate on helpers/imports that only the Unix worker uses.
#![cfg_attr(not(unix), allow(dead_code, unused_imports))]

use crate::{
    model::{
        AuthPrompt, AuthPromptKind, ConnectionId, PasswordReference, PromptId, SshEvent, SshHostId,
    },
    runtime::{private_tempdir, validate_unix_socket_path},
};
use flume::Sender;
use keyring::Entry;
use parking_lot::Mutex;
use std::{
    collections::HashMap,
    env,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tempfile::TempDir;
use zeroize::Zeroizing;

const ASKPASS_TIMEOUT: Duration = Duration::from_mins(2);

#[derive(Debug)]
struct PromptResponse {
    value: Option<Zeroizing<String>>,
    remember: bool,
}

#[derive(Debug)]
pub(crate) struct AskpassBroker {
    socket_path: PathBuf,
    _directory: Arc<TempDir>,
    running: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

#[derive(Debug, Default)]
pub(crate) struct PromptRouter {
    pending: Mutex<HashMap<PromptId, Sender<PromptResponse>>>,
}

impl PromptRouter {
    pub fn respond(&self, prompt_id: PromptId, value: Option<String>, remember: bool) -> bool {
        self.pending
            .lock()
            .remove(&prompt_id)
            .is_some_and(|sender| {
                sender
                    .send(PromptResponse {
                        value: value.map(Zeroizing::new),
                        remember,
                    })
                    .is_ok()
            })
    }
}

impl AskpassBroker {
    pub fn start(
        host_id: SshHostId,
        connection_id: Option<ConnectionId>,
        password_reference: &PasswordReference,
        event_tx: Sender<SshEvent>,
        prompt_router: &Arc<PromptRouter>,
    ) -> anyhow::Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::net::UnixListener;

            let directory = Arc::new(private_tempdir("nxa-")?);
            let socket_path = directory.path().join("a.sock");
            validate_unix_socket_path(&socket_path)?;
            let listener = UnixListener::bind(&socket_path)?;
            listener.set_nonblocking(false)?;
            let pending_for_thread = Arc::clone(prompt_router);
            let reference_for_thread = password_reference.clone();
            let running = Arc::new(AtomicBool::new(true));
            let running_for_thread = Arc::clone(&running);
            let worker = thread::Builder::new()
                .name(format!("nexus-askpass-{host_id}"))
                .spawn(move || {
                    for connection in listener.incoming() {
                        if !running_for_thread.load(Ordering::Acquire) {
                            break;
                        }
                        let Ok(mut stream) = connection else {
                            break;
                        };
                        let mut prompt_bytes = Vec::with_capacity(256);
                        if stream.read_to_end(&mut prompt_bytes).is_err() {
                            continue;
                        }
                        let prompt_text = String::from_utf8_lossy(&prompt_bytes).trim().to_owned();
                        let kind = classify_prompt(&prompt_text);

                        if kind == AuthPromptKind::Password
                            && let Ok(entry) = Entry::new(
                                &reference_for_thread.service,
                                &reference_for_thread.account,
                            )
                            && let Ok(password) = entry.get_password()
                        {
                            let _ = stream.write_all(password.as_bytes());
                            continue;
                        }

                        if kind == AuthPromptKind::SecurityKeyTouch {
                            let _ = event_tx.try_send(SshEvent::AuthenticationPrompt(AuthPrompt {
                                id: PromptId::new(),
                                host_id,
                                connection_id,
                                kind,
                                message: prompt_text,
                                deadline: Instant::now() + ASKPASS_TIMEOUT,
                            }));
                            let _ = stream.write_all(b"");
                            continue;
                        }

                        let prompt_id = PromptId::new();
                        let (response_tx, response_rx) = flume::bounded(1);
                        pending_for_thread
                            .pending
                            .lock()
                            .insert(prompt_id, response_tx);
                        let event = SshEvent::AuthenticationPrompt(AuthPrompt {
                            id: prompt_id,
                            host_id,
                            connection_id,
                            kind,
                            message: prompt_text,
                            deadline: Instant::now() + ASKPASS_TIMEOUT,
                        });
                        if !send_event(&event_tx, event, &running_for_thread) {
                            pending_for_thread.pending.lock().remove(&prompt_id);
                            continue;
                        }
                        let response = wait_for_response(&response_rx, &running_for_thread);
                        pending_for_thread.pending.lock().remove(&prompt_id);
                        let Some(response) = response else {
                            continue;
                        };
                        if response.remember
                            && kind == AuthPromptKind::Password
                            && let Some(value) = response.value.as_ref()
                            && let Ok(entry) = Entry::new(
                                &reference_for_thread.service,
                                &reference_for_thread.account,
                            )
                        {
                            let _ = entry.set_password(value.as_str());
                        }
                        if let Some(value) = response.value {
                            let _ = stream.write_all(value.as_bytes());
                        }
                    }
                })?;
            Ok(Self {
                socket_path,
                _directory: directory,
                running,
                worker: Some(worker),
            })
        }
        #[cfg(not(unix))]
        {
            let _ = (
                host_id,
                connection_id,
                password_reference,
                event_tx,
                prompt_router,
            );
            anyhow::bail!("native askpass broker is not implemented on this platform")
        }
    }

    #[must_use]
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }
}

impl Drop for AskpassBroker {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        #[cfg(unix)]
        {
            use std::os::unix::net::UnixStream;

            if let Ok(stream) = UnixStream::connect(&self.socket_path) {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        }
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            tracing::warn!("askpass broker worker panicked while shutting down");
        }
    }
}

fn wait_for_response(
    receiver: &flume::Receiver<PromptResponse>,
    running: &AtomicBool,
) -> Option<PromptResponse> {
    let deadline = Instant::now() + ASKPASS_TIMEOUT;
    while running.load(Ordering::Acquire) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return None;
        }
        match receiver.recv_timeout(remaining.min(Duration::from_millis(100))) {
            Ok(response) => return Some(response),
            Err(flume::RecvTimeoutError::Timeout) => {}
            Err(flume::RecvTimeoutError::Disconnected) => return None,
        }
    }
    None
}

fn send_event(sender: &Sender<SshEvent>, mut event: SshEvent, running: &AtomicBool) -> bool {
    let deadline = Instant::now() + ASKPASS_TIMEOUT;
    while running.load(Ordering::Acquire) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return false;
        }
        match sender.send_timeout(event, remaining.min(Duration::from_millis(100))) {
            Ok(()) => return true,
            Err(flume::SendTimeoutError::Timeout(returned)) => event = returned,
            Err(flume::SendTimeoutError::Disconnected(_)) => return false,
        }
    }
    false
}

#[must_use]
pub fn maybe_run_askpass_helper() -> bool {
    let Some(socket_path) = env::var_os("NEXUS_ASKPASS_SOCKET") else {
        return false;
    };
    let prompt = env::args()
        .nth(1)
        .unwrap_or_else(|| "SSH authentication".to_owned());
    #[cfg(unix)]
    {
        use std::os::unix::net::UnixStream;
        let Ok(mut stream) = UnixStream::connect(PathBuf::from(socket_path)) else {
            std::process::exit(1);
        };
        let _ = stream.write_all(prompt.as_bytes());
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let mut response = Vec::new();
        if stream.read_to_end(&mut response).is_ok() && !response.is_empty() {
            let _ = std::io::stdout().write_all(&response);
            true
        } else {
            std::process::exit(1);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (socket_path, prompt);
        std::process::exit(1);
    }
}

fn classify_prompt(prompt: &str) -> AuthPromptKind {
    let lower = prompt.to_ascii_lowercase();
    if lower.contains("are you sure you want to continue connecting")
        || lower.contains("authenticity of host")
    {
        AuthPromptKind::HostKeyConfirmation
    } else if lower.contains("verification code")
        || lower.contains("one-time")
        || lower.contains("otp")
        || lower.contains("token")
    {
        AuthPromptKind::OneTimeCode
    } else if lower.contains("passphrase") {
        AuthPromptKind::Passphrase
    } else if lower.contains("password") {
        AuthPromptKind::Password
    } else if lower.contains("touch") && lower.contains("security key") {
        AuthPromptKind::SecurityKeyTouch
    } else {
        AuthPromptKind::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_prompts() {
        assert_eq!(classify_prompt("Password:"), AuthPromptKind::Password);
        assert_eq!(
            classify_prompt("Enter verification code:"),
            AuthPromptKind::OneTimeCode
        );
        assert_eq!(
            classify_prompt("Are you sure you want to continue connecting (yes/no)?"),
            AuthPromptKind::HostKeyConfirmation
        );
    }

    #[cfg(unix)]
    #[test]
    fn dropping_broker_stops_worker_and_removes_socket() {
        let (event_tx, _event_rx) = flume::bounded(1);
        let prompt_router = Arc::new(PromptRouter::default());
        let password_reference = PasswordReference {
            service: "dev.nexus.test".to_owned(),
            account: "askpass-drop".to_owned(),
        };
        let broker = AskpassBroker::start(
            SshHostId::new(),
            None,
            &password_reference,
            event_tx,
            &prompt_router,
        )
        .expect("start askpass broker");
        let socket_path = broker.socket_path().to_path_buf();
        assert!(socket_path.exists());
        drop(broker);
        assert!(!socket_path.exists());
    }
}
