//! Transport adapters with one API on every platform.
//!
//! macOS/Linux use a Unix domain socket. Windows will use a named pipe with the creating account's
//! default ACL; the module is compile-gated so the rest of the daemon never contains transport
//! `cfg` branches. The Windows body currently reports `Unsupported`, which makes the GUI fall back
//! to in-process sessions instead of failing to launch.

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
    use std::fs::File;
    use std::path::Path;

    pub type LocalStream = File;

    #[derive(Debug)]
    pub struct LocalListener {
        endpoint: String,
    }

    pub fn bind(_endpoint: &str) -> io::Result<LocalListener> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the Windows named-pipe listener is not enabled in this build",
        ))
    }

    pub fn connect(_endpoint: &str) -> io::Result<LocalStream> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the Windows named-pipe client is not enabled in this build",
        ))
    }

    pub fn accept(_listener: &LocalListener) -> io::Result<(LocalStream, Option<u32>)> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the Windows named-pipe listener is not enabled in this build",
        ))
    }

    pub fn try_clone(stream: &LocalStream) -> io::Result<LocalStream> {
        stream.try_clone()
    }

    pub fn shutdown_stream(_stream: &LocalStream) -> io::Result<()> {
        Ok(())
    }

    #[must_use]
    pub fn peer_uid(_stream: &LocalStream) -> Option<u32> {
        None
    }

    pub fn remove_endpoint(_endpoint: &str) {}

    pub fn set_read_timeout(
        _stream: &LocalStream,
        _timeout: Option<std::time::Duration>,
    ) -> io::Result<()> {
        Ok(())
    }

    pub fn set_write_timeout(
        _stream: &LocalStream,
        _timeout: Option<std::time::Duration>,
    ) -> io::Result<()> {
        Ok(())
    }

    impl LocalListener {
        #[must_use]
        pub fn endpoint(&self) -> &Path {
            Path::new(&self.endpoint)
        }

        pub fn set_nonblocking(&self, _nonblocking: bool) -> io::Result<()> {
            Ok(())
        }

        pub fn accept(&self) -> io::Result<(LocalStream, Option<u32>)> {
            accept(self)
        }
    }
}
