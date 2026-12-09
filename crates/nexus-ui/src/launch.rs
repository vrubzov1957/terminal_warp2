//! What the process was asked to open, parsed before any window exists.
//!
//! Windows gives a terminal two ways to learn "which folder the user meant":
//!
//! * an explicit path on the command line (`nexus-terminal.exe C:\src\project`, `nexus-terminal.exe .`),
//!   which is what the deferred Explorer address-bar registration will use, and what a shortcut's
//!   "Start in" plus `%V` produces today;
//! * the *inherited working directory* when the executable is started by the file manager itself —
//!   typing the executable's full path into Explorer's address bar runs it with that folder as its
//!   cwd and no arguments at all, exactly like typing `cmd` does.
//!
//! Both must add a tab, not replace the restored session set: losing the user's tabs because they
//! opened a folder from Explorer would be worse than not supporting the feature. An *ephemeral*
//! launch (the elevated instance started by "Run as administrator") is the one case that does not
//! restore anything, because a second process restoring the same tabs would duplicate every session
//! and then fight the first window over the persisted topology.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

/// Name of the Windows shell process that starts an executable when the user opens a folder.
const FILE_MANAGER: &str = "explorer.exe";

/// A request to open one additional local tab in a specific directory.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LaunchRequest {
    /// Directory the caller asked for, already validated to exist.
    pub directory: Option<PathBuf>,
    /// Start without restoring the persisted session set and without writing it back.
    pub ephemeral: bool,
}

impl LaunchRequest {
    /// Parse the command line handed to the process.
    ///
    /// `process_cwd`, `launcher` and `executable_directory` are injected so the decision is
    /// testable without spawning anything; production passes the real working directory, the
    /// parent process name and the directory this executable lives in.
    ///
    /// Unknown arguments are ignored rather than fatal: Windows shell integration hands a terminal
    /// whatever the shell or the user's shortcut put on the command line, and a terminal that
    /// refuses to start because it did not recognise an argument is a support incident.
    #[must_use]
    pub fn from_arguments(
        arguments: &[OsString],
        process_cwd: Option<&Path>,
        launcher: Option<&str>,
        executable_directory: Option<&Path>,
    ) -> Self {
        let mut request = Self::default();
        let mut explicit_directory = false;
        let mut positional: Vec<&OsString> = Vec::new();
        let mut index = 0usize;
        while let Some(argument) = arguments.get(index) {
            let text = argument.to_string_lossy();
            if text == "--elevated" || text == "--ephemeral" {
                request.ephemeral = true;
            } else if text == "--cwd" {
                if let Some(value) = arguments.get(index + 1) {
                    if let Some(directory) = usable_directory(Path::new(value), process_cwd) {
                        request.directory = Some(directory);
                        explicit_directory = true;
                    }
                    index += 1;
                }
            } else if let Some(value) = text.strip_prefix("--cwd=") {
                if let Some(directory) = usable_directory(Path::new(value), process_cwd) {
                    request.directory = Some(directory);
                    explicit_directory = true;
                }
            } else if !text.starts_with('-') {
                positional.push(argument);
            }
            index += 1;
        }

        if !explicit_directory
            && let Some(directory) = positional
                .first()
                .and_then(|value| usable_directory(Path::new(value), process_cwd))
        {
            request.directory = Some(directory);
            explicit_directory = true;
        }

        // Explorer starts the executable in the folder the user is looking at and passes no
        // arguments. That inherited cwd is the whole signal, and it is only trusted when the file
        // manager's launcher *and* a directory that can only come from a folder the user actually
        // browsed agree: `explorer.exe` also starts programs from the Start menu, from `Win+R` and
        // from shortcuts without a "Start in" folder, and those hand over `System32` or the
        // executable's own directory — which would otherwise put a stray system tab on every start.
        // A terminal or a build tool launching the app in some directory means "run here", not
        // "open a tab here", so it never counts either.
        let inherited_directory = if !explicit_directory
            && (request.ephemeral || launched_by_file_manager(launcher))
        {
            process_cwd
                .filter(|directory| meaningful_inherited_directory(directory, executable_directory))
                .and_then(validated_directory)
        } else {
            None
        };
        if let Some(directory) = inherited_directory {
            request.directory = Some(directory);
        }
        request
    }

    /// Whether this launch should add a tab rather than only restore.
    #[must_use]
    pub const fn opens_a_tab(&self) -> bool {
        self.directory.is_some()
    }
}

/// Whether the launcher is the Windows file manager (Explorer).
fn launched_by_file_manager(launcher: Option<&str>) -> bool {
    launcher.is_some_and(|name| name.eq_ignore_ascii_case(FILE_MANAGER))
}

