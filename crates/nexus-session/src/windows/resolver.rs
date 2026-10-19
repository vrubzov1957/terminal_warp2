//! Deterministic Windows shell resolution (handbook §5–§6).
//!
//! The resolver is the single source of truth for a local Windows shell launch: it decides the
//! absolute executable, the shell family/runtime, the default arguments, the working directory and
//! the integration policy. The UI never re-derives any of this.

use nexus_domain::{ShellConfig, ShellFamily, ShellRuntime};
use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};
use thiserror::Error;

/// What shell integration, if any, may be attempted for this launch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum IntegrationPolicy {
    /// Integration is configured off, or custom arguments make it unsafe to inject hooks.
    Disabled,
    /// PowerShell is started against a generated bootstrap that dot-sources the Nexus integration
    /// script, so the pane gets the paired OSC 633/133 markers it needs for native blocks.
    PowerShellManaged,
    /// Launch Classic and expose the raw terminal (`cmd.exe`, and any shell without a verified
    /// integration script).
    ClassicOnly,
}

/// The one immutable result of resolving a local Windows shell.
#[derive(Clone, Debug)]
pub(crate) struct ResolvedShell {
    pub executable: PathBuf,
    pub family: ShellFamily,
    pub runtime: ShellRuntime,
    pub args: Vec<OsString>,
    pub cwd: PathBuf,
    pub integration_policy: IntegrationPolicy,
}

#[derive(Debug, Error)]
pub(crate) enum ResolveError {
    #[error(
        "configured shell '{configured}' could not be resolved ({reason}); Nexus will not silently launch a different shell"
    )]
    ExplicitShellUnresolved { configured: String, reason: String },
    #[error(
        "no supported Windows shell was found (looked for PowerShell 7 'pwsh.exe', Windows PowerShell 5.1 and cmd.exe): {reason}"
    )]
    ShellNotFound { reason: String },
    #[error("initial working directory '{path}' does not exist or is not a directory")]
    CwdInvalid { path: PathBuf },
}

/// Resolve a local Windows shell.
///
/// `workspace_cwd` is the workspace directory when the session belongs to a project workspace; it
/// participates in the cwd precedence below an explicitly configured `shell.initial_cwd`.
pub(crate) fn resolve(
    config: &ShellConfig,
    workspace_cwd: Option<&Path>,
) -> Result<ResolvedShell, ResolveError> {
    let executable = match config.executable.as_deref() {
        Some(configured) => resolve_configured(configured)?,
        None => discover_default_shell()?,
    };
    let family = ShellFamily::from_executable_path(&executable);
    let runtime =
        ShellFamily::runtime_from_executable_path(&executable).unwrap_or(ShellRuntime::Other);

    // Any non-empty custom argument list disables enhanced integration and is preserved verbatim;
    // Nexus never rewrites user arguments (handbook §6.3).
    let args = if config.args.is_empty() {
        default_args(runtime)
    } else {
        config.args.iter().map(OsString::from).collect()
    };
    // PowerShell is the only Windows shell with a verified integration script. `cmd.exe` has no
    // prompt hook to attach to and stays Classic, which is why the fallback path still exists.
    let integration_policy = if !config.integration_enabled || !config.args.is_empty() {
        IntegrationPolicy::Disabled
    } else if matches!(
        runtime,
        ShellRuntime::PowerShellCore | ShellRuntime::WindowsPowerShell51
    ) {
        IntegrationPolicy::PowerShellManaged
    } else {
        IntegrationPolicy::ClassicOnly
    };

    let cwd = resolve_cwd(config, workspace_cwd)?;

    Ok(ResolvedShell {
        executable,
        family,
        runtime,
        args,
        cwd,
        integration_policy,
    })
}

