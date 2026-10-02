use std::path::Path;
use tempfile::TempDir;

/// Keep pathname Unix-domain sockets comfortably below the traditional
/// `sockaddr_un.sun_path` limit used by macOS/BSD and Linux implementations.
/// The runtime directory and socket filename together must fit this budget.
#[cfg(unix)]
const SAFE_UNIX_SOCKET_PATH_BYTES: usize = 96;

#[cfg(unix)]
pub(crate) fn private_tempdir(prefix: &str) -> anyhow::Result<TempDir> {
    use std::{fs, os::unix::fs::PermissionsExt};

    // `$TMPDIR` on macOS is commonly rooted below `/var/folders/...` and can
    // already consume most of `sun_path`. A short directory below `/tmp`
    // is intentional for OpenSSH control and askpass sockets.
    let directory = tempfile::Builder::new().prefix(prefix).tempdir_in("/tmp")?;
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700))?;
    Ok(directory)
}

#[cfg(not(unix))]
pub(crate) fn private_tempdir(prefix: &str) -> anyhow::Result<TempDir> {
    Ok(tempfile::Builder::new().prefix(prefix).tempdir()?)
}

#[cfg(unix)]
pub(crate) fn validate_unix_socket_path(path: &Path) -> anyhow::Result<()> {
    use std::os::unix::ffi::OsStrExt;

    let length = path.as_os_str().as_bytes().len();
    if length > SAFE_UNIX_SOCKET_PATH_BYTES {
        anyhow::bail!(
            "Unix socket path is too long ({length} bytes, safe limit {SAFE_UNIX_SOCKET_PATH_BYTES}): {}",
            path.display()
        );
    }
    Ok(())
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)] // Windows stub: no Unix-domain socket path limit applies.
pub(crate) fn validate_unix_socket_path(path: &Path) -> anyhow::Result<()> {
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_runtime_directory_is_short() {
        let directory = private_tempdir("nxs-").expect("private tempdir");
        let socket = directory.path().join("0123456789abcdef.sock");
        validate_unix_socket_path(&socket).expect("short socket path");
    }

    #[cfg(unix)]
    #[test]
    fn private_runtime_socket_can_be_bound() {
        use std::os::unix::net::UnixListener;

        let directory = private_tempdir("nxs-").expect("private tempdir");
        let socket = directory.path().join("control.sock");
        validate_unix_socket_path(&socket).expect("short socket path");
        let listener = UnixListener::bind(&socket).expect("bind Unix socket");
        drop(listener);
    }
}
