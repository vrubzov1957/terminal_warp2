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
        UnixStream::connect(Path::new(endpoint))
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
