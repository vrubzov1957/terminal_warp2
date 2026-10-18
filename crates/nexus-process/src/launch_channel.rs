//! The one-instance launch channel: how a second Nexus hands a directory to the running one.
//!
//! Windows starts a *new process* every time the user launches the executable from the file
//! manager. Opening a folder that way must add a tab to the window the user already has open — not
//! start a second Nexus that restores the same persisted tab set, duplicates every session and then
//! races the first window over the topology file.
//!
//! The channel is deliberately minimal. The first process creates a byte-mode named pipe; every
//! later launch writes one small message into it and exits before any window exists. There are
//! exactly two of them — "open this directory as a tab" and "just show the window that is already
//! running" — and nothing else travels over the pipe: no commands, configuration or credentials. A
//! broken or hostile message can at worst ask the running window to open a tab for a directory that
//! must already exist on disk (the receiver re-validates it).
//!
//! The pipe is created with the default security descriptor: only the user who owns the first
//! instance can connect. A launch that cannot reach the pipe (no instance, the running instance is
//! elevated, or the name is momentarily busy) falls back to ordinary behaviour — open a window —
//! because refusing to start would be worse than an extra window.

// The message type is portable (the UI and `main` name it on every platform); the pipe that
// carries it is not.
use std::path::PathBuf;

#[cfg(windows)]
use std::{
    io::Write,
    path::Path,
    time::{Duration, Instant},
};

/// Name of the launch pipe. Versioned so two builds with different message semantics can never
/// talk to each other; the name is local to the machine and the default pipe ACL to the user.
/// Version 2 added the `activate` verb, so a v1 instance that would have read that verb as a
/// directory path is deliberately unreachable.
#[cfg(windows)]
pub const PIPE_NAME: &str = r"\\.\pipe\nexus-terminal-launch-v2";

/// How long the server waits for a client to finish writing before it drops the connection.
#[cfg(windows)]
const MESSAGE_TIMEOUT: Duration = Duration::from_secs(5);

/// What a later launch asked the running window to do.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LaunchMessage {
    /// Open one additional tab in this directory, keeping the tabs the window already has.
    OpenDirectory(PathBuf),
    /// Open no tab at all (the launch carried no directory): bring the running window forward
    /// instead of starting a second Nexus that would restore the same tab set again.
    Activate,
}

/// Verbs of the wire format. A message is `<verb>\n` or `<verb>\n<payload>\n`; a Windows file name
/// cannot contain a newline, so every separator is unambiguous. The trailing newline is what ends
/// the message — the reader never waits for the client to disconnect (that made every forwarded
/// launch take the full timeout before the tab appeared).
#[cfg(windows)]
const OPEN_VERB: &str = "open";
#[cfg(windows)]
const ACTIVATE_VERB: &str = "activate";

/// Serialise a launch message for the pipe.
#[cfg(windows)]
fn encode_message(message: &LaunchMessage) -> Vec<u8> {
    match message {
        LaunchMessage::OpenDirectory(directory) => {
            let path = directory.to_string_lossy();
            let mut bytes = Vec::with_capacity(path.len() + OPEN_VERB.len() + 1);
            bytes.extend_from_slice(OPEN_VERB.as_bytes());
            bytes.push(b'\n');
            bytes.extend_from_slice(path.as_bytes());
            bytes.push(b'\n');
            bytes
        }
        LaunchMessage::Activate => {
            let mut bytes = ACTIVATE_VERB.as_bytes().to_vec();
            bytes.push(b'\n');
            bytes
        }
    }
}

/// Whether the bytes read so far form a complete message.
///
/// This is what keeps a forwarded launch fast: `ReadFile` returns as soon as the client's bytes
/// arrive, so the listener stops on the message's own terminator instead of polling until the
/// client closes or the timeout expires.
#[cfg(windows)]
fn message_is_complete(bytes: &[u8]) -> bool {
    let Some(separator) = bytes.iter().position(|byte| *byte == b'\n') else {
        return false;
    };
    let verb = &bytes[..separator];
    if verb == ACTIVATE_VERB.as_bytes() {
        return true;
    }
    if verb == OPEN_VERB.as_bytes() {
        return bytes[separator + 1..].contains(&b'\n');
    }
    // An unknown verb is decidable (and rejected) as soon as its first line is terminated.
    true
}