/// Whether an inherited working directory still says "the user was looking at this folder".
///
/// Two directories are handed out by launches that mean nothing to a terminal: the system roots
/// (`%SystemRoot%`, its `System32` and `SysWOW64`) and the directory the executable itself sits in
/// (a shortcut without a "Start in" folder). Both arrive with `explorer.exe` as the parent, so the
/// launcher alone cannot separate them from a genuine folder launch.
fn meaningful_inherited_directory(directory: &Path, executable_directory: Option<&Path>) -> bool {
    let system_roots = ["SystemRoot", "windir"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    meaningful_inherited_directory_among(directory, executable_directory, &system_roots)
}

/// Pure form of [`meaningful_inherited_directory`]: reject the executable's own directory and
/// `root`, `root\System32`, `root\SysWOW64`, compare case-insensitively and ignore trailing
/// separators, because Windows path spelling is not stable across the callers that produce it.
fn meaningful_inherited_directory_among(
    directory: &Path,
    executable_directory: Option<&Path>,
    system_roots: &[PathBuf],
) -> bool {
    if executable_directory.is_some_and(|exe| same_directory(directory, exe)) {
        return false;
    }
    !system_roots.iter().any(|root| {
        same_directory(directory, root)
            || same_directory(directory, &root.join("System32"))
            || same_directory(directory, &root.join("SysWOW64"))
    })
}

/// Case-insensitive, separator-insensitive directory comparison.
///
/// Both separators are folded to `/` and trailing ones are dropped, because Windows path spelling is
/// not stable across the callers that produce it — and because this comparison is made on **every**
/// host: the system-root rule builds `root.join("System32")`, which spells the separator of the host
/// it was compiled for. Comparing without folding them made the same pair equal on Windows and
/// different on macOS, which is the one thing a "separator-insensitive" comparison must not do.
fn same_directory(left: &Path, right: &Path) -> bool {
    fn normalized(path: &Path) -> String {
        path.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .replace('\\', "/")
            .to_lowercase()
    }
    normalized(left) == normalized(right)
}

/// Resolve a possibly relative path that came from the command line. `None` means "not a
/// directory that exists", which makes the caller ignore it instead of opening a broken tab.
fn usable_directory(candidate: &Path, process_cwd: Option<&Path>) -> Option<PathBuf> {
    let candidate = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        // `.` and other relative forms are resolved against the process cwd, which is the folder
        // the user was looking at.
        process_cwd?.join(candidate)
    };
    validated_directory(&candidate)
}

/// Canonicalise an existing directory; anything else is rejected.
///
/// `std::fs::canonicalize` returns a `\\?\`-prefixed verbatim path on Windows. That spelling is
/// valid for the Win32 file APIs but wrong for everything else the directory is used for: a verbatim
/// path is handed to `CreateProcessW` as a working directory, quoted into a child's `--cwd`, and
/// shown to the user in tab headers and block metadata. The prefix is therefore removed here, where
/// the path enters the product, instead of in every consumer.
pub(crate) fn validated_directory(path: &Path) -> Option<PathBuf> {
    if !path.is_dir() {
        return None;
    }
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    Some(strip_verbatim_prefix(canonical))
}

