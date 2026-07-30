use nexus_domain::{ShellConfig, ShellIntegrationMode};
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::TempDir;

const ZSH_INTEGRATION: &str =
    include_str!("../../../assets/shell-integration/nexus-zsh-integration.zsh");
const BASH_INTEGRATION: &str =
    include_str!("../../../assets/shell-integration/nexus-bash-integration.bash");

#[derive(Clone, Debug)]
pub(crate) struct BootstrapResult {
    pub args: Vec<OsString>,
    pub environment: Vec<(OsString, OsString)>,
    pub guard: Option<Arc<TempDir>>,
}

pub(crate) fn prepare(
    executable: &Path,
    config: &ShellConfig,
    args: Vec<OsString>,
) -> io::Result<BootstrapResult> {
    let mode = if config.integration_enabled {
        config.integration_mode
    } else {
        ShellIntegrationMode::Disabled
    };
    if !matches!(mode, ShellIntegrationMode::SessionWrapper) || !args.is_empty() {
        return Ok(BootstrapResult {
            args,
            environment: Vec::new(),
            guard: None,
        });
    }

    let shell_name = executable
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    match shell_name {
        "zsh" => prepare_zsh(config, args),
        "bash" => prepare_bash(config, args),
        _ => Ok(BootstrapResult {
            args,
            environment: Vec::new(),
            guard: None,
        }),
    }
}

fn prepare_zsh(config: &ShellConfig, mut args: Vec<OsString>) -> io::Result<BootstrapResult> {
    let guard = Arc::new(
        tempfile::Builder::new()
            .prefix("nexus-zdotdir-")
            .tempdir()?,
    );
    let original_zdotdir = env::var_os("ZDOTDIR")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/"));
    let integration_path = guard.path().join("nexus-integration.zsh");
    fs::write(&integration_path, ZSH_INTEGRATION)?;

    let original_env = original_zdotdir.join(".zshenv");
    let wrapper = format!(
        r#"# Generated per-session by Nexus Terminal. The user's files are not modified.
# The process starts with ZDOTDIR pointing at this temporary bootstrap directory.
# Restore the user's real directory before sourcing their .zshenv; otherwise zsh
# would continue looking for .zprofile/.zshrc in the temporary directory and the
# user's aliases, plugins, HISTFILE and prompt setup would silently disappear.
typeset -g __NEXUS_BOOTSTRAP_ZDOTDIR={original}
export ZDOTDIR="$__NEXUS_BOOTSTRAP_ZDOTDIR"
if [[ -r "$ZDOTDIR/.zshenv" ]]; then
  source "$ZDOTDIR/.zshenv"
fi
typeset -g __NEXUS_USER_ZDOTDIR="${{ZDOTDIR:-$__NEXUS_BOOTSTRAP_ZDOTDIR}}"
source {integration}
export ZDOTDIR="$__NEXUS_USER_ZDOTDIR"
unset __NEXUS_BOOTSTRAP_ZDOTDIR __NEXUS_USER_ZDOTDIR
"#,
        original = zsh_quote(&original_zdotdir),
        integration = zsh_quote(&integration_path),
    );
    fs::write(guard.path().join(".zshenv"), wrapper)?;

    if config.login {
        args.push(OsString::from("-l"));
    }
    Ok(BootstrapResult {
        args,
        environment: vec![
            (
                OsString::from("ZDOTDIR"),
                guard.path().as_os_str().to_owned(),
            ),
            (
                OsString::from("NEXUS_ORIGINAL_ZSHENV"),
                original_env.as_os_str().to_owned(),
            ),
        ],
        guard: Some(guard),
    })
}

fn prepare_bash(config: &ShellConfig, mut args: Vec<OsString>) -> io::Result<BootstrapResult> {
    let guard = Arc::new(tempfile::Builder::new().prefix("nexus-bashrc-").tempdir()?);
    let integration_path = guard.path().join("nexus-integration.bash");
    fs::write(&integration_path, BASH_INTEGRATION)?;
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let user_startup = if config.login {
        format!(
            r#"if [[ -r {bash_profile} ]]; then
  source {bash_profile}
elif [[ -r {bash_login} ]]; then
  source {bash_login}
elif [[ -r {profile} ]]; then
  source {profile}
fi
"#,
            bash_profile = bash_quote(&home.join(".bash_profile")),
            bash_login = bash_quote(&home.join(".bash_login")),
            profile = bash_quote(&home.join(".profile")),
        )
    } else {
        format!(
            r#"if [[ -r {bashrc} ]]; then
  source {bashrc}
fi
"#,
            bashrc = bash_quote(&home.join(".bashrc")),
        )
    };
    let wrapper = format!(
        r#"# Generated per-session by Nexus Terminal. The user's files are not modified.
{user_startup}source {integration}
"#,
        integration = bash_quote(&integration_path),
    );
    let wrapper_path = guard.path().join("bashrc");
    fs::write(&wrapper_path, wrapper)?;
    args.extend([
        OsString::from("--noprofile"),
        OsString::from("--rcfile"),
        wrapper_path.as_os_str().to_owned(),
        OsString::from("-i"),
    ]);
    Ok(BootstrapResult {
        args,
        environment: Vec::new(),
        guard: Some(guard),
    })
}

fn zsh_quote(path: &Path) -> String {
    shell_single_quote(&path.to_string_lossy())
}

fn bash_quote(path: &Path) -> String {
    shell_single_quote(&path.to_string_lossy())
}

fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_quote_preserves_single_quotes() {
        assert_eq!(shell_single_quote("a'b"), "'a'\\''b'");
    }

    #[test]
    fn zsh_wrapper_restores_the_user_zdotdir() {
        let bootstrap = prepare_zsh(&ShellConfig::default(), Vec::new()).expect("zsh bootstrap");
        let guard = bootstrap.guard.expect("temporary bootstrap directory");
        let wrapper = fs::read_to_string(guard.path().join(".zshenv")).expect("wrapper source");
        let restore = wrapper
            .find(r#"export ZDOTDIR="$__NEXUS_BOOTSTRAP_ZDOTDIR""#)
            .expect("restore user ZDOTDIR");
        let source = wrapper
            .find(r#"source "$ZDOTDIR/.zshenv""#)
            .expect("source user .zshenv");
        let integration = wrapper.find("source '").expect("source Nexus integration");
        assert!(restore < source);
        assert!(source < integration);
        assert!(!wrapper.contains("ZDOTDIR:-$__NEXUS_ORIGINAL_ZDOTDIR"));
    }
}