/// Parse what the client wrote. Anything unrecognised is `None`, which the listener treats as a
/// client that had nothing to say (no window opens, the next launch gets a fresh pipe instance).
#[cfg(windows)]
fn decode_message(bytes: &[u8]) -> Option<LaunchMessage> {
    if bytes.is_empty() {
        return None;
    }
    let (verb, payload) = match bytes.iter().position(|byte| *byte == b'\n') {
        Some(separator) => (&bytes[..separator], Some(&bytes[separator + 1..])),
        None => (bytes, None),
    };
    match (verb, payload) {
        (verb, payload)
            if verb == ACTIVATE_VERB.as_bytes()
                && payload.is_none_or(|payload| payload.is_empty()) =>
        {
            Some(LaunchMessage::Activate)
        }
        (verb, Some(payload)) if verb == OPEN_VERB.as_bytes() => {
            // `PathBuf` is built from the lossy text on purpose: a path that is not valid UTF-8
            // cannot be forwarded by this protocol, and the receiver re-validates it against the
            // filesystem anyway.
            let path = String::from_utf8_lossy(payload);
            let path = path.trim_end_matches(['\r', '\n']);
            if path.is_empty() {
                None
            } else {
                Some(LaunchMessage::OpenDirectory(PathBuf::from(path)))
            }
        }
        _ => None,
    }
}

/// A listener for launch requests sent by later instances of the same build.
///
/// Dropping the receiver is how the application says "no window can take these any more"; the
/// listener thread then exits on its own.
#[cfg(windows)]
#[derive(Debug)]
pub struct LaunchChannel {
    receiver: std::sync::mpsc::Receiver<LaunchMessage>,
}

#[cfg(windows)]
impl LaunchChannel {
    /// Block until the next launch request arrives. `None` means the channel was closed.
    #[must_use]
    pub fn receive(&self) -> Option<LaunchMessage> {
        self.receiver.recv().ok()
    }
}

/// Claim the launch pipe and start listening for directory requests.
///
/// Returns an error when another instance already owns the name (`ERROR_ACCESS_DENIED`); the caller
/// then behaves like any other second instance instead of pretending to be the primary. The first
/// pipe instance is created before this function returns, so a launch that starts while the app is
/// still booting cannot slip through and open a second window.
#[cfg(windows)]
pub fn listen_for_launches() -> std::io::Result<LaunchChannel> {
    listen_at(PIPE_NAME)
}

/// Hand `directory` to the running instance.
///
/// `Ok(())` means the running window received it and this process must exit without opening a
/// window. Any error means "no usable instance": the caller continues as a normal launch.
#[cfg(windows)]
pub fn forward_launch(directory: &Path) -> std::io::Result<()> {
    forward_to(
        PIPE_NAME,
        &LaunchMessage::OpenDirectory(directory.to_path_buf()),
    )
}

/// Ask the running instance to show its window; this launch has nothing of its own to open.
///
/// Same contract as [`forward_launch`]: success means the process must exit without a window.
#[cfg(windows)]
pub fn forward_activate() -> std::io::Result<()> {
    forward_to(PIPE_NAME, &LaunchMessage::Activate)
}

#[cfg(windows)]
fn listen_at(name: &str) -> std::io::Result<LaunchChannel> {
    let first = PipeServer::create(name)?;
    let name = name.to_owned();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("nexus-launch-channel".to_owned())
        .spawn(move || {
            let mut pending = Some(first);
            loop {
                let server = match pending.take() {
                    Some(server) => server,
                    // A failed recreation is transient by definition (the name is ours); retrying
                    // keeps the feature alive for the rest of the process lifetime.
                    None => match PipeServer::create(&name) {
                        Ok(server) => server,
                        // The name is ours, so this can only be a transient allocation failure.
                        // Retrying keeps the feature alive for the rest of the process lifetime;
                        // a launch that arrives in the gap simply opens its own window.
                        Err(_) => {
                            std::thread::sleep(Duration::from_millis(200));
                            continue;
                        }
                    },
                };
                // A client that disconnects midway produces no directory and no window; the next
                // instance gets a fresh pipe. Nothing is logged here because this crate has no
                // logging dependency and the failure has no user-visible consequence.
                if let Ok(Some(message)) = server.next_message()
                    && sender.send(message).is_err()
                {
                    return;
                }
            }
        })?;
    Ok(LaunchChannel { receiver })
}

#[cfg(windows)]
fn forward_to(name: &str, message: &LaunchMessage) -> std::io::Result<()> {
    let mut pipe = std::fs::OpenOptions::new().write(true).open(name)?;
    pipe.write_all(&encode_message(message))?;
    pipe.flush()
}

