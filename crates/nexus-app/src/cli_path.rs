//! Publish the bundled `nexus` CLI into the user's PATH.
//!
//! Rex installs its binary as `~/.local/bin/rex`; Nexus follows the same rule. The work runs on a
//! short-lived thread so app startup never waits on the filesystem, and only an installed
//! `/Applications/...app` may rewrite the link — a debug or unpacked bundle must not point the
//! user's shell at a temporary build.

use std::path::{Path, PathBuf};

/// Start the background installer. Safe to call once per process; a failure only logs.
pub fn spawn_install() {
    let Some(executable) = std::env::current_exe().ok() else {
        return;
    };
    if !should_install(&executable) {
        return;
    }
    let Some(home) = home_directory() else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("nexus-cli-path".to_owned())
        .spawn(move || match install(&executable, &home) {
            Ok(Some(link)) => {
                tracing::info!(link = %link.display(), "published the nexus CLI in PATH");
            }
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "cannot publish the nexus CLI in PATH"),
        });
}

/// Only `/Applications/Nexus Terminal.app` (or a user copy under `~/Applications`) owns the
/// stable `~/.local/bin/nexus` link.
fn should_install(executable: &Path) -> bool {
    let normalized = executable.to_string_lossy().replace('\\', "/");
    normalized.contains("/Applications/") && normalized.contains(".app/Contents/MacOS/")
}

fn home_directory() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| !home.as_os_str().is_empty())
}

/// Install or repair `~/.local/bin/nexus -> <app>/Contents/MacOS/nexus`.
///
/// A symlink is the only file this function replaces. A real file (a package-manager install or a
/// user script) is left untouched.
#[cfg(unix)]
fn install(executable: &Path, home: &Path) -> std::io::Result<Option<PathBuf>> {
    use std::os::unix::fs::symlink;

    let Some(bin_dir) = executable.parent() else {
        return Ok(None);
    };
    let cli = bin_dir.join("nexus");
    if !cli.is_file() {
        return Ok(None);
    }
    let target_dir = home.join(".local").join("bin");
    std::fs::create_dir_all(&target_dir)?;
    let link = target_dir.join("nexus");
    match std::fs::symlink_metadata(&link) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            if std::fs::read_link(&link)? == cli {
                return Ok(Some(link));
            }
            std::fs::remove_file(&link)?;
        }
        Ok(_) => {
            tracing::warn!(
                link = %link.display(),
                "not replacing a non-symlink nexus file in PATH"
            );
            return Ok(None);
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    symlink(&cli, &link)?;
    Ok(Some(link))
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)] // Keep the signature identical to the Unix implementation.
fn install(_executable: &Path, _home: &Path) -> std::io::Result<Option<PathBuf>> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_installed_app_bundles_publish_the_cli() {
        assert!(should_install(Path::new(
            "/Applications/Nexus Terminal.app/Contents/MacOS/nexus-terminal"
        )));
        assert!(should_install(Path::new(
            "/Users/example/Applications/Nexus Terminal.app/Contents/MacOS/nexus-terminal"
        )));
        assert!(!should_install(Path::new(
            "/tmp/Nexus Debug.app/Contents/MacOS/nexus-terminal"
        )));
        assert!(!should_install(Path::new(
            "/Users/example/Dev/terminal_warp2/target/debug/nexus-terminal"
        )));
    }

    #[cfg(unix)]
    #[test]
    fn install_replaces_a_stale_symlink_but_not_a_real_file() {
        let root = tempfile::tempdir().expect("temp");
        let home = root.path().join("home");
        let macos = root
            .path()
            .join("Applications")
            .join("Nexus Terminal.app")
            .join("Contents")
            .join("MacOS");
        std::fs::create_dir_all(&macos).expect("app");
        std::fs::write(macos.join("nexus"), b"cli").expect("cli");
        let executable = macos.join("nexus-terminal");
        std::fs::write(&executable, b"gui").expect("gui");

        let link = install(&executable, &home).expect("install").expect("link");
        assert_eq!(
            std::fs::read_link(&link).expect("target"),
            macos.join("nexus")
        );

        let real = home.join(".local/bin/nexus");
        std::fs::remove_file(&real).expect("remove link");
        std::fs::write(&real, b"user file").expect("real file");
        assert!(
            install(&executable, &home)
                .expect("second install")
                .is_none()
        );
        assert_eq!(std::fs::read(&real).expect("content"), b"user file");
    }
}