/// Turn `\\?\C:\dir` back into `C:\dir` (and `\\?\UNC\server\share` into `\\server\share`).
fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    let Some(rest) = text.strip_prefix(r"\\?") else {
        return path;
    };
    let Some(rest) = rest.strip_prefix('\\') else {
        return path;
    };
    match rest.strip_prefix(r"UNC\") {
        Some(unc) => PathBuf::from(format!(r"\\{unc}")),
        None => PathBuf::from(rest),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    /// A real directory exactly as the **product** will see it: `validated_directory`
    /// canonicalises and then strips the Windows verbatim prefix. On macOS a temp directory under
    /// `/var` canonicalises to `/private/var`. Returning the raw canonical path here made every
    /// assertion below compare two spellings of the same folder on those hosts only.
    fn temporary_directory(label: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("nexus-launch-{label}-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("create test directory");
        strip_verbatim_prefix(
            std::fs::canonicalize(&directory).expect("canonicalise test directory"),
        )
    }

    #[test]
    fn no_arguments_and_a_shell_launcher_restore_normally() {
        let request = LaunchRequest::from_arguments(&[], None, Some("bash.exe"), None);
        assert!(!request.opens_a_tab());
        assert!(!request.ephemeral);
    }

    #[test]
    fn explorer_launch_opens_a_tab_in_the_inherited_directory() {
        // Typing the executable's path into Explorer's address bar: no arguments, cwd is the folder.
        let directory = temporary_directory("explorer");
        let request =
            LaunchRequest::from_arguments(&[], Some(&directory), Some("EXPLORER.EXE"), None);
        assert_eq!(request.directory.as_deref(), Some(directory.as_path()));
    }

    #[test]
    fn a_positional_directory_wins_and_relative_paths_resolve_against_the_cwd() {
        let directory = temporary_directory("positional");
        let request = LaunchRequest::from_arguments(
            &args(&[directory.to_str().expect("utf8")]),
            None,
            Some("explorer.exe"),
            None,
        );
        assert_eq!(request.directory.as_deref(), Some(directory.as_path()));

        let request =
            LaunchRequest::from_arguments(&args(&["."]), Some(&directory), Some("bash"), None);
        assert_eq!(request.directory.as_deref(), Some(directory.as_path()));
    }

    #[test]
    fn a_missing_directory_is_ignored_instead_of_opening_a_broken_tab() {
        let request = LaunchRequest::from_arguments(
            &args(&[r"C:\definitely\not\here"]),
            None,
            Some("explorer.exe"),
            None,
        );
        assert!(!request.opens_a_tab());
    }

    #[test]
    fn the_elevated_instance_is_ephemeral_and_uses_its_cwd() {
        let directory = temporary_directory("elevated");
        // Spawned by our own process through the UAC verb: the launcher is a terminal, so only the
        // explicit flag and the inherited cwd make this an extra tab.
        let request = LaunchRequest::from_arguments(
            &args(&["--elevated"]),
            Some(&directory),
            Some("nexus-terminal.exe"),
            None,
        );
        assert!(request.ephemeral);
        assert_eq!(request.directory.as_deref(), Some(directory.as_path()));
    }

    #[test]
    fn an_explicit_cwd_flag_is_honoured_for_a_second_window() {
        let directory = temporary_directory("cwd-flag");
        let request = LaunchRequest::from_arguments(
            &args(&["--cwd", directory.to_str().expect("utf8"), "--elevated"]),
            None,
            Some("nexus-terminal.exe"),
            None,
        );
        assert!(request.ephemeral);
        assert_eq!(request.directory.as_deref(), Some(directory.as_path()));
    }

    #[test]
    fn a_canonicalised_directory_never_keeps_the_verbatim_prefix() {
        // `canonicalize` returns `\\?\C:\…` on Windows; a verbatim path must not reach a child
        // process's cwd or a tab header.
        let directory = temporary_directory("verbatim");
        let resolved = validated_directory(&directory).expect("a real directory resolves");
        assert!(
            !resolved.to_string_lossy().starts_with(r"\\?"),
            "{resolved:?}"
        );
        // A plain (non-verbatim) child path is what the rest of the product can use.
        assert!(
            resolved
                .join("..")
                .to_string_lossy()
                .contains("nexus-launch"),
            "{resolved:?}"
        );
        assert_eq!(
            strip_verbatim_prefix(PathBuf::from(r"\\?\C:\dir")).as_path(),
            Path::new(r"C:\dir")
        );
        assert_eq!(
            strip_verbatim_prefix(PathBuf::from(r"\\?\UNC\server\share")).as_path(),
            Path::new(r"\\server\share")
        );
        assert_eq!(
            strip_verbatim_prefix(PathBuf::from(r"C:\dir")).as_path(),
            Path::new(r"C:\dir"),
            "a path that was never verbatim is returned unchanged"
        );
    }

    #[test]
    fn unknown_flags_are_ignored_rather_than_fatal() {
        let directory = temporary_directory("unknown");
        let request = LaunchRequest::from_arguments(
            &args(&["--telemetry", "--cwd", directory.to_str().expect("utf8")]),
            None,
            None,
            None,
        );
        assert_eq!(request.directory.as_deref(), Some(directory.as_path()));
    }

    #[test]
    fn a_system_folder_is_not_a_folder_the_user_browsed_to() {
        // `explorer.exe` starts Nexus from the Start menu and from `Win+R` with `%SystemRoot%\`
        // or `System32` as the inherited cwd; that must not become a stray tab.
        let system_roots = [PathBuf::from(r"C:\Windows")];
        for directory in [
            r"C:\Windows",
            r"C:\Windows\",
            r"c:\windows\system32",
            r"C:\Windows\SysWOW64",
        ] {
            assert!(
                !meaningful_inherited_directory_among(Path::new(directory), None, &system_roots),
                "{directory} must not open a tab"
            );
        }
        assert!(meaningful_inherited_directory_among(
            Path::new(r"C:\src\project"),
            None,
            &system_roots
        ));
    }

    #[test]
    fn the_executable_own_directory_is_not_a_browsed_folder() {
        // A shortcut without a "Start in" folder starts the exe in its own directory, with
        // explorer.exe as the parent — same launcher, meaningless cwd.
        let installed = Path::new(r"C:\Program Files\Nexus");
        assert!(!meaningful_inherited_directory_among(
            installed,
            Some(installed),
            &[]
        ));
        // Case and trailing separators must not change the verdict.
        assert!(!meaningful_inherited_directory_among(
            Path::new(r"c:\program files\nexus\\"),
            Some(installed),
            &[]
        ));
        assert!(meaningful_inherited_directory_among(
            Path::new(r"C:\src\project"),
            Some(installed),
            &[]
        ));
    }
}