/// One server-side pipe instance, closed exactly once by `Drop`.
#[cfg(windows)]
struct PipeServer {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

// SAFETY: a named-pipe handle is an owned kernel handle. The listener thread owns exactly one
// instance at a time, every Win32 call used here is documented as callable from any thread, and the
// handle is closed exactly once in `Drop`.
#[cfg(windows)]
unsafe impl Send for PipeServer {}

#[cfg(windows)]
impl PipeServer {
    fn create(name: &str) -> std::io::Result<Self> {
        use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_INBOUND;
        use windows_sys::Win32::System::Pipes::{
            CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        let name = super::to_wide(name);
        // SAFETY: `name` is a NUL-terminated wide string that outlives the call; the remaining
        // arguments are plain flags and buffer sizes, and a null security descriptor means "default
        // ACL" (which grants access to the creating user only). Failure is reported below.
        let handle = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_INBOUND,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                // Exactly one instance makes the *name* exclusive: a second Nexus that tries to
                // become the primary fails here instead of quietly listening on its own instance.
                1,
                0,
                4096,
                0,
                std::ptr::null(),
            )
        };
        if handle == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self { handle })
    }

    /// Block on one client, read its single message and disconnect.
    fn next_message(&self) -> std::io::Result<Option<LaunchMessage>> {
        use windows_sys::Win32::Foundation::ERROR_PIPE_CONNECTED;
        use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, DisconnectNamedPipe};

        // SAFETY: `self.handle` is a live pipe instance owned by this value. A client that attached
        // between creation and this call makes the call fail — normally with
        // `ERROR_PIPE_CONNECTED`, which the documentation defines as success, but a client that
        // connected *and* left inside that window can surface as `ERROR_INVALID_HANDLE`. That is a
        // race, not a broken pipe: the request is already buffered, so any failure falls through to
        // the read and only a genuinely empty instance reports the error.
        let connected = unsafe { ConnectNamedPipe(self.handle, std::ptr::null_mut()) };
        let connect_error = (connected == 0).then(std::io::Error::last_os_error);
        if let Some(error) = connect_error
            && error.raw_os_error() != Some(ERROR_PIPE_CONNECTED as i32)
        {
            let message = self.read_message();
            // SAFETY: the instance is either connected, already released by its client, or was
            // never connected; disconnecting it in all three states is defined and lets the
            // listener rebuild a usable instance.
            unsafe {
                DisconnectNamedPipe(self.handle);
            }
            return match message {
                Ok(bytes) if !bytes.is_empty() => Ok(decode_message(&bytes)),
                Ok(_) => Err(error),
                Err(read_error) => Err(read_error),
            };
        }
        let message = self.read_message();
        // SAFETY: the instance is connected (or its client already left); disconnecting it lets the
        // same handle serve the next launch.
        unsafe {
            DisconnectNamedPipe(self.handle);
        }
        Ok(decode_message(&message?))
    }

    /// Read until end-of-message or [`MESSAGE_TIMEOUT`], so a client that connects and then stalls
    /// cannot wedge the listener forever.
    ///
    /// The byte counter alone is not enough: a client that writes and immediately closes leaves the
    /// instance in the connected state with its message still buffered, and `PeekNamedPipe` can then
    /// report `ERROR_BROKEN_PIPE`. Dropping the message there made the round trip racy (the test
    /// failed roughly one run in two), so a failed peek falls through to `ReadFile`, which drains
    /// buffered bytes before it reports a broken pipe — and cannot block, because the pipe is known
    /// to have no connected client at that point.
    fn read_message(&self) -> std::io::Result<Vec<u8>> {
        use windows_sys::Win32::Foundation::{ERROR_BROKEN_PIPE, ERROR_PIPE_NOT_CONNECTED};
        use windows_sys::Win32::Storage::FileSystem::ReadFile;
        use windows_sys::Win32::System::Pipes::PeekNamedPipe;

        let mut buffer = vec![0u8; 4096];
        let mut length = 0usize;
        let deadline = Instant::now() + MESSAGE_TIMEOUT;
        // `PeekNamedPipe` needs a real destination buffer even when the caller only wants the byte
        // count; one scratch byte is enough because peeking never consumes the data.
        let mut scratch = [0u8; 1];
        let mut client_gone = false;
        while length < buffer.len() {
            let mut available = 0u32;
            // SAFETY: `scratch` is a valid one-byte writable buffer, `available` is a local out
            // parameter, and the remaining arguments may be null for a byte-count query.
            let peeked = unsafe {
                PeekNamedPipe(
                    self.handle,
                    scratch.as_mut_ptr().cast(),
                    u32::try_from(scratch.len()).unwrap_or(1),
                    std::ptr::null_mut(),
                    &raw mut available,
                    std::ptr::null_mut(),
                )
            };
            if peeked == 0 {
                let error = std::io::Error::last_os_error();
                if matches!(
                    error.raw_os_error(),
                    Some(code)
                        if code == ERROR_BROKEN_PIPE as i32 || code == ERROR_PIPE_NOT_CONNECTED as i32
                ) {
                    client_gone = true;
                    break;
                }
                return Err(error);
            }
            if available == 0 {
                if Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            let capacity = u32::try_from(buffer.len() - length).unwrap_or(u32::MAX);
            let mut read = 0u32;
            // SAFETY: the destination is the writable tail of `buffer`, `read` is a local out
            // parameter, and both stay valid for the duration of the call.
            let ok = unsafe {
                ReadFile(
                    self.handle,
                    buffer[length..].as_mut_ptr(),
                    available.min(capacity),
                    &raw mut read,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                let error = std::io::Error::last_os_error();
                if error.raw_os_error() == Some(ERROR_BROKEN_PIPE as i32) {
                    client_gone = true;
                    break;
                }
                return Err(error);
            }
            length += read as usize;
            if read == 0 || message_is_complete(&buffer[..length]) {
                break;
            }
        }
        if client_gone && length == 0 {
            // Peeking failed on a disconnected instance: drain whatever the client wrote before it
            // left. `ReadFile` on a pipe with no connected client never blocks — it returns the
            // buffered bytes or `ERROR_BROKEN_PIPE` — so the listener stays bounded either way.
            let mut read = 0u32;
            // SAFETY: `buffer` is an empty writable slice and `read` is a local out parameter; both
            // stay valid for the duration of the call.
            let ok = unsafe {
                ReadFile(
                    self.handle,
                    buffer.as_mut_ptr(),
                    u32::try_from(buffer.len()).unwrap_or(u32::MAX),
                    &raw mut read,
                    std::ptr::null_mut(),
                )
            };
            if ok != 0 {
                length = read as usize;
            }
        }
        buffer.truncate(length);
        Ok(buffer)
    }
}

#[cfg(windows)]
impl Drop for PipeServer {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value and closed exactly once.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

/// Prove the server and the client agree on the wire format and that the name stays exclusive.
///
/// These tests run both halves in one process: the listener thread is started exactly as the
/// application starts it and a real connect/write/read cycle happens over the kernel. The pipe
/// names are unique per test so the two tests cannot block each other.
#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn test_pipe(label: &str) -> String {
        format!(
            r"\\.\pipe\nexus-terminal-launch-test-{label}-{}",
            std::process::id()
        )
    }

    #[test]
    fn a_forwarded_launch_reaches_the_listener_verbatim() {
        let name = test_pipe("forward");
        let channel = listen_at(&name).expect("claim the launch pipe");
        let directory =
            std::env::temp_dir().join(format!("nexus-launch-channel-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("create the test directory");
        forward_to(&name, &LaunchMessage::OpenDirectory(directory.clone()))
            .expect("forward a launch to the listener");

        let received = channel
            .receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("the listener receives the forwarded directory");
        assert_eq!(received, LaunchMessage::OpenDirectory(directory));
    }

    #[test]
    fn a_forwarded_activate_reaches_the_listener() {
        // A launch with no directory must not restore the tab set a second time; it asks the
        // running window to come forward instead.
        let name = test_pipe("activate");
        let channel = listen_at(&name).expect("claim the launch pipe");
        forward_to(&name, &LaunchMessage::Activate).expect("forward an activate request");

        let received = channel
            .receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("the listener receives the request");
        assert_eq!(received, LaunchMessage::Activate);
    }

    #[test]
    fn the_wire_format_round_trips_both_verbs() {
        for message in [
            LaunchMessage::Activate,
            LaunchMessage::OpenDirectory(PathBuf::from(r"C:\src\project")),
            // Spaces, non-ASCII and a UNC share must survive the encoding.
            LaunchMessage::OpenDirectory(PathBuf::from(r"C:\Users\Иван\Мои проекты")),
            LaunchMessage::OpenDirectory(PathBuf::from(r"\\server\share\dir")),
        ] {
            let decoded = decode_message(&encode_message(&message));
            assert_eq!(decoded, Some(message));
        }
    }

    #[test]
    fn unknown_or_empty_messages_are_ignored() {
        // A torn write, a foreign client or a message from a different build must never open a
        // tab; the listener simply waits for the next launch.
        for bytes in [
            &b""[..],
            b"activate\nC:\\extra",
            b"open\n",
            b"open",
            b"bogus\nC:\\dir",
            b"unknown",
            b"\r\n",
        ] {
            assert_eq!(decode_message(bytes), None, "{bytes:?}");
        }
    }

    #[test]
    fn a_second_listener_cannot_claim_the_same_pipe() {
        // Two primaries would both restore the tab set; only the first claim may succeed.
        let name = test_pipe("exclusive");
        let _first = listen_at(&name).expect("claim the launch pipe");
        assert!(listen_at(&name).is_err(), "the pipe name must be exclusive");
    }

    #[test]
    fn forwarding_without_an_instance_reports_an_error() {
        // The caller uses exactly this signal to decide "open a window after all".
        let name = test_pipe("absent");
        assert!(forward_to(&name, &LaunchMessage::Activate).is_err());
        assert!(forward_to(&name, &LaunchMessage::OpenDirectory(PathBuf::from(r"C:\"))).is_err());
    }
}
