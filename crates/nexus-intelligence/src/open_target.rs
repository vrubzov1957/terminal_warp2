//! Platform-aware local target activation.
//!
//! GUI applications on macOS often inherit a restricted `PATH`, so relying on
//! `zed`/`code` by name makes search results appear inert. This adapter checks
//! well-known CLI locations first and always falls back to the platform opener.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use wait_timeout::ChildExt;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TargetLocation {
    pub line: Option<u32>,
    pub column: Option<u32>,
}

pub fn open_local_target(path: &Path, location: TargetLocation) -> Result<(), String> {
    let path = canonical_local_target(path)?;
    if path.is_dir() {
        return open_with_platform(&path);
    }

    if let Some(line) = location.line {
        let column = location.column.unwrap_or(1);
        if let Some(editor) = resolve_editor(EditorKind::Zed) {
            let target = format!("{}:{line}:{column}", path.display());
            if spawn_detached(&editor, [OsString::from(target)]).is_ok() {
                return Ok(());
            }
        }
        if let Some(editor) = resolve_editor(EditorKind::Code) {
            let target = format!("{}:{line}:{column}", path.display());
            if spawn_detached(&editor, [OsString::from("--goto"), OsString::from(target)]).is_ok() {
                return Ok(());
            }
        }
    }

    open_with_platform(&path)
}

/// Opens a file or directory with the operating system's associated application.
///
/// Workspace Search and Quick Open intentionally use this path instead of an
/// editor-specific CLI. The selected result therefore behaves like a Finder
/// activation on macOS and does not depend on GUI-process `PATH` contents.
pub fn open_local_target_with_system(path: &Path) -> Result<(), String> {
    let path = canonical_local_target(path)?;
    open_with_platform(&path)
}

/// Checked variant of [`open_local_target_with_system`] for worker-thread use.
pub fn open_local_target_with_system_checked(path: &Path) -> Result<(), String> {
    let path = canonical_local_target(path)?;
    open_with_platform_checked(&path)
}

/// Opens a local target and detects launcher failures that happen immediately.
///
/// A successful `spawn()` alone is not sufficient: editor CLIs can start and then
/// exit non-zero before opening anything. A launcher that remains alive after the
/// short verification window is treated as accepted and is never terminated by
/// Nexus.
pub fn open_local_target_checked(path: &Path, location: TargetLocation) -> Result<(), String> {
    let path = canonical_local_target(path)?;
    if path.is_dir() {
        return open_with_platform_checked(&path);
    }

    if let Some(line) = location.line {
        let column = location.column.unwrap_or(1);
        if let Some(editor) = resolve_editor(EditorKind::Zed) {
            let target = format!("{}:{line}:{column}", path.display());
            if spawn_checked(&editor, [OsString::from(target)]).is_ok() {
                return Ok(());
            }
        }
        if let Some(editor) = resolve_editor(EditorKind::Code) {
            let target = format!("{}:{line}:{column}", path.display());
            if spawn_checked(&editor, [OsString::from("--goto"), OsString::from(target)]).is_ok() {
                return Ok(());
            }
        }
    }

    open_with_platform_checked(&path)
}

pub fn reveal_local_target(path: &Path) -> Result<(), String> {
    let path = canonical_local_target(path)?;
    #[cfg(target_os = "macos")]
    {
        if path.is_file() {
            return spawn_detached(
                Path::new("/usr/bin/open"),
                [OsString::from("-R"), path.into_os_string()],
            );
        }
    }
    open_with_platform(&path)
}

#[derive(Clone, Copy, Debug)]
enum EditorKind {
    Zed,
    Code,
}

