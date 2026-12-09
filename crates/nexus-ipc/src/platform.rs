//! Transport adapters with one API on every platform.
//!
//! macOS/Linux use a Unix domain socket. Windows uses an `AF_UNIX` socket through the safe
//! `uds_windows` crate (Windows 10 1803+), so the daemon keeps the same nonblocking accept,
//! timeout, clone and shutdown contract on every platform. The module is compile-gated so the rest
//! of the daemon never contains transport `cfg` branches.

use std::io::{self, Read, Write};

#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(windows)]
use uds_windows::UnixStream;

/// One connected transport stream.
///
/// Local daemon endpoints use the platform's Unix socket (`AF_UNIX` on Windows). A remote daemon
/// reached through `ssh -L` may instead use a loopback TCP port: Windows OpenSSH cannot bind a
/// local Unix socket (`w32_bind` returns `ENOTSUP`), but it can forward a remote Unix socket to a
/// local TCP port. The protocol is stream-shaped, so both variants share the same reader/writer
/// and timeout contract.
#[derive(Debug)]
pub enum LocalStream {
    Unix(UnixStream),
    Tcp(std::net::TcpStream),
}

impl Read for LocalStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Unix(stream) => stream.read(buffer),
            Self::Tcp(stream) => stream.read(buffer),
        }
    }
}

impl Write for LocalStream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        match self {
            Self::Unix(stream) => stream.write(buffer),
            Self::Tcp(stream) => stream.write(buffer),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Unix(stream) => stream.flush(),
            Self::Tcp(stream) => stream.flush(),
        }
    }
}

impl LocalStream {
    pub fn try_clone(&self) -> io::Result<Self> {
        match self {
            Self::Unix(stream) => stream.try_clone().map(Self::Unix),
            Self::Tcp(stream) => stream.try_clone().map(Self::Tcp),
        }
    }

    pub fn set_read_timeout(&self, timeout: Option<std::time::Duration>) -> io::Result<()> {
        match self {
            Self::Unix(stream) => stream.set_read_timeout(timeout),
            Self::Tcp(stream) => stream.set_read_timeout(timeout),
        }
    }

    pub fn set_write_timeout(&self, timeout: Option<std::time::Duration>) -> io::Result<()> {
        match self {
            Self::Unix(stream) => stream.set_write_timeout(timeout),
            Self::Tcp(stream) => stream.set_write_timeout(timeout),
        }
    }

    pub fn shutdown(&self) -> io::Result<()> {
        match self {
            Self::Unix(stream) => stream.shutdown(std::net::Shutdown::Both),
            Self::Tcp(stream) => stream.shutdown(std::net::Shutdown::Both),
        }
    }
}

/// Connect to a loopback TCP forward created by `ssh -L` on a host whose OpenSSH cannot bind a
/// local Unix socket (Windows). The connection is stream-compatible with the local socket.
pub fn connect_tcp(address: &str) -> io::Result<LocalStream> {
    let stream = std::net::TcpStream::connect(address)?;
    stream.set_nodelay(true)?;
    Ok(LocalStream::Tcp(stream))
}

#[cfg(unix)]
pub use unix::{LocalListener, accept, bind, connect, remove_endpoint};

#[cfg(windows)]
pub use windows::{LocalListener, accept, bind, connect, remove_endpoint};

pub fn try_clone(stream: &LocalStream) -> io::Result<LocalStream> {
    stream.try_clone()
}

pub fn set_read_timeout(
    stream: &LocalStream,
    timeout: Option<std::time::Duration>,
) -> io::Result<()> {
    stream.set_read_timeout(timeout)
}

pub fn set_write_timeout(
    stream: &LocalStream,
    timeout: Option<std::time::Duration>,
) -> io::Result<()> {
    stream.set_write_timeout(timeout)
}

pub fn shutdown_stream(stream: &LocalStream) -> io::Result<()> {
    stream.shutdown()
}

#[must_use]
pub fn peer_uid(stream: &LocalStream) -> Option<u32> {
    match stream {
        LocalStream::Unix(stream) => unix_peer_uid(stream),
        LocalStream::Tcp(_) => None,
    }
}

#[cfg(unix)]
fn unix_peer_uid(stream: &UnixStream) -> Option<u32> {
    nexus_process::unix_peer_uid(stream)
}

#[cfg(windows)]
fn unix_peer_uid(_stream: &UnixStream) -> Option<u32> {
    None
}

