use directories::BaseDirs;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use thiserror::Error;

const START_MARKER: &str = "# >>> Nexus Terminal Shell Integration >>>";
const END_MARKER: &str = "# <<< Nexus Terminal Shell Integration <<<";
const ZSH_SCRIPT: &str =
    include_str!("../../../assets/shell-integration/nexus-zsh-integration.zsh");
const BASH_SCRIPT: &str =
    include_str!("../../../assets/shell-integration/nexus-bash-integration.bash");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SupportedShell {
    Zsh,
    Bash,
}

impl SupportedShell {
    #[must_use]
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Zsh => "nexus-zsh-integration.zsh",
            Self::Bash => "nexus-bash-integration.bash",
        }
    }
}

#[derive(Clone, Debug)]
pub struct IntegrationPlan {
    pub shell: SupportedShell,
    pub rc_path: PathBuf,
    pub script_path: PathBuf,
    pub already_installed: bool,
    pub original_rc: String,
    pub updated_rc: String,
    pub preview_diff: String,
    pub rc_changed: bool,
    pub script_changed: bool,
}

#[derive(Clone, Debug)]
pub struct IntegrationInstallResult {
    pub shell: SupportedShell,
    pub rc_path: PathBuf,
    pub script_path: PathBuf,
    pub backup_path: Option<PathBuf>,
    pub changed: bool,
}

#[derive(Debug, Error)]
pub enum IntegrationError {
    #[error("unable to determine the user's home directory")]
    HomeUnavailable,
    #[error("unsupported shell: {0}")]
    UnsupportedShell(String),
    #[error("shell integration markers are malformed in {0}")]
    MalformedMarkers(PathBuf),
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}

#[derive(Clone, Debug, Default)]
pub struct IntegrationInstaller;

impl IntegrationInstaller {
    pub fn plan_for_current_shell(&self) -> Result<IntegrationPlan, IntegrationError> {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_owned());
        let supported = if shell.ends_with("zsh") {
            SupportedShell::Zsh
        } else if shell.ends_with("bash") {
            SupportedShell::Bash
        } else {
            return Err(IntegrationError::UnsupportedShell(shell));
        };
        self.plan(supported)
    }

    pub fn plan(&self, shell: SupportedShell) -> Result<IntegrationPlan, IntegrationError> {
        let base = BaseDirs::new().ok_or(IntegrationError::HomeUnavailable)?;
        let home = base.home_dir();
        let rc_path = match shell {
            SupportedShell::Zsh => std::env::var_os("ZDOTDIR")
                .map_or_else(|| home.to_path_buf(), PathBuf::from)
                .join(".zshrc"),
            SupportedShell::Bash => home.join(".bashrc"),
        };
        let script_path = home
            .join(".nexus-terminal")
            .join("shell")
            .join(shell.file_name());
        let original_rc = match fs::read_to_string(&rc_path) {
            Ok(value) => value,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error.into()),
        };
        let updated_rc = upsert_block(&original_rc, shell, &rc_path)?;
        let expected_script = script(shell);
        let script_changed =
            fs::read_to_string(&script_path).map_or(true, |current| current != expected_script);
        let rc_changed = updated_rc != original_rc;
        let already_installed = !rc_changed && !script_changed;
        Ok(IntegrationPlan {
            shell,
            rc_path,
            script_path,
            already_installed,
            preview_diff: compact_diff(&original_rc, &updated_rc),
            original_rc,
            updated_rc,
            rc_changed,
            script_changed,
        })
    }

    pub fn install(
        &self,
        plan: &IntegrationPlan,
    ) -> Result<IntegrationInstallResult, IntegrationError> {
        if plan.already_installed {
            return Ok(IntegrationInstallResult {
                shell: plan.shell,
                rc_path: plan.rc_path.clone(),
                script_path: plan.script_path.clone(),
                backup_path: None,
                changed: false,
            });
        }
        if let Some(parent) = plan.script_path.parent() {
            fs::create_dir_all(parent)?;
        }
        if plan.script_changed {
            atomic_write(&plan.script_path, script(plan.shell))?;
            set_user_only_permissions(&plan.script_path)?;
        }

        let backup_path = if plan.rc_changed && plan.rc_path.exists() {
            let timestamp = time::OffsetDateTime::now_utc().unix_timestamp();
            let file_name = plan
                .rc_path
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("shellrc");
            let path = plan
                .rc_path
                .with_file_name(format!("{file_name}.nexus-backup-{timestamp}"));
            fs::copy(&plan.rc_path, &path)?;
            Some(path)
        } else {
            None
        };
        if plan.rc_changed {
            if let Some(parent) = plan.rc_path.parent() {
                fs::create_dir_all(parent)?;
            }
            atomic_write(&plan.rc_path, &plan.updated_rc)?;
        }
        Ok(IntegrationInstallResult {
            shell: plan.shell,
            rc_path: plan.rc_path.clone(),
            script_path: plan.script_path.clone(),
            backup_path,
            changed: true,
        })
    }

    pub fn uninstall(&self, shell: SupportedShell) -> Result<bool, IntegrationError> {
        let plan = self.plan(shell)?;
        let (updated, removed) = remove_block(&plan.original_rc, &plan.rc_path)?;
        if removed {
            atomic_write(&plan.rc_path, &updated)?;
        }
        Ok(removed)
    }
}