fn resolve_editor(kind: EditorKind) -> Option<PathBuf> {
    let (name, known): (&str, &[&str]) = match kind {
        EditorKind::Zed => (
            "zed",
            &[
                "/Applications/Zed.app/Contents/MacOS/cli",
                "/opt/homebrew/bin/zed",
                "/usr/local/bin/zed",
            ],
        ),
        EditorKind::Code => (
            "code",
            &[
                "/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code",
                "/opt/homebrew/bin/code",
                "/usr/local/bin/code",
            ],
        ),
    };

    if let Some(explicit) = std::env::var_os("NEXUS_EDITOR") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
    }
    for candidate in known {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    resolve_in_path(name)
}

fn resolve_in_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|directory| directory.join(name))
            .find(|candidate| candidate.is_file())
    })
}

fn canonical_local_target(path: &Path) -> Result<PathBuf, String> {
    path.canonicalize().map_err(|error| {
        format!(
            "Target does not exist or is inaccessible ({}): {error}",
            path.display()
        )
    })
}

fn open_with_platform(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        return spawn_detached(Path::new("/usr/bin/open"), [path.as_os_str().to_owned()]);
    }
    #[cfg(target_os = "linux")]
    {
        return spawn_detached(Path::new("xdg-open"), [path.as_os_str().to_owned()]);
    }
    #[cfg(target_os = "windows")]
    {
        return spawn_detached(
            Path::new("cmd"),
            [
                OsString::from("/C"),
                OsString::from("start"),
                OsString::new(),
                path.as_os_str().to_owned(),
            ],
        );
    }
    #[allow(unreachable_code)]
    Err(format!(
        "Opening local targets is unsupported on this platform: {}",
        path.display()
    ))
}

fn open_with_platform_checked(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        return spawn_checked(Path::new("/usr/bin/open"), [path.as_os_str().to_owned()]);
    }
    #[cfg(target_os = "linux")]
    {
        return spawn_checked(Path::new("xdg-open"), [path.as_os_str().to_owned()]);
    }
    #[cfg(target_os = "windows")]
    {
        return spawn_checked(
            Path::new("cmd"),
            [
                OsString::from("/C"),
                OsString::from("start"),
                OsString::new(),
                path.as_os_str().to_owned(),
            ],
        );
    }
    #[allow(unreachable_code)]
    Err(format!(
        "Opening local targets is unsupported on this platform: {}",
        path.display()
    ))
}

fn spawn_detached<I>(program: &Path, args: I) -> Result<(), String>
where
    I: IntoIterator<Item = OsString>,
{
    nexus_process::silent_command(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not launch {}: {error}", program.display()))
}

fn spawn_checked<I>(program: &Path, args: I) -> Result<(), String>
where
    I: IntoIterator<Item = OsString>,
{
    // The probe may open an editor or a browser: keep it out of a console window on Windows so an
    // "open this path" action never flashes an empty terminal.
    let mut child = nexus_process::silent_command(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not launch {}: {error}", program.display()))?;
    match child
        .wait_timeout(Duration::from_millis(750))
        .map_err(|error| format!("Could not verify {}: {error}", program.display()))?
    {
        Some(status) if status.success() => Ok(()),
        Some(status) => Err(format!(
            "{} exited before opening the target ({status})",
            program.display()
        )),
        // Some editor launchers intentionally stay attached to the GUI process.
        // Remaining alive is therefore an accepted launch, not an error. Dropping
        // `Child` does not terminate the process.
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_target_is_rejected_before_launch() {
        let result = open_local_target(
            Path::new("/definitely/not/a/nexus-target"),
            TargetLocation::default(),
        );
        assert!(result.is_err());
    }

    #[test]
    fn checked_open_rejects_missing_target_before_launch() {
        let result = open_local_target_checked(
            Path::new("/definitely/not/a/nexus-target"),
            TargetLocation::default(),
        );
        assert!(result.is_err());
    }

    #[test]
    fn system_open_rejects_missing_target_before_launch() {
        let result = open_local_target_with_system_checked(Path::new(
            "/definitely/not/a/nexus-system-target",
        ));
        assert!(result.is_err());
    }
}