#[cfg(unix)]
mod unix {
    use super::io;
    use std::os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    };
    use std::path::{Path, PathBuf};

    #[derive(Debug)]
    pub struct LocalListener {
        inner: UnixListener,
        endpoint: PathBuf,
    }

    pub fn bind(endpoint: &str) -> io::Result<LocalListener> {
        let path = PathBuf::from(endpoint);
        // The managed socket directory is created and hardened by `DaemonPaths::ensure_directory`.
        // A caller-supplied `--socket` may point at a shared location such as `/tmp`; never chmod
        // that parent here.
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        Ok(LocalListener {
            inner: listener,
            endpoint: path,
        })
    }

    pub fn accept(listener: &LocalListener) -> io::Result<(super::LocalStream, Option<u32>)> {
        let (stream, _address) = listener.inner.accept()?;
        let uid = super::unix_peer_uid(&stream);
        stream.set_nonblocking(false)?;
        Ok((super::LocalStream::Unix(stream), uid))
    }

    pub fn connect(endpoint: &str) -> io::Result<super::LocalStream> {
        UnixStream::connect(Path::new(endpoint)).map(super::LocalStream::Unix)
    }

    pub fn remove_endpoint(endpoint: &str) {
        let _ = std::fs::remove_file(endpoint);
    }

    impl LocalListener {
        #[must_use]
        pub fn endpoint(&self) -> &Path {
            &self.endpoint
        }

        pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
            self.inner.set_nonblocking(nonblocking)
        }

        pub fn accept(&self) -> io::Result<(super::LocalStream, Option<u32>)> {
            accept(self)
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::io;
    use std::path::{Path, PathBuf};
    use uds_windows::{UnixListener, UnixStream};

    #[derive(Debug)]
    pub struct LocalListener {
        inner: UnixListener,
        endpoint: PathBuf,
    }

    pub fn bind(endpoint: &str) -> io::Result<LocalListener> {
        let path = PathBuf::from(endpoint);
        // The managed socket directory is created and ACL-private through `%TEMP%` by
        // `DaemonPaths::ensure_directory`; a caller-supplied `--socket` may point elsewhere.
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let listener = UnixListener::bind(&path)?;
        listener.set_nonblocking(true)?;
        Ok(LocalListener {
            inner: listener,
            endpoint: path,
        })
    }

    pub fn accept(listener: &LocalListener) -> io::Result<(super::LocalStream, Option<u32>)> {
        let (stream, _address) = listener.inner.accept()?;
        stream.set_nonblocking(false)?;
        // AF_UNIX on Windows has no portable peer uid; the endpoint lives in the account's
        // private temp directory and inherits its ACL.
        Ok((super::LocalStream::Unix(stream), None))
    }

    pub fn connect(endpoint: &str) -> io::Result<super::LocalStream> {
        match UnixStream::connect(Path::new(endpoint)) {
            Ok(stream) => Ok(super::LocalStream::Unix(stream)),
            // A listener that exited without unlinking its AF_UNIX file leaves a stale path.
            // Unix reports `ECONNREFUSED`/`ENOENT`; Windows reports `WSAENETDOWN` (10050).
            // Normalize it so the client treats the endpoint as "no daemon", removes the stale
            // file in the daemon's `remove_stale_endpoint`, and starts a fresh daemon instead of
            // silently falling back to in-process sessions.
            Err(error) if error.raw_os_error() == Some(10050) => {
                Err(io::Error::new(io::ErrorKind::ConnectionRefused, error))
            }
            Err(error) => Err(error),
        }
    }

    pub fn remove_endpoint(endpoint: &str) {
        let _ = std::fs::remove_file(endpoint);
    }

    impl LocalListener {
        #[must_use]
        pub fn endpoint(&self) -> &Path {
            &self.endpoint
        }

        pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
            self.inner.set_nonblocking(nonblocking)
        }

        pub fn accept(&self) -> io::Result<(super::LocalStream, Option<u32>)> {
            accept(self)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        time::{Duration, Instant},
    };

    fn endpoint(directory: &std::path::Path, name: &str) -> String {
        directory.join(name).display().to_string()
    }

    fn accept_with_retry(listener: &LocalListener) -> LocalStream {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match accept(listener) {
                Ok((stream, _)) => return stream,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "listener did not accept in time");
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("accept failed: {error}"),
            }
        }
    }

    #[test]
    fn connecting_to_a_missing_endpoint_reports_not_running() {
        let directory = tempfile::tempdir().expect("temp directory");
        let endpoint = endpoint(directory.path(), "missing.sock");
        let error = connect(&endpoint).expect_err("a missing endpoint must not connect");
        assert!(
            matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ),
            "unexpected error for a missing endpoint: {error:?}"
        );
    }

    #[test]
    fn connecting_to_a_stale_endpoint_reports_not_running() {
        let directory = tempfile::tempdir().expect("temp directory");
        let endpoint = endpoint(directory.path(), "stale.sock");
        let listener = bind(&endpoint).expect("bind");
        // Drop the listener without removing the path: this is the state a crashed or
        // force-killed daemon leaves behind. The client must treat it as "no daemon" and start
        // one; Windows reports WSAENETDOWN here while Unix reports ECONNREFUSED.
        drop(listener);
        let error = connect(&endpoint).expect_err("a stale endpoint must not connect");
        assert!(
            matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ),
            "unexpected error for a stale endpoint: {error:?}"
        );
    }

    #[test]
    fn loopback_tcp_transport_round_trips() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("tcp listener");
        let address = listener.local_addr().expect("address").to_string();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            stream.write_all(b"tcp").expect("write");
        });
        let mut client = connect_tcp(&address).expect("tcp connect");
        let mut buffer = [0u8; 3];
        client.read_exact(&mut buffer).expect("read");
        assert_eq!(&buffer, b"tcp");
        server.join().expect("server thread");
    }

    #[test]
    fn loopback_tcp_transport_reports_read_timeouts() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("tcp listener");
        let address = listener.local_addr().expect("address").to_string();
        let server = std::thread::spawn(move || {
            let (_stream, _) = listener.accept().expect("accept");
            std::thread::sleep(Duration::from_millis(500));
        });
        let mut client = connect_tcp(&address).expect("tcp connect");
        set_read_timeout(&client, Some(Duration::from_millis(50))).expect("read timeout");
        let mut byte = [0u8; 1];
        let error = client.read(&mut byte).expect_err("read must time out");
        assert!(
            matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ),
            "unexpected timeout error: {error:?}"
        );
        server.join().expect("server thread");
    }

    #[test]
    fn local_transport_round_trips_and_supports_two_clients() {
        let directory = tempfile::tempdir().expect("temp directory");
        let endpoint = endpoint(directory.path(), "round-trip.sock");
        let listener = bind(&endpoint).expect("bind");

        let first = connect(&endpoint).expect("first connect");
        let mut server_first = accept_with_retry(&listener);
        let mut first_writer = try_clone(&first).expect("clone first");
        first_writer.write_all(b"hello").expect("write");
        let mut buffer = [0u8; 5];
        server_first.read_exact(&mut buffer).expect("read");
        assert_eq!(&buffer, b"hello");

        let mut second = connect(&endpoint).expect("second connect");
        let mut server_second = accept_with_retry(&listener);
        second.write_all(b"world").expect("second write");
        let mut buffer = [0u8; 5];
        server_second.read_exact(&mut buffer).expect("second read");
        assert_eq!(&buffer, b"world");

        shutdown_stream(&first).expect("shutdown first");
        shutdown_stream(&second).expect("shutdown second");
        remove_endpoint(&endpoint);
    }

    #[test]
    fn local_transport_reports_read_timeouts_instead_of_blocking() {
        let directory = tempfile::tempdir().expect("temp directory");
        let endpoint = endpoint(directory.path(), "timeout.sock");
        let listener = bind(&endpoint).expect("bind");
        let _client = connect(&endpoint).expect("connect");
        let mut server = accept_with_retry(&listener);
        set_read_timeout(&server, Some(Duration::from_millis(50))).expect("read timeout");

        let started = Instant::now();
        let mut byte = [0u8; 1];
        let error = server.read(&mut byte).expect_err("read must time out");
        assert!(
            matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ),
            "unexpected timeout error: {error:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(2));
        remove_endpoint(&endpoint);
    }

    #[test]
    fn local_transport_shutdown_is_visible_to_the_peer() {
        let directory = tempfile::tempdir().expect("temp directory");
        let endpoint = endpoint(directory.path(), "shutdown.sock");
        let listener = bind(&endpoint).expect("bind");
        let client = connect(&endpoint).expect("connect");
        let mut server = accept_with_retry(&listener);
        set_read_timeout(&server, Some(Duration::from_secs(2))).expect("read timeout");
        shutdown_stream(&client).expect("shutdown");
        let mut buffer = [0u8; 1];
        match server.read(&mut buffer) {
            Ok(0) => {}
            Ok(count) => panic!("unexpected {count} bytes after shutdown"),
            Err(error) => assert!(
                matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::BrokenPipe
                ),
                "unexpected shutdown error: {error:?}"
            ),
        }
        remove_endpoint(&endpoint);
    }
}