fn script(shell: SupportedShell) -> &'static str {
    match shell {
        SupportedShell::Zsh => ZSH_SCRIPT,
        SupportedShell::Bash => BASH_SCRIPT,
    }
}

fn source_line(shell: SupportedShell) -> &'static str {
    match shell {
        SupportedShell::Zsh => {
            "[[ \"$TERM_PROGRAM\" == \"NexusTerminal\" && -r \"$HOME/.nexus-terminal/shell/nexus-zsh-integration.zsh\" ]] && source \"$HOME/.nexus-terminal/shell/nexus-zsh-integration.zsh\""
        }
        SupportedShell::Bash => {
            "if [[ \"$TERM_PROGRAM\" == \"NexusTerminal\" && -r \"$HOME/.nexus-terminal/shell/nexus-bash-integration.bash\" ]]; then source \"$HOME/.nexus-terminal/shell/nexus-bash-integration.bash\"; fi"
        }
    }
}

fn block(shell: SupportedShell, newline: &str) -> String {
    [START_MARKER, source_line(shell), END_MARKER, ""].join(newline)
}

fn upsert_block(
    original: &str,
    shell: SupportedShell,
    path: &Path,
) -> Result<String, IntegrationError> {
    validate_markers(original, path)?;
    let newline = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let expected = block(shell, newline);
    if let Some(start) = original.find(START_MARKER) {
        let end_start = original.find(END_MARKER).expect("validated end marker");
        let mut end = end_start + END_MARKER.len();
        if original[end..].starts_with("\r\n") {
            end += 2;
        } else if original[end..].starts_with('\n') {
            end += 1;
        }
        let mut updated = String::with_capacity(original.len() + expected.len());
        updated.push_str(&original[..start]);
        updated.push_str(&expected);
        updated.push_str(&original[end..]);
        return Ok(updated);
    }

    let mut updated = original.to_owned();
    while updated.ends_with('\n') || updated.ends_with('\r') {
        updated.pop();
    }
    if !updated.is_empty() {
        updated.push_str(newline);
        updated.push_str(newline);
    }
    updated.push_str(&expected);
    Ok(updated)
}

fn validate_markers(content: &str, path: &Path) -> Result<(), IntegrationError> {
    let starts = content.matches(START_MARKER).count();
    let ends = content.matches(END_MARKER).count();
    match (starts, ends) {
        (0, 0) | (1, 1) => {
            if starts == 1 {
                let start = content.find(START_MARKER).expect("counted start");
                let end = content.find(END_MARKER).expect("counted end");
                if start >= end {
                    return Err(IntegrationError::MalformedMarkers(path.to_path_buf()));
                }
            }
            Ok(())
        }
        _ => Err(IntegrationError::MalformedMarkers(path.to_path_buf())),
    }
}

