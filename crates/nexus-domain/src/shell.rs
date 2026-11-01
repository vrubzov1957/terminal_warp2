use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellFamily {
    #[default]
    Zsh,
    Bash,
    Fish,
    PowerShell,
    /// `cmd.exe`. Classic-only on Windows; never receives POSIX quoting or generated actions.
    Cmd,
    Unknown,
}

/// The concrete shell runtime behind a [`ShellFamily`], when it can be identified from the
/// executable identity alone.
///
/// This is deliberately coarse: it tells the launch policy and the diagnostics which family of
/// behaviour to expect, not the exact version. The exact version is resolved at spawn time by the
/// platform resolver (for example running `pwsh --version`) and recorded separately.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellRuntime {
    /// PowerShell 7+ (`pwsh`).
    PowerShellCore,
    /// Windows PowerShell 5.1 (`powershell.exe`).
    WindowsPowerShell51,
    /// `cmd.exe`.
    Cmd,
    /// A POSIX shell (zsh/bash/fish) or an unidentified Windows executable.
    Other,
}

impl ShellFamily {
    /// Classify an executable identity (a basename, a file name, or a full path) into a shell
    /// family.
    ///
    /// Windows identity rules (handbook §5.2): match the **basename** ASCII case-insensitively and
    /// ignore one optional `.exe` suffix. The real path is never rewritten — this only decides the
    /// family. Unknown executables stay [`ShellFamily::Unknown`] and must never receive POSIX
    /// quoting or generated POSIX actions.
    #[must_use]
    pub fn from_executable_name(name: &str) -> Self {
        Self::from_executable_path(Path::new(name))
    }

    /// Path-aware variant of [`ShellFamily::from_executable_name`] that takes the full path.
    ///
    /// The basename is decided by [`executable_basename`], which accepts **both** separators on every
    /// host: `Path::file_name` splits only on the host's own separator, so a Windows path classified
    /// on a Unix host would look like one long file name and its shell would be reported `Unknown`.
    #[must_use]
    pub fn from_executable_path(path: &Path) -> Self {
        let Some(base) = executable_basename(path) else {
            return Self::Unknown;
        };
        let base = strip_exe_suffix(base);
        // ASCII case-insensitive comparison: `PWSH.EXE`, `Pwsh.exe` and `pwsh` are one identity.
        if base.eq_ignore_ascii_case("zsh") {
            Self::Zsh
        } else if base.eq_ignore_ascii_case("bash") {
            Self::Bash
        } else if base.eq_ignore_ascii_case("fish") {
            Self::Fish
        } else if base.eq_ignore_ascii_case("pwsh") || base.eq_ignore_ascii_case("powershell") {
            Self::PowerShell
        } else if base.eq_ignore_ascii_case("cmd") {
            Self::Cmd
        } else {
            Self::Unknown
        }
    }

    /// Runtime implied by the executable identity (`pwsh` vs `powershell` vs `cmd`).
    ///
    /// Returns `None` for zsh/bash/fish and unknown names where identity alone does not choose a
    /// runtime; use [`ShellRuntime::Other`] there.
    #[must_use]
    pub fn runtime_from_executable_path(path: &Path) -> Option<ShellRuntime> {
        let base = executable_basename(path)?;
        let base = strip_exe_suffix(base);
        if base.eq_ignore_ascii_case("pwsh") {
            Some(ShellRuntime::PowerShellCore)
        } else if base.eq_ignore_ascii_case("powershell") {
            Some(ShellRuntime::WindowsPowerShell51)
        } else if base.eq_ignore_ascii_case("cmd") {
            Some(ShellRuntime::Cmd)
        } else {
            None
        }
    }

    /// True for the POSIX shells whose integration/bootstrap is implemented (zsh, bash, fish).
    #[must_use]
    pub const fn is_posix(self) -> bool {
        matches!(self, Self::Zsh | Self::Bash | Self::Fish)
    }

    /// True for the Windows shells this iteration can execute.
    #[must_use]
    pub const fn is_windows(self) -> bool {
        matches!(self, Self::PowerShell | Self::Cmd)
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Zsh => "zsh",
            Self::Bash => "bash",
            Self::Fish => "fish",
            Self::PowerShell => "powershell",
            Self::Cmd => "cmd",
            Self::Unknown => "unknown",
        }
    }
}

impl ShellRuntime {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PowerShellCore => "powershell_core",
            Self::WindowsPowerShell51 => "windows_powershell_51",
            Self::Cmd => "cmd",
            Self::Other => "other",
        }
    }
}

/// The last segment of `path`, splitting on **both** `/` and `\` on every host.
///
/// An executable's identity is its basename, and a basename is whatever follows the last separator —
/// not whatever the host's `Path` implementation happens to consider one. Using `Path::file_name`
/// here made the same configuration classify differently on two machines: a Windows shell path on
/// macOS has no `/`, so `file_name()` returned the whole string and `pwsh.exe` became `Unknown`.
/// `nexus-domain` is also compiled for the Windows resolver on every host, so the answer must not
/// depend on where the crate was built.
fn executable_basename(path: &Path) -> Option<&str> {
    let raw = path.to_str()?;
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    (!base.is_empty()).then_some(base)
}