/// Default arguments for a managed Classic launch (handbook §6.3).
fn default_args(runtime: ShellRuntime) -> Vec<OsString> {
    match runtime {
        ShellRuntime::Cmd => vec![OsString::from("/d")],
        // PowerShell 7 and Windows PowerShell 5.1 both accept `-NoLogo`.
        ShellRuntime::PowerShellCore | ShellRuntime::WindowsPowerShell51 => {
            vec![OsString::from("-NoLogo")]
        }
        ShellRuntime::Other => Vec::new(),
    }
}

/// Resolve an explicitly configured `shell.executable` (handbook §6.2).
fn resolve_configured(configured: &Path) -> Result<PathBuf, ResolveError> {
    let reason_invalid = |reason: String| ResolveError::ExplicitShellUnresolved {
        configured: configured.display().to_string(),
        reason,
    };

    // A configured value with a directory component is treated as a path. A relative path is
    // resolved against the process cwd, but only because the user named it explicitly.
    let has_separator = configured
        .parent()
        .is_some_and(|parent| !parent.as_os_str().is_empty());
    if configured.is_absolute() || has_separator {
        let candidate = if configured.is_absolute() {
            configured.to_path_buf()
        } else {
            match env::current_dir() {
                Ok(cwd) => cwd.join(configured),
                Err(error) => {
                    return Err(reason_invalid(format!(
                        "could not resolve a relative path: {error}"
                    )));
                }
            }
        };
        if candidate.is_file() {
            return Ok(candidate);
        }
        return Err(reason_invalid(format!(
            "no executable file exists at {}",
            candidate.display()
        )));
    }

    // A bare name is resolved through a controlled PATH lookup that ignores empty entries and the
    // current directory, so the project cwd cannot shadow a trusted shell.
    let name = configured.to_string_lossy().to_string();
    path_lookup(&name).ok_or_else(|| {
        reason_invalid(format!(
            "no '{name}' executable was found on PATH (cwd and empty entries are ignored)"
        ))
    })
}

/// Deterministic default discovery: PowerShell 7 → Windows PowerShell 5.1 → cmd.exe.
fn discover_default_shell() -> Result<PathBuf, ResolveError> {
    let nonexistent = ResolveError::ShellNotFound {
        reason: "none of the known default shells resolved to an existing file".to_owned(),
    };

    // 1. PowerShell 7 in a trusted standard installation path, then a validated PATH candidate.
    for candidate in trusted_pwsh_paths() {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    if let Some(found) = path_lookup("pwsh.exe") {
        return Ok(found);
    }

    // 2. Windows PowerShell 5.1 from the system Windows directory.
    if let Some(system_root) = system_root() {
        let legacy = system_root
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        if legacy.is_file() {
            return Ok(legacy);
        }
    }

    // 3. cmd.exe from the system Windows directory.
    if let Some(system_root) = system_root() {
        let cmd = system_root.join("System32").join("cmd.exe");
        if cmd.is_file() {
            return Ok(cmd);
        }
    }

    Err(nonexistent)
}

/// Trusted `pwsh.exe` installation paths, most specific first. Preview builds and App Execution
/// Aliases are deliberately excluded (`WindowsApps` is an alias directory, not a real executable).
fn trusted_pwsh_paths() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for key in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        let Some(root) = env::var_os(key).map(PathBuf::from) else {
            continue;
        };
        candidates.push(root.join("PowerShell").join("7").join("pwsh.exe"));
        candidates.push(root.join("PowerShell").join("7.6").join("pwsh.exe"));
    }
    candidates
}

/// `%SystemRoot%` (falling back to `C:\Windows` only when the variable is absent).
fn system_root() -> Option<PathBuf> {
    env::var_os("SystemRoot")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(r"C:\Windows")))
}

