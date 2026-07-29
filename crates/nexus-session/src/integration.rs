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
const ZSH_SCRIPT: &str = include_str!("../../../assets/shell-integration/nexus-zsh-integration.zsh");
const BASH_SCRIPT: &str = include_str!("../../../assets/shell-integration/nexus-bash-integration.bash");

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
    pub updated_rc: String,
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
                .map(PathBuf::from)
                .unwrap_or_else(|| home.to_path_buf())
                .join(".zshrc"),
            SupportedShell::Bash => home.join(".bashrc"),
        };
        let script_path = home
            .join(".nexus-terminal")
            .join("shell")
            .join(shell.file_name());
        let original = fs::read_to_string(&rc_path).unwrap_or_default();
        let already_installed = contains_valid_block(&original, &rc_path)?;
        let updated_rc = if already_installed {
            original
        } else {
            append_block(&original, shell)
        };
        Ok(IntegrationPlan {
            shell,
            rc_path,
            script_path,
            already_installed,
            updated_rc,
        })
    }

    pub fn install(
        &self,
        plan: &IntegrationPlan,
    ) -> Result<IntegrationInstallResult, IntegrationError> {
        if let Some(parent) = plan.script_path.parent() {
            fs::create_dir_all(parent)?;
        }
        atomic_write(
            &plan.script_path,
            match plan.shell {
                SupportedShell::Zsh => ZSH_SCRIPT,
                SupportedShell::Bash => BASH_SCRIPT,
            },
        )?;

        if plan.already_installed {
            return Ok(IntegrationInstallResult {
                shell: plan.shell,
                rc_path: plan.rc_path.clone(),
                script_path: plan.script_path.clone(),
                backup_path: None,
                changed: false,
            });
        }
        if let Some(parent) = plan.rc_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let backup_path = if plan.rc_path.exists() {
            let path = plan.rc_path.with_extension(format!(
                "{}.nexus-backup",
                plan
                    .rc_path
                    .extension()
                    .and_then(|value| value.to_str())
                    .unwrap_or("rc")
            ));
            fs::copy(&plan.rc_path, &path)?;
            Some(path)
        } else {
            None
        };
        atomic_write(&plan.rc_path, &plan.updated_rc)?;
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
        let original = fs::read_to_string(&plan.rc_path).unwrap_or_default();
        let (updated, removed) = remove_block(&original, &plan.rc_path)?;
        if removed {
            atomic_write(&plan.rc_path, &updated)?;
        }
        Ok(removed)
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

fn append_block(original: &str, shell: SupportedShell) -> String {
    let mut value = original.trim_end_matches('\n').to_owned();
    if !value.is_empty() {
        value.push_str("\n\n");
    }
    value.push_str(START_MARKER);
    value.push('\n');
    value.push_str(source_line(shell));
    value.push('\n');
    value.push_str(END_MARKER);
    value.push('\n');
    value
}

fn contains_valid_block(content: &str, path: &Path) -> Result<bool, IntegrationError> {
    let start = content.matches(START_MARKER).count();
    let end = content.matches(END_MARKER).count();
    match (start, end) {
        (0, 0) => Ok(false),
        (1, 1) => Ok(true),
        _ => Err(IntegrationError::MalformedMarkers(path.to_path_buf())),
    }
}

fn remove_block(content: &str, path: &Path) -> Result<(String, bool), IntegrationError> {
    if !contains_valid_block(content, path)? {
        return Ok((content.to_owned(), false));
    }
    let start = content.find(START_MARKER).expect("validated start marker");
    let end_start = content.find(END_MARKER).expect("validated end marker");
    let end = end_start + END_MARKER.len();
    let mut updated = String::with_capacity(content.len());
    updated.push_str(content[..start].trim_end_matches('\n'));
    if !updated.is_empty() && !content[end..].trim().is_empty() {
        updated.push_str("\n\n");
    }
    updated.push_str(content[end..].trim_start_matches('\n'));
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    Ok((updated, true))
}

fn atomic_write(path: &Path, content: &str) -> io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let mut temporary = NamedTempFile::new_in(parent)?;
    temporary.write_all(content.as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_round_trip_is_reversible() {
        let original = "export EDITOR=nvim\n";
        let installed = append_block(original, SupportedShell::Zsh);
        let (removed, did_remove) = remove_block(&installed, Path::new(".zshrc")).unwrap();
        assert!(did_remove);
        assert_eq!(removed, original);
    }
}