/// Strip exactly one optional trailing `.exe` (ASCII case-insensitive). Never touches the path
/// beyond the basename decision; the real `PathBuf` a caller spawns is unchanged.
fn strip_exe_suffix(name: &str) -> &str {
    if name.len() > 4 && name[name.len() - 4..].eq_ignore_ascii_case(".exe") {
        &name[..name.len() - 4]
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posix_shell_names_are_unchanged() {
        assert_eq!(ShellFamily::from_executable_name("zsh"), ShellFamily::Zsh);
        assert_eq!(ShellFamily::from_executable_name("bash"), ShellFamily::Bash);
        assert_eq!(ShellFamily::from_executable_name("fish"), ShellFamily::Fish);
        assert_eq!(
            ShellFamily::from_executable_name("dash"),
            ShellFamily::Unknown
        );
    }

    #[test]
    fn windows_identity_is_case_insensitive_and_extension_aware() {
        for name in ["pwsh", "pwsh.exe", "PWSH.EXE", "Pwsh.Exe"] {
            assert_eq!(
                ShellFamily::from_executable_name(name),
                ShellFamily::PowerShell,
                "{name}"
            );
            assert_eq!(
                ShellFamily::runtime_from_executable_path(Path::new(name)),
                Some(ShellRuntime::PowerShellCore),
                "{name}"
            );
        }
        for name in ["powershell", "powershell.exe", "PowerShell.EXE"] {
            assert_eq!(
                ShellFamily::from_executable_name(name),
                ShellFamily::PowerShell,
                "{name}"
            );
            assert_eq!(
                ShellFamily::runtime_from_executable_path(Path::new(name)),
                Some(ShellRuntime::WindowsPowerShell51),
                "{name}"
            );
        }
        for name in ["cmd", "cmd.exe", "CMD.EXE"] {
            assert_eq!(
                ShellFamily::from_executable_name(name),
                ShellFamily::Cmd,
                "{name}"
            );
            assert_eq!(
                ShellFamily::runtime_from_executable_path(Path::new(name)),
                Some(ShellRuntime::Cmd),
                "{name}"
            );
        }
    }

    #[test]
    fn full_paths_use_the_basename_only() {
        assert_eq!(
            ShellFamily::from_executable_path(Path::new(r"C:\Program Files\PowerShell\7\pwsh.exe")),
            ShellFamily::PowerShell
        );
        assert_eq!(
            ShellFamily::from_executable_path(Path::new(r"C:\Windows\System32\cmd.exe")),
            ShellFamily::Cmd
        );
        // The runtime half asks the same question and must give the same answer, because
        // `nexus-session` derives `ShellRuntime` beside the family for every launch.
        assert_eq!(
            ShellFamily::runtime_from_executable_path(Path::new(
                r"C:\Program Files\PowerShell\7\pwsh.exe"
            )),
            Some(ShellRuntime::PowerShellCore)
        );
    }

    /// The identity must not depend on the host's separator, because this crate is compiled for a
    /// Windows resolver on every platform. Both spellings of the same executable agree here.
    #[test]
    fn a_path_is_split_on_either_separator_on_every_host() {
        for path in [
            Path::new("/usr/local/bin/zsh"),
            Path::new(r"C:\Program Files\Git\bin\bash.exe"),
            Path::new("C:/Program Files/Git/bin/bash.exe"),
            Path::new(r"C:\\Windows\\System32\\cmd.exe"),
            Path::new(r"\\server\share\bin\fish"),
        ] {
            let family = ShellFamily::from_executable_path(path);
            assert!(
                matches!(
                    family,
                    ShellFamily::Zsh | ShellFamily::Bash | ShellFamily::Fish | ShellFamily::Cmd
                ),
                "{path:?} classified as {family:?}"
            );
        }
        // A trailing separator names no executable: the last segment is empty, not the parent's name.
        assert_eq!(
            ShellFamily::from_executable_path(Path::new("/usr/local/bin/")),
            ShellFamily::Unknown
        );
        assert_eq!(
            ShellFamily::from_executable_path(Path::new(r"C:\Windows\System32\")),
            ShellFamily::Unknown
        );
    }

    #[test]
    fn unknown_and_partial_names_stay_unknown() {
        assert_eq!(
            ShellFamily::from_executable_name("pwshx"),
            ShellFamily::Unknown
        );
        assert_eq!(ShellFamily::from_executable_name(""), ShellFamily::Unknown);
        assert_eq!(
            ShellFamily::from_executable_name("pws"),
            ShellFamily::Unknown
        );
    }

    #[test]
    fn family_flags_are_consistent() {
        assert!(ShellFamily::Zsh.is_posix());
        assert!(ShellFamily::Bash.is_posix());
        assert!(!ShellFamily::PowerShell.is_posix());
        assert!(ShellFamily::PowerShell.is_windows());
        assert!(ShellFamily::Cmd.is_windows());
        assert!(!ShellFamily::Unknown.is_windows());
    }
}