/// PATH lookup that ignores empty entries (which Windows treats as the cwd) and any entry equal to
/// the process cwd, then applies PATHEXT extension rules deterministically.
pub(crate) fn path_lookup(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    let cwd = env::current_dir().ok();
    let extensions = path_extensions();
    let name_path = Path::new(name);
    let has_extension = name_path.extension().is_some();

    for directory in env::split_paths(&path) {
        if directory.as_os_str().is_empty() {
            continue;
        }
        if cwd.as_deref().is_some_and(|cwd| same_path(cwd, &directory)) {
            continue;
        }
        // Exact name first (respecting an explicit extension), then PATHEXT extensions.
        let direct = directory.join(name);
        if direct.is_file() {
            return Some(direct);
        }
        if !has_extension {
            for extension in &extensions {
                let candidate = directory.join(format!("{name}.{extension}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// PATHEXT entries without the leading dot, or the Windows default when PATHEXT is absent.
fn path_extensions() -> Vec<String> {
    let raw = env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_owned());
    let mut extensions = Vec::new();
    for entry in raw.split(';') {
        let trimmed = entry.trim().trim_start_matches('.');
        if !trimmed.is_empty() {
            extensions.push(trimmed.to_ascii_lowercase());
        }
    }
    if extensions.is_empty() {
        extensions = vec![
            "com".to_owned(),
            "exe".to_owned(),
            "bat".to_owned(),
            "cmd".to_owned(),
        ];
    }
    extensions
}

fn same_path(left: &Path, right: &Path) -> bool {
    // Case-insensitive, separator-normalising comparison is good enough to reject the cwd entry;
    // a false mismatch only means we consider a directory we intended to skip.
    left.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .eq_ignore_ascii_case(right.to_string_lossy().trim_end_matches(['\\', '/']))
}

/// cwd precedence (handbook §6.4):
/// explicit `shell.initial_cwd` → workspace cwd → valid `NEXUS_INITIAL_CWD` → home → process cwd.
fn resolve_cwd(
    config: &ShellConfig,
    workspace_cwd: Option<&Path>,
) -> Result<PathBuf, ResolveError> {
    // 1. An explicitly configured cwd must be valid; it is never silently replaced.
    if let Some(explicit) = config.initial_cwd.as_deref() {
        if explicit.is_dir() {
            return Ok(explicit.to_path_buf());
        }
        return Err(ResolveError::CwdInvalid {
            path: explicit.to_path_buf(),
        });
    }
    // 2. Workspace cwd, when valid.
    if let Some(workspace) = workspace_cwd
        && workspace.is_dir()
    {
        return Ok(workspace.to_path_buf());
    }
    // 3. NEXUS_INITIAL_CWD, when valid.
    if let Some(candidate) = env::var_os("NEXUS_INITIAL_CWD").map(PathBuf::from)
        && candidate.is_dir()
    {
        return Ok(candidate);
    }
    // 4. User home.
    if let Some(home) = home_directory()
        && home.is_dir()
    {
        return Ok(home);
    }
    // 5. Valid process directory.
    if let Ok(cwd) = env::current_dir()
        && cwd.is_dir()
    {
        return Ok(cwd);
    }
    Err(ResolveError::CwdInvalid {
        path: PathBuf::from("<no valid working directory candidate>"),
    })
}

fn home_directory() -> Option<PathBuf> {
    if let Some(profile) = env::var_os("USERPROFILE") {
        return Some(PathBuf::from(profile));
    }
    let drive = env::var_os("HOMEDRIVE")?;
    let path = env::var_os("HOMEPATH")?;
    let mut combined = PathBuf::from(drive);
    combined.push(path);
    Some(combined)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_with(
        executable: Option<PathBuf>,
        cwd: Option<PathBuf>,
        args: &[&str],
    ) -> ShellConfig {
        ShellConfig {
            executable,
            args: args.iter().map(|value| (*value).to_owned()).collect(),
            initial_cwd: cwd,
            ..ShellConfig::default()
        }
    }

    #[test]
    fn explicit_invalid_absolute_shell_fails_loudly() {
        let config = config_with(
            Some(PathBuf::from(r"C:\definitely\not\here\pwsh.exe")),
            None,
            &[],
        );
        let error = resolve(&config, None).expect_err("invalid explicit shell must fail");
        assert!(matches!(
            error,
            ResolveError::ExplicitShellUnresolved { .. }
        ));
    }

    #[test]
    fn explicit_invalid_cwd_fails_and_is_not_replaced() {
        let config = config_with(None, Some(PathBuf::from(r"C:\definitely\not\here")), &[]);
        let error = resolve(&config, None).expect_err("invalid explicit cwd must fail");
        assert!(matches!(error, ResolveError::CwdInvalid { .. }));
    }

    #[test]
    fn explicit_cwd_wins_over_workspace_cwd() {
        let explicit = env::temp_dir();
        let workspace = env::current_dir().expect("process cwd");
        let config = config_with(None, Some(explicit.clone()), &[]);
        let resolved = resolve(&config, Some(&workspace)).expect("resolve");
        assert_eq!(resolved.cwd, explicit);
    }

    #[test]
    fn workspace_cwd_used_when_config_cwd_is_absent() {
        let workspace = env::temp_dir();
        let config = config_with(None, None, &[]);
        let resolved = resolve(&config, Some(&workspace)).expect("resolve");
        assert_eq!(resolved.cwd, workspace);
    }

    #[test]
    fn custom_args_are_preserved_and_disable_integration() {
        let config = config_with(None, None, &["-NoProfile", "-Command", "echo hi"]);
        let resolved = resolve(&config, None).expect("resolve");
        let args: Vec<String> = resolved
            .args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, vec!["-NoProfile", "-Command", "echo hi"]);
        assert_eq!(resolved.integration_policy, IntegrationPolicy::Disabled);
    }

    #[test]
    fn powershell_gets_managed_integration_and_cmd_stays_classic() {
        let powershell = config_with(
            Some(PathBuf::from(
                r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
            )),
            None,
            &[],
        );
        let resolved = resolve(&powershell, None).expect("resolve Windows PowerShell");
        assert_eq!(
            resolved.integration_policy,
            IntegrationPolicy::PowerShellManaged
        );
        // The integration is appended later, at the launch site: the resolver's own default
        // arguments stay untouched and testable.
        assert_eq!(resolved.args, vec![OsString::from("-NoLogo")]);

        let cmd = config_with(
            Some(PathBuf::from(r"C:\Windows\System32\cmd.exe")),
            None,
            &[],
        );
        let resolved = resolve(&cmd, None).expect("resolve cmd");
        assert_eq!(resolved.integration_policy, IntegrationPolicy::ClassicOnly);

        let disabled = ShellConfig {
            integration_enabled: false,
            ..ShellConfig::default()
        };
        let resolved = resolve(&disabled, None).expect("resolve with integration off");
        assert_eq!(resolved.integration_policy, IntegrationPolicy::Disabled);
    }

    #[test]
    fn default_discovery_picks_a_real_windows_shell() {
        // This host always has cmd.exe; assert we resolve *a* supported shell and not /bin/zsh.
        let config = config_with(None, None, &[]);
        let resolved = resolve(&config, None).expect("a default Windows shell must resolve");
        assert!(
            resolved.family.is_windows() || resolved.executable.is_file(),
            "resolved {resolved:?}"
        );
        assert_ne!(resolved.executable, PathBuf::from("/bin/zsh"));
    }

    #[test]
    fn path_lookup_ignores_cwd_shadowing() {
        // A bare name that only exists in the cwd must not be found.
        let name = format!("nexus-cwd-shadow-{}", std::process::id());
        let cwd = env::current_dir().expect("process cwd");
        let shadow = cwd.join(format!("{name}.exe"));
        let _ = std::fs::write(&shadow, b"");
        let found = path_lookup(&name);
        let _ = std::fs::remove_file(&shadow);
        assert!(found.is_none(), "cwd shadow must be ignored: {found:?}");
    }

    #[test]
    fn default_args_match_the_runtime() {
        assert_eq!(default_args(ShellRuntime::Cmd), vec![OsString::from("/d")]);
        assert_eq!(
            default_args(ShellRuntime::PowerShellCore),
            vec![OsString::from("-NoLogo")]
        );
        assert!(default_args(ShellRuntime::Other).is_empty());
    }
}
