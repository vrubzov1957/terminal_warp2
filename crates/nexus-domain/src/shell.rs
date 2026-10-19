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

    /// Path-aware variant of [`ShellFamily::from_executable_name`] that takes the basename itself.
    #[must_use]
    pub fn from_executable_path(path: &Path) -> Self {
        let Some(base) = path.file_name().and_then(|name| name.to_str()) else {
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
        let base = path.file_name()?.to_str()?;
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
