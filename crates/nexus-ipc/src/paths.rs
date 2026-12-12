//! Durable locations for the daemon record, socket/pipe, lock and log.

use nexus_domain::AppConfig;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct DaemonPaths {
    pub directory: PathBuf,
    /// Full Unix socket path, or the Windows named-pipe name.
    pub endpoint: String,
    /// Private directory that owns the local socket, when the endpoint is not overridden.
    /// `None` for a caller-supplied `--socket`.
    pub endpoint_directory: Option<PathBuf>,
    pub record: PathBuf,
    pub log: PathBuf,
    pub lock: PathBuf,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DaemonRecord {
    pub pid: u32,
    pub endpoint: String,
    pub protocol: u32,
    pub product_version: String,
    pub started_at_unix_ms: i64,
}

impl DaemonPaths {
    pub fn resolve() -> io::Result<Self> {
        let data_dir = AppConfig::data_dir().map_err(|error| {
            io::Error::other(format!("cannot resolve the Nexus data directory: {error}"))
        })?;
        Ok(Self::under(data_dir))
    }

    #[must_use]
    pub fn under(data_dir: impl AsRef<Path>) -> Self {
        let directory = data_dir.as_ref().join("daemon");
        #[cfg(unix)]
        let (endpoint, endpoint_directory) = {
            let runtime = runtime_endpoint_directory(data_dir.as_ref());
            (runtime.join("d.sock").display().to_string(), Some(runtime))
        };
        #[cfg(windows)]
        let (endpoint, endpoint_directory) = {
            // Windows 10 1803+ supports AF_UNIX sockets. Keeping the endpoint as a short path in
            // the per-user temp directory gives the daemon the same nonblocking accept, timeout,
            // clone and shutdown semantics as the Unix socket, without a hand-written Win32 FFI
            // module. The temp directory inherits the account's private ACL.
            let runtime = runtime_endpoint_directory(data_dir.as_ref());
            (runtime.join("d.sock").display().to_string(), Some(runtime))
        };
        Self {
            record: directory.join("daemon.json"),
            log: directory.join("daemon.log"),
            lock: directory.join("daemon.lock"),
            directory,
            endpoint,
            endpoint_directory,
        }
    }

    pub fn ensure_directory(&self) -> io::Result<()> {
        fs::create_dir_all(&self.directory)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.directory, fs::Permissions::from_mode(0o700))?;
        }
        if let Some(directory) = &self.endpoint_directory {
            fs::create_dir_all(directory)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(directory, fs::Permissions::from_mode(0o700))?;
            }
        }
        Ok(())
    }

    /// Remove the private socket directory after the socket itself is gone. A caller-supplied
    /// `--socket` has no managed directory and is left alone.
    pub fn remove_endpoint_directory(&self) {
        if let Some(directory) = &self.endpoint_directory {
            let _ = fs::remove_dir(directory);
        }
    }

    pub fn write_record(&self, record: &DaemonRecord) -> io::Result<()> {
        self.ensure_directory()?;
        let temporary = self.record.with_extension("json.tmp");
        let mut file = fs::File::create(&temporary)?;
        let payload = serde_json::to_vec_pretty(record)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
        file.write_all(&payload)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600))?;
        }
        // Windows `rename` refuses to replace an existing file. A crashed daemon can leave a
        // record behind; the replacement daemon must be able to overwrite it.
        #[cfg(windows)]
        if self.record.exists() {
            fs::remove_file(&self.record)?;
        }
        fs::rename(temporary, &self.record)
    }

    #[must_use]
    pub fn read_record(&self) -> Option<DaemonRecord> {
        let payload = fs::read(&self.record).ok()?;
        serde_json::from_slice(&payload).ok()
    }

    pub fn remove_record(&self) {
        let _ = fs::remove_file(&self.record);
    }
}

/// A short, private socket directory. `sockaddr_un` on macOS is limited to roughly 104 bytes,
/// while `~/Library/Application Support/dev.nexus.NexusTerminal/daemon/daemon.sock` can exceed it
/// for long user names or isolated HOMEs. Hash the data directory so concurrent isolated runs
/// never share a socket, and keep the name short enough for every supported platform.
#[cfg(any(unix, windows))]
fn runtime_endpoint_directory(data_dir: &Path) -> PathBuf {
    // FNV-1a is deterministic across processes and Rust versions, unlike a randomly seeded hasher.
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in data_dir.as_os_str().as_encoded_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    #[cfg(unix)]
    let account = nexus_process::current_uid().unwrap_or(0).to_string();
    #[cfg(windows)]
    let account = windows_user_token();
    std::env::temp_dir().join(format!("nexus-{account}-{hash:016x}"))
}

#[must_use]
pub fn product_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[must_use]
pub fn now_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        })
}

#[cfg(windows)]
fn windows_user_token() -> String {
    let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".to_owned());
    account_token(&user)
}

/// Normalize the account name for the endpoint directory. Windows user names are
/// case-insensitive, and different launch paths (Explorer, Task Scheduler, SSH) can report the
/// same account with different casing. The endpoint must not depend on that casing, or the GUI
/// and the CLI would resolve different sockets for the same data directory.
#[cfg(windows)]
fn account_token(name: &str) -> String {
    name.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::DaemonPaths;
    use std::path::Path;

    #[test]
    fn windows_endpoint_is_a_short_af_unix_path() {
        // `sockaddr_un` on Windows is limited to 108 bytes; the per-user temp directory plus the
        // hash must stay comfortably below it even for a long isolated profile.
        let long = Path::new(r"C:\Users\example\AppData\Local\Temp\nexus-visual-with-a-long-home");
        let paths = DaemonPaths::under(long);
        assert!(
            paths.endpoint.len() < 100,
            "socket path is {} bytes: {}",
            paths.endpoint.len(),
            paths.endpoint
        );
        assert!(paths.endpoint.ends_with("d.sock"));
        assert!(paths.endpoint_directory.is_some());
    }

    #[test]
    fn windows_isolated_data_dirs_get_distinct_endpoints() {
        let first = DaemonPaths::under(Path::new(r"C:\one"));
        let second = DaemonPaths::under(Path::new(r"C:\two"));
        assert_ne!(first.endpoint, second.endpoint);
    }

    #[test]
    fn windows_account_token_is_case_insensitive() {
        assert_eq!(super::account_token("User"), super::account_token("user"));
        assert_eq!(super::account_token(r"DOMAIN\User"), "domain_user");
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::DaemonPaths;
    use std::path::Path;

    #[test]
    fn unix_endpoint_is_short_enough_for_sockaddr_un() {
        // The real data directory is long enough to overflow macOS `sockaddr_un` once a long user
        // name or an isolated test HOME is added. The runtime endpoint must stay well below the
        // 104-byte macOS limit.
        let long = Path::new(
            "/tmp/nexus-visual-with-a-long-home/Library/Application Support/dev.nexus.NexusTerminal",
        );
        let paths = DaemonPaths::under(long);
        assert!(
            paths.endpoint.len() < 100,
            "socket path is {} bytes: {}",
            paths.endpoint.len(),
            paths.endpoint
        );
        assert!(paths.endpoint.ends_with("d.sock"));
        assert!(paths.endpoint_directory.is_some());
    }
}
