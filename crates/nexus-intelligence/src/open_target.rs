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

/// Opens `file` as part of a Zed project rooted at `project_root`.
///
/// Zed's CLI accepts space-separated paths and resolves the outermost directory as the
/// workspace root, so passing both the repository root and the changed file opens the project
/// with that file active. Returns `Err` when Zed is not installed (or the paths are not a
/// project folder plus a file) so callers can fall back to the default application. The check
/// is just a few `is_file` probes (known Zed CLI locations and `PATH`), no subprocess probe.
pub fn open_local_target_in_zed_project(project_root: &Path, file: &Path) -> Result<(), String> {
    let project_root = canonical_local_target(project_root)?;
    let file = canonical_local_target(file)?;
    if !project_root.is_dir() || file.is_dir() {
        return Err("Zed project opening needs a project folder and a file".to_owned());
    }
    let zed = resolve_zed_cli().ok_or_else(|| "Zed is not installed".to_owned())?;
    spawn_detached(&zed, zed_project_args(&project_root, &file))
}

fn zed_project_args(project_root: &Path, file: &Path) -> [OsString; 2] {
    [
        project_root.as_os_str().to_owned(),
        file.as_os_str().to_owned(),
    ]
}

pub fn reveal_local_target(path: &Path) -> Result<(), String> {
    let path = canonical_local_target(path)?;
    if path.is_file() {
        #[cfg(target_os = "macos")]
        {
            return spawn_detached(
                Path::new("/usr/bin/open"),
                [OsString::from("-R"), path.into_os_string()],
            );
        }
        #[cfg(target_os = "windows")]
        {
            return spawn_detached(
                Path::new("explorer"),
                [OsString::from("/select,"), path.into_os_string()],
            );
        }
        #[cfg(target_os = "linux")]
        {
            if let Some(parent) = path.parent() {
                return spawn_detached(Path::new("xdg-open"), [parent.as_os_str().to_owned()]);
            }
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
    if let Some(explicit) = std::env::var_os("NEXUS_EDITOR") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
    }
    resolve_known_or_path_editor(kind)
}

/// Resolve the Zed CLI for project opening. An arbitrary `NEXUS_EDITOR` override is only
/// accepted when it looks like Zed, because this path passes Zed's project+file arguments and
/// must not hand them to a different editor.
fn resolve_zed_cli() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("NEXUS_EDITOR") {
        let path = PathBuf::from(explicit);
        if path.is_file() && is_zed_editor_path(&path) {
            return Some(path);
        }
    }
    resolve_known_or_path_editor(EditorKind::Zed)
}

fn is_zed_editor_path(path: &Path) -> bool {
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.to_ascii_lowercase().contains("zed"))
    {
        return true;
    }
    path.components().any(|component| {
        component.as_os_str().to_str().is_some_and(|part| {
            let part = part.to_ascii_lowercase();
            part == "zed" || part == "zed.app"
        })
    })
}

fn resolve_known_or_path_editor(kind: EditorKind) -> Option<PathBuf> {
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
    fn zed_project_opening_rejects_missing_or_invalid_targets_before_launch() {
        let temp = tempfile::tempdir().expect("tempdir");
        let file = temp.path().join("file.rs");
        std::fs::write(&file, "fn main() {}\n").expect("write file");
        let missing = temp.path().join("missing.rs");
        assert!(open_local_target_in_zed_project(temp.path(), &missing).is_err());
        assert!(open_local_target_in_zed_project(&missing, &file).is_err());
        assert!(open_local_target_in_zed_project(&file, &file).is_err());
    }

    #[test]
    fn zed_project_arguments_pass_the_root_first_and_the_file_second() {
        let root = Path::new("/repo");
        let file = Path::new("/repo/src/lib.rs");
        let args = zed_project_args(root, file);
        assert_eq!(
            args,
            [OsString::from("/repo"), OsString::from("/repo/src/lib.rs")]
        );
    }

    #[test]
    fn only_zed_like_editor_names_are_accepted_for_project_opening() {
        assert!(is_zed_editor_path(Path::new("/opt/zed/bin/zed")));
        assert!(is_zed_editor_path(Path::new(
            "/Applications/Zed.app/Contents/MacOS/cli"
        )));
        assert!(!is_zed_editor_path(Path::new("/usr/local/bin/code")));
    }

    #[test]
    fn system_open_rejects_missing_target_before_launch() {
        let result = open_local_target_with_system_checked(Path::new(
            "/definitely/not/a/nexus-system-target",
        ));
        assert!(result.is_err());
    }
}
