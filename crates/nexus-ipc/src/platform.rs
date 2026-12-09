//! Transport adapters with one API on every platform.
//!
//! macOS/Linux use a Unix domain socket. Windows uses an AF_UNIX socket through the safe
//! `uds_windows` crate (Windows 10 1803+), so the daemon keeps the same nonblocking accept,
//! timeout, clone and shutdown contract on every platform. The module is compile-gated so the rest
//! of the daemon never contains transport `cfg` branches.

use std::io;

#[cfg(unix)]
pub use unix::{
    LocalListener, LocalStream, accept, bind, connect, peer_uid, remove_endpoint, set_read_timeout,
    set_write_timeout, shutdown_stream, try_clone,
};

#[cfg(windows)]
pub use windows::{
    LocalListener, LocalStream, accept, bind, connect, peer_uid, remove_endpoint, set_read_timeout,
    set_write_timeout, shutdown_stream, try_clone,
};

#[cfg(unix)]
mod unix {
    use super::io;
    use std::os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    };
    use std::path::{Path, PathBuf};

    pub type LocalStream = UnixStream;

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

    pub fn accept(listener: &LocalListener) -> io::Result<(LocalStream, Option<u32>)> {
        let (stream, _address) = listener.inner.accept()?;
        let uid = peer_uid(&stream);
        stream.set_nonblocking(false)?;
        Ok((stream, uid))
    }

    pub fn connect(endpoint: &str) -> io::Result<LocalStream> {
        UnixStream::connect(Path::new(endpoint))
    }

    pub fn try_clone(stream: &LocalStream) -> io::Result<LocalStream> {
        stream.try_clone()
    }

    /// Half-close the socket so the peer sees EOF. Every clone refers to the same socket, so a
    /// client can keep a control handle while reader/writer threads own their own clones.
    pub fn shutdown_stream(stream: &LocalStream) -> io::Result<()> {
        stream.shutdown(std::net::Shutdown::Both)
    }

    #[must_use]
    pub fn peer_uid(stream: &LocalStream) -> Option<u32> {
        nexus_process::unix_peer_uid(stream)
    }

    pub fn remove_endpoint(endpoint: &str) {
        let _ = std::fs::remove_file(endpoint);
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

    impl LocalListener {
        #[must_use]
        pub fn endpoint(&self) -> &Path {
            &self.endpoint
        }

        pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
            self.inner.set_nonblocking(nonblocking)
        }

        pub fn accept(&self) -> io::Result<(LocalStream, Option<u32>)> {
            accept(self)
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::io;
    use std::path::{Path, PathBuf};
    use uds_windows::{UnixListener, UnixStream};

    pub type LocalStream = UnixStream;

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

    pub fn accept(listener: &LocalListener) -> io::Result<(LocalStream, Option<u32>)> {
        let (stream, _address) = listener.inner.accept()?;
        stream.set_nonblocking(false)?;
        // AF_UNIX on Windows has no portable peer uid; the endpoint lives in the account's
        // private temp directory and inherits its ACL.
        Ok((stream, None))
    }

    pub fn connect(endpoint: &str) -> io::Result<LocalStream> {
        match UnixStream::connect(Path::new(endpoint)) {
            Ok(stream) => Ok(stream),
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

    pub fn try_clone(stream: &LocalStream) -> io::Result<LocalStream> {
        stream.try_clone()
    }

    pub fn shutdown_stream(stream: &LocalStream) -> io::Result<()> {
        stream.shutdown(std::net::Shutdown::Both)
    }

    #[must_use]
    pub fn peer_uid(_stream: &LocalStream) -> Option<u32> {
        None
    }

    pub fn remove_endpoint(endpoint: &str) {
        let _ = std::fs::remove_file(endpoint);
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

    impl LocalListener {
        #[must_use]
        pub fn endpoint(&self) -> &Path {
            &self.endpoint
        }

        pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
            self.inner.set_nonblocking(nonblocking)
        }

        pub fn accept(&self) -> io::Result<(LocalStream, Option<u32>)> {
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
    fn local_transport_round_trips_and_supports_two_clients() {
        let directory = tempfile::tempdir().expect("temp directory");
        let endpoint = endpoint(directory.path(), "round-trip.sock");
        let listener = bind(&endpoint).expect("bind");

        let mut first = connect(&endpoint).expect("first connect");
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