fn remove_block(content: &str, path: &Path) -> Result<(String, bool), IntegrationError> {
    validate_markers(content, path)?;
    let Some(start) = content.find(START_MARKER) else {
        return Ok((content.to_owned(), false));
    };
    let end_start = content.find(END_MARKER).expect("validated end marker");
    let mut end = end_start + END_MARKER.len();
    if content[end..].starts_with("\r\n") {
        end += 2;
    } else if content[end..].starts_with('\n') {
        end += 1;
    }
    let newline = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let before = content[..start].trim_end_matches(['\r', '\n']);
    let after = content[end..].trim_start_matches(['\r', '\n']);
    let mut updated = String::new();
    updated.push_str(before);
    if !before.is_empty() && !after.is_empty() {
        updated.push_str(newline);
        updated.push_str(newline);
    }
    updated.push_str(after);
    if !updated.is_empty() {
        updated.push_str(newline);
    }
    Ok((updated, true))
}

fn compact_diff(before: &str, after: &str) -> String {
    if before == after {
        return "No rc-file changes required.".to_owned();
    }
    let before_lines = before.lines().collect::<Vec<_>>();
    let after_lines = after.lines().collect::<Vec<_>>();
    let mut output = String::from("--- current\n+++ proposed\n");
    for line in &before_lines {
        if !after_lines.contains(line) {
            output.push('-');
            output.push_str(line);
            output.push('\n');
        }
    }
    for line in &after_lines {
        if !before_lines.contains(line) {
            output.push('+');
            output.push_str(line);
            output.push('\n');
        }
    }
    output
}

fn atomic_write(path: &Path, content: &str) -> io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let existing_permissions = fs::metadata(path)
        .ok()
        .map(|metadata| metadata.permissions());
    let mut temporary = NamedTempFile::new_in(parent)?;
    temporary.write_all(content.as_bytes())?;
    temporary.as_file().sync_all()?;
    if let Some(permissions) = existing_permissions {
        temporary.as_file().set_permissions(permissions)?;
    }
    temporary.persist(path).map_err(|error| error.error)?;
    if let Ok(directory) = fs::File::open(parent) {
        let _ = directory.sync_all();
    }
    Ok(())
}

// On Windows the body is reduced to `Ok(())` (no POSIX mode bits), which makes the wrapper
// look unnecessary to clippy there; on Unix the `?` above keeps the `Result` meaningful.
#[cfg_attr(not(unix), allow(clippy::unnecessary_wraps))]
fn set_user_only_permissions(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    // Windows has no POSIX mode bits; the write permissions inherited from the parent apply.
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_round_trip_is_reversible() {
        let original = "export EDITOR=nvim\n";
        let installed = upsert_block(original, SupportedShell::Zsh, Path::new(".zshrc")).unwrap();
        let (removed, did_remove) = remove_block(&installed, Path::new(".zshrc")).unwrap();
        assert!(did_remove);
        assert_eq!(removed, original);
    }

    #[test]
    fn stale_block_is_replaced_idempotently() {
        let original = format!("{START_MARKER}\nold source\n{END_MARKER}\n");
        let updated = upsert_block(&original, SupportedShell::Bash, Path::new(".bashrc")).unwrap();
        assert!(updated.contains("nexus-bash-integration.bash"));
        assert_eq!(
            upsert_block(&updated, SupportedShell::Bash, Path::new(".bashrc")).unwrap(),
            updated
        );
    }

    #[test]
    fn crlf_is_preserved() {
        let original = "export EDITOR=nvim\r\n";
        let updated = upsert_block(original, SupportedShell::Zsh, Path::new(".zshrc")).unwrap();
        assert!(updated.contains("\r\n"));
        assert!(!updated.replace("\r\n", "").contains('\n'));
    }
}
