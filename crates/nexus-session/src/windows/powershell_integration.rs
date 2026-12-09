//! Generated PowerShell bootstrap directory and its launch arguments.
//!
//! A Windows PowerShell session gets shell integration the same way a POSIX one does: the shell is
//! started against a generated file instead of the user's own startup files, and that file installs
//! the paired OSC 633/133 markers the projection engine needs to build blocks. The user's profile
//! is left alone — the integration is dot-sourced *after* it, so a customised prompt keeps working
//! and the integration disappears with the process.
//!
//! The script is passed as `-EncodedCommand` (base64 of the UTF-16LE payload) rather than
//! `-Command`: the temporary path may contain spaces, quotes or a non-ASCII user name, and an
//! encoded command has no command-line quoting to get wrong. `-NoExit` keeps the dot-sourced
//! session interactive instead of exiting after the startup command.
//!
//! The directory is a *lease*, exactly like the POSIX bootstrap (see ADR 0027): it lives under the
//! OS temporary directory, which the platform may purge, so every spawn re-validates the cached
//! entry and rebuilds it instead of handing a shell a dead path.

use base64::Engine as _;
use std::{
    ffi::OsString,
    fs, io,
    path::Path,
    sync::{Arc, Mutex},
};
use tempfile::TempDir;

/// The integration script, compiled into the binary so a packaged build needs no extra files.
const INTEGRATION: &str =
    include_str!("../../../../assets/shell-integration/nexus-powershell-integration.ps1");
const INTEGRATION_FILE: &str = "nexus-powershell-integration.ps1";
/// Every file this bootstrap promises the shell.
const BOOTSTRAP_FILES: &[&str] = &[INTEGRATION_FILE];

static POWERSHELL_BOOTSTRAP: Mutex<Option<Arc<TempDir>>> = Mutex::new(None);

/// A ready-to-append PowerShell integration launch: the extra arguments and the directory lease
/// that must outlive the spawn.
#[derive(Clone, Debug)]
pub(crate) struct PreparedIntegration {
    /// Arguments appended to the resolved shell arguments (`-NoExit`, `-EncodedCommand`, payload).
    pub args: Vec<OsString>,
    /// Keeps the generated directory alive for as long as the session needs it.
    pub guard: Arc<TempDir>,
}

/// Materialise (or reuse) the integration directory and build the launch arguments.
pub(crate) fn prepare() -> io::Result<PreparedIntegration> {
    let guard = cached_bootstrap()?;
    let script = guard.path().join(INTEGRATION_FILE);
    // PowerShell accepts both `/` and `\` in paths, and the dot-source form is quote-safe because
    // the whole command travels base64-encoded.
    let command = format!(". '{}'", script.display());
    Ok(PreparedIntegration {
        args: vec![
            OsString::from("-NoExit"),
            OsString::from("-EncodedCommand"),
            OsString::from(encode_command(&command)),
        ],
        guard,
    })
}

/// `-EncodedCommand` payload: the command text as UTF-16LE, base64 encoded.
fn encode_command(command: &str) -> String {
    let mut utf16 = Vec::with_capacity(command.len() * 2);
    for unit in command.encode_utf16() {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    base64::engine::general_purpose::STANDARD.encode(utf16)
}

/// Return the shared integration directory, reusing it only while it is still usable.
fn cached_bootstrap() -> io::Result<Arc<TempDir>> {
    cached_bootstrap_in(&POWERSHELL_BOOTSTRAP)
}

fn cached_bootstrap_in(cache: &Mutex<Option<Arc<TempDir>>>) -> io::Result<Arc<TempDir>> {
    let mut slot = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(existing) = slot.as_ref()
        && directory_is_intact(existing.path())
    {
        return Ok(Arc::clone(existing));
    }
    if let Some(unusable) = slot.as_ref() {
        tracing::warn!(
            path = %unusable.path().display(),
            "shared PowerShell integration directory is no longer usable; rebuilding it so new terminals can still load the shell integration"
        );
    }
    let created = Arc::new(tempfile::Builder::new().prefix("nexus-pwsh-").tempdir()?);
    initialize(created.path())?;
    let previous = slot.replace(Arc::clone(&created));
    drop(slot);
    drop(previous);
    Ok(created)
}

fn initialize(directory: &Path) -> io::Result<()> {
    fs::write(directory.join(INTEGRATION_FILE), INTEGRATION)
}

/// A purge may remove the directory or only its contents, so both shapes must be caught.
fn directory_is_intact(directory: &Path) -> bool {
    directory.is_dir()
        && BOOTSTRAP_FILES.iter().all(|name| {
            fs::metadata(directory.join(name))
                .is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoded_command_is_utf16le_base64() {
        // `powershell -EncodedCommand` decodes base64 to UTF-16LE bytes; anything else produces a
        // garbage command line on the far side.
        let encoded = encode_command(". 'C:\\Temp\\x.ps1'");
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .expect("valid base64");
        let (pairs, remainder) = decoded.as_chunks::<2>();
        assert!(remainder.is_empty(), "UTF-16LE payload has an odd byte");
        let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        assert_eq!(
            String::from_utf16(&units).expect("utf16"),
            ". 'C:\\Temp\\x.ps1'"
        );
    }

    #[test]
    fn prepared_integration_dot_sources_the_generated_script() {
        let prepared = prepare().expect("prepare PowerShell integration");
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(prepared.args[2].to_string_lossy().as_bytes())
            .expect("valid base64 payload");
        let (pairs, remainder) = decoded.as_chunks::<2>();
        assert!(remainder.is_empty(), "UTF-16LE payload has an odd byte");
        let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        let command = String::from_utf16(&units).expect("utf16");
        assert!(command.starts_with(". '"));
        assert!(command.contains(INTEGRATION_FILE));
        assert!(prepared.guard.path().join(INTEGRATION_FILE).is_file());
        assert_eq!(prepared.args[0], OsString::from("-NoExit"));
        assert_eq!(prepared.args[1], OsString::from("-EncodedCommand"));
    }

    #[test]
    fn intact_directory_is_reused_between_sessions() {
        // An owned cache keeps this test independent of the process-wide one (and of the tests
        // that deliberately purge a directory while running in parallel).
        let cache = Mutex::new(None);
        let first = cached_bootstrap_in(&cache).expect("first preparation");
        let second = cached_bootstrap_in(&cache).expect("second preparation");
        assert!(Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn purged_directory_is_rebuilt_instead_of_reused() {
        let cache = Mutex::new(None);
        let first = cached_bootstrap_in(&cache).expect("first preparation");
        let first_path = first.path().to_path_buf();
        // Exactly what an OS temporary-directory purge does.
        fs::remove_dir_all(&first_path).expect("purge integration directory");
        let rebuilt = cached_bootstrap_in(&cache).expect("rebuilt preparation");
        assert_ne!(rebuilt.path(), first_path);
        assert!(rebuilt.path().join(INTEGRATION_FILE).is_file());
    }

    #[test]
    fn truncated_integration_script_is_not_treated_as_intact() {
        let directory = tempfile::tempdir().expect("directory");
        initialize(directory.path()).expect("initialize");
        assert!(directory_is_intact(directory.path()));
        fs::write(directory.path().join(INTEGRATION_FILE), b"").expect("truncate");
        assert!(!directory_is_intact(directory.path()));
    }
}
