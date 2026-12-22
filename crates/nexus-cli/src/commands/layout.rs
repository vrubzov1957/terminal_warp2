//! Layout-creating commands: `new`, `run`, `split`.
//!
//! They are thin clients of the daemon layout service. A pane process is created first (the
//! daemon owns the PTY), then one atomic command batch inserts it into the layout. If the batch
//! fails the CLI closes the pane again, so a failed `new`/`split` does not leave an orphan
//! process. The reverse crash window is recoverable: a layout leaf without a process is spawned
//! the next time a client attaches to that `pane_key`.

use crate::context::Context;
use crate::error::{CliError, Result};
use crate::target::Selection;
use clap::ValueEnum;
use nexus_client::DaemonClient;
use nexus_domain::{
    AppConfig, LayoutAxis, LayoutCommand, LayoutPane, LayoutPaneKind, LayoutResult, LayoutSession,
    LayoutTab, SessionEndpoint, SessionId, TabId, TerminalDimensions,
};
use nexus_ipc::{PaneMeta, PaneSpawnSpec, TerminalLaunchSettings};
use serde_json::json;
use std::{
    env,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub enum SplitDirection {
    #[default]
    Right,
    Down,
}

impl SplitDirection {
    const fn axis(self) -> LayoutAxis {
        match self {
            Self::Right => LayoutAxis::Horizontal,
            Self::Down => LayoutAxis::Vertical,
        }
    }
}

#[derive(Debug, Default)]
pub struct NewOptions {
    pub label: Option<String>,
    pub window: Option<String>,
    pub cwd: Option<PathBuf>,
    pub environment: Vec<String>,
    pub shell: Option<String>,
    pub keep_open: bool,
    pub command: Vec<String>,
}

#[derive(Debug, Default)]
pub struct RunOptions {
    pub selection: Selection,
    pub split: Option<SplitDirection>,
    pub ratio: Option<f32>,
    pub focus: bool,
    pub keep_open: bool,
    pub wait: bool,
    pub cwd: Option<PathBuf>,
    pub environment: Vec<String>,
    pub shell: Option<String>,
    pub command: Vec<String>,
}

#[derive(Debug, Default)]
pub struct SplitOptions {
    pub target: Option<String>,
    pub selection: Selection,
    pub direction: SplitDirection,
    pub ratio: Option<f32>,
    pub focus: bool,
    pub keep_open: bool,
    pub wait: bool,
    pub cwd: Option<PathBuf>,
    pub environment: Vec<String>,
    pub shell: Option<String>,
    pub command: Vec<String>,
}

pub fn new(context: &Context, options: NewOptions) -> Result<i32> {
    let remote = context.is_remote();
    let client = context.connect_or_start()?;
    let config = if remote {
        AppConfig::default()
    } else {
        load_config()
    };
    let label = options.label.unwrap_or_else(|| "session".to_owned());
    let tab_title = options.window.unwrap_or_else(|| label.clone());
    let cwd = options.cwd.unwrap_or_else(|| {
        if remote {
            PathBuf::new()
        } else {
            current_directory()
        }
    });
    let session_id = SessionId::new();
    let tab_id = TabId::new();
    let pane_key = new_pane_key();
    let meta = pane_meta(session_id, &label, tab_id, &tab_title, &label);
    spawn_pane(
        &client,
        &config,
        &pane_key,
        cwd.clone(),
        &options.environment,
        options.shell.as_deref(),
        &options.command,
        options.keep_open,
        meta,
        remote,
    )?;

    let result = match client.mutate_layout_batch(
        None,
        Some(&idempotency_key("new")),
        vec![
            LayoutCommand::CreateSession {
                id: Some(session_id),
                label,
                endpoint: if remote {
                    SessionEndpoint::RemoteDaemon {
                        host_id: context.remote_host_id(),
                    }
                } else {
                    SessionEndpoint::Local
                },
                root_cwd: (!cwd.as_os_str().is_empty()).then(|| cwd.display().to_string()),
                project_workspace_id: None,
                // A CLI-created session must not yank the GUI's app-wide focus. The new tab is
                // still selected inside its own session, so `nexus new` is ready to use.
                focus: false,
            },
            LayoutCommand::CreateTab {
                id: Some(tab_id),
                session_id,
                title: tab_title.clone(),
                tab_lineage_id: None,
                focus: true,
            },
            LayoutCommand::AddPane {
                session_id,
                tab_id,
                pane: layout_pane(&pane_key, &tab_title, &cwd),
                focus: false,
            },
        ],
    ) {
        Ok(result) => result,
        Err(error) => {
            rollback_pane(&client, &pane_key);
            return Err(error.into());
        }
    };
    finish(context, &client, &result, &pane_key)?;
    Ok(0)
}

pub fn run(context: &Context, options: RunOptions) -> Result<i32> {
    let remote = context.is_remote();
    if options.wait && options.command.is_empty() {
        return Err(CliError::Usage(
            "`nexus run --wait` needs a command".to_owned(),
        ));
    }
    let client = context.connect_or_start()?;
    let config = if remote {
        AppConfig::default()
    } else {
        load_config()
    };
    let layout_result = client.layout()?;
    let layout = &layout_result.layout;
    let target = resolve_one(layout, &options.selection, None)?;
    let cwd = options.cwd.unwrap_or_else(|| {
        if remote {
            PathBuf::new()
        } else {
            current_directory()
        }
    });
    let pane_key = new_pane_key();

    let result = if let Some(direction) = options.split {
        let meta = pane_meta(
            target.session_id,
            &target.session_label,
            target.tab_id,
            &target.tab_title,
            &target.tab_title,
        );
        spawn_pane(
            &client,
            &config,
            &pane_key,
            cwd.clone(),
            &options.environment,
            options.shell.as_deref(),
            &options.command,
            options.keep_open,
            meta,
            remote,
        )?;
        apply_layout_commands(
            &client,
            Some(layout.revision),
            "run-split",
            vec![LayoutCommand::SplitPane {
                target_pane: target.pane_key.clone(),
                axis: direction.axis(),
                pane: layout_pane(&pane_key, &target.tab_title, &cwd),
                ratio: ratio(options.ratio),
                focus: options.focus,
            }],
        )
    } else {
        let tab_id = TabId::new();
        let tab_title = "shell".to_owned();
        let meta = pane_meta(
            target.session_id,
            &target.session_label,
            tab_id,
            &tab_title,
            &tab_title,
        );
        spawn_pane(
            &client,
            &config,
            &pane_key,
            cwd.clone(),
            &options.environment,
            options.shell.as_deref(),
            &options.command,
            options.keep_open,
            meta,
            remote,
        )?;
        apply_layout_commands(
            &client,
            Some(layout.revision),
            "run-tab",
            vec![
                LayoutCommand::CreateTab {
                    id: Some(tab_id),
                    session_id: target.session_id,
                    title: tab_title.clone(),
                    tab_lineage_id: None,
                    focus: options.focus,
                },
                LayoutCommand::AddPane {
                    session_id: target.session_id,
                    tab_id,
                    pane: layout_pane(&pane_key, &tab_title, &cwd),
                    focus: options.focus,
                },
            ],
        )
    };
    let result = match result {
        Ok(result) => result,
        Err(error) => {
            rollback_pane(&client, &pane_key);
            return Err(error.into());
        }
    };
    finish(context, &client, &result, &pane_key)?;
    if options.wait {
        let outcome = client.wait_pane(&pane_key, None)?;
        return Ok(outcome.exit_code.unwrap_or(1));
    }
    Ok(0)
}

pub fn split(context: &Context, options: SplitOptions) -> Result<i32> {
    let remote = context.is_remote();
    if options.wait && options.command.is_empty() {
        return Err(CliError::Usage(
            "`nexus split --wait` needs a command".to_owned(),
        ));
    }
    let client = context.connect_or_start()?;
    let config = if remote {
        AppConfig::default()
    } else {
        load_config()
    };
    let layout_result = client.layout()?;
    let layout = &layout_result.layout;
    let target = resolve_one(layout, &options.selection, options.target.as_deref())?;
    let cwd = options.cwd.unwrap_or_else(|| {
        if remote {
            PathBuf::new()
        } else {
            current_directory()
        }
    });
    let pane_key = new_pane_key();
    let meta = pane_meta(
        target.session_id,
        &target.session_label,
        target.tab_id,
        &target.tab_title,
        &target.tab_title,
    );
    spawn_pane(
        &client,
        &config,
        &pane_key,
        cwd.clone(),
        &options.environment,
        options.shell.as_deref(),
        &options.command,
        options.keep_open,
        meta,
        remote,
    )?;
    let result = match apply_layout_commands(
        &client,
        Some(layout.revision),
        "split",
        vec![LayoutCommand::SplitPane {
            target_pane: target.pane_key.clone(),
            axis: options.direction.axis(),
            pane: layout_pane(&pane_key, &target.tab_title, &cwd),
            ratio: ratio(options.ratio),
            focus: options.focus,
        }],
    ) {
        Ok(result) => result,
        Err(error) => {
            rollback_pane(&client, &pane_key);
            return Err(error.into());
        }
    };
    finish(context, &client, &result, &pane_key)?;
    if options.wait {
        let outcome = client.wait_pane(&pane_key, None)?;
        return Ok(outcome.exit_code.unwrap_or(1));
    }
    Ok(0)
}

/// Apply one layout batch. If the GUI wrote between our read and write, retry the same batch
/// without a revision guard: the daemon applies it on top of the newer layout, so a CLI command
/// adopts the GUI's change instead of surfacing a conflict. The idempotency key is unchanged, so a
/// retried request can never create a second pane.
fn apply_layout_commands(
    client: &DaemonClient,
    expected_revision: Option<u64>,
    kind: &str,
    commands: Vec<LayoutCommand>,
) -> std::result::Result<LayoutResult, nexus_client::DaemonError> {
    let key = idempotency_key(kind);
    match client.mutate_layout_batch(expected_revision, Some(&key), commands.clone()) {
        Err(nexus_client::DaemonError::Remote {
            code: nexus_ipc::ErrorCode::Conflict,
            ..
        }) => client.mutate_layout_batch(None, Some(&key), commands),
        other => other,
    }
}

fn finish(
    context: &Context,
    client: &DaemonClient,
    result: &LayoutResult,
    pane_key: &str,
) -> Result<()> {
    let (session, tab, pane_label) = find_pane(result, pane_key)
        .ok_or_else(|| CliError::Command("the layout has no entry for the new pane".to_owned()))?;
    let _ = client.set_pane_meta(
        pane_key,
        pane_meta(session.id, &session.label, tab.id, &tab.title, &pane_label),
    );
    if context.json {
        context.write_json(&json!({
            "session_id": session.id.to_string(),
            "tab_id": tab.id.to_string(),
            "pane_key": pane_key,
            "revision": result.revision,
        }))?;
    } else {
        context.write_text(&format!(
            "session {}\ntab {}\npane {pane_key}\n",
            session.id, tab.id
        ))?;
    }
    Ok(())
}

fn find_pane<'a>(
    result: &'a LayoutResult,
    pane_key: &str,
) -> Option<(&'a LayoutSession, &'a LayoutTab, String)> {
    result.layout.sessions.iter().find_map(|session| {
        session.tabs.iter().find_map(|tab| {
            tab.panes
                .iter()
                .find(|pane| pane.pane_key == pane_key)
                .map(|pane| (session, tab, pane.title.clone()))
        })
    })
}

fn layout_pane(pane_key: &str, title: &str, cwd: &Path) -> LayoutPane {
    LayoutPane {
        pane_key: pane_key.to_owned(),
        title: title.to_owned(),
        kind: LayoutPaneKind::Shell,
        cwd: Some(cwd.display().to_string()),
        git_review_root: None,
    }
}

fn ratio(percent: Option<f32>) -> Option<f32> {
    percent.map(|value| (value / 100.0).clamp(0.05, 0.95))
}

fn pane_meta(
    session_id: SessionId,
    session_label: &str,
    tab_id: TabId,
    tab_title: &str,
    pane_label: &str,
) -> PaneMeta {
    PaneMeta {
        workspace_session_id: session_id.to_string(),
        workspace_session_label: session_label.to_owned(),
        tab_id: tab_id.to_string(),
        tab_label: tab_title.to_owned(),
        pane_label: pane_label.to_owned(),
    }
}

#[derive(Clone, Debug)]
struct TargetPane {
    session_id: SessionId,
    session_label: String,
    tab_id: TabId,
    tab_title: String,
    pane_key: String,
}

fn resolve_one(
    layout: &nexus_domain::WorkspaceLayout,
    selection: &Selection,
    positional: Option<&str>,
) -> Result<TargetPane> {
    let session_filter = selection
        .session
        .as_deref()
        .map(|value| resolve_session(layout, value))
        .transpose()?;
    let tab_filter = selection
        .tab
        .as_deref()
        .map(|value| resolve_tab(layout, session_filter.map(|session| session.id), value))
        .transpose()?;
    if let Some(value) = selection.pane.as_deref() {
        return resolve_pane(
            layout,
            session_filter.map(|session| session.id),
            tab_filter.map(|(session, tab)| (session.id, tab.id)),
            value,
        );
    }
    if let Some(value) = positional {
        if let Ok(pane) = resolve_pane(
            layout,
            session_filter.map(|session| session.id),
            tab_filter.map(|(session, tab)| (session.id, tab.id)),
            value,
        ) {
            return Ok(pane);
        }
        if let Ok((session, tab)) = resolve_tab(layout, session_filter.map(|s| s.id), value) {
            return focused_pane_of(session, tab);
        }
        let session = resolve_session(layout, value)?;
        return active_pane_of(session);
    }
    if let Some(key) = env::var("NEXUS_PANE_KEY")
        .ok()
        .filter(|value| !value.is_empty())
        && let Some(pane) = find_by_key(layout, &key)
    {
        return Ok(pane);
    }
    if let Some((session, tab)) = tab_filter {
        return focused_pane_of(session, tab);
    }
    if let Some(session) = session_filter {
        return active_pane_of(session);
    }
    let active = layout
        .active_session
        .and_then(|id| layout.session(id))
        .or_else(|| layout.sessions.first())
        .ok_or_else(|| CliError::Target("the daemon layout has no sessions".to_owned()))?;
    active_pane_of(active)
}

fn resolve_session<'a>(
    layout: &'a nexus_domain::WorkspaceLayout,
    value: &str,
) -> Result<&'a LayoutSession> {
    if let Some(session) = layout
        .sessions
        .iter()
        .find(|session| session.id.to_string() == value)
    {
        return Ok(session);
    }
    let label_matches: Vec<&LayoutSession> = layout
        .sessions
        .iter()
        .filter(|session| session.label.eq_ignore_ascii_case(value))
        .collect();
    if let [session] = label_matches.as_slice() {
        return Ok(session);
    }
    if label_matches.len() > 1 {
        return Err(ambiguous_session(value, &label_matches));
    }
    let suffix_matches: Vec<&LayoutSession> = if value.chars().count() >= 4 {
        layout
            .sessions
            .iter()
            .filter(|session| session.id.to_string().ends_with(value))
            .collect()
    } else {
        Vec::new()
    };
    if let [session] = suffix_matches.as_slice() {
        return Ok(session);
    }
    if suffix_matches.len() > 1 {
        return Err(ambiguous_session(value, &suffix_matches));
    }
    if let Ok(position) = value.parse::<usize>()
        && position >= 1
        && let Some(session) = layout.sessions.get(position - 1)
    {
        return Ok(session);
    }
    Err(CliError::Target(format!(
        "no layout session matches {value:?}; run `nexus ls`"
    )))
}

fn resolve_tab<'a>(
    layout: &'a nexus_domain::WorkspaceLayout,
    session_id: Option<SessionId>,
    value: &str,
) -> Result<(&'a LayoutSession, &'a LayoutTab)> {
    let mut candidates: Vec<(&LayoutSession, &LayoutTab)> = layout
        .sessions
        .iter()
        .filter(|session| session_id.is_none_or(|id| session.id == id))
        .flat_map(|session| session.tabs.iter().map(move |tab| (session, tab)))
        .collect();
    if let Some((session, tab)) = candidates
        .iter()
        .find(|(_, tab)| tab.id.to_string() == value)
    {
        return Ok((*session, *tab));
    }
    let title_matches: Vec<(&LayoutSession, &LayoutTab)> = candidates
        .iter()
        .copied()
        .filter(|(_, tab)| tab.title.eq_ignore_ascii_case(value))
        .collect();
    if let [(session, tab)] = title_matches.as_slice() {
        return Ok((session, tab));
    }
    if title_matches.len() > 1 {
        return Err(CliError::Target(format!(
            "tab target {value:?} is ambiguous; use a full id"
        )));
    }
    let suffix_matches: Vec<(&LayoutSession, &LayoutTab)> = candidates
        .iter()
        .copied()
        .filter(|(_, tab)| value.chars().count() >= 4 && tab.id.to_string().ends_with(value))
        .collect();
    if let [(session, tab)] = suffix_matches.as_slice() {
        return Ok((session, tab));
    }
    if let Ok(position) = value.parse::<usize>()
        && position >= 1
    {
        candidates.sort_by_key(|(session, tab)| (session.id.to_string(), tab.id.to_string()));
        if let Some((session, tab)) = candidates.get(position - 1) {
            return Ok((session, tab));
        }
    }
    Err(CliError::Target(format!(
        "no layout tab matches {value:?}; run `nexus ls --panes`"
    )))
}

fn resolve_pane(
    layout: &nexus_domain::WorkspaceLayout,
    session_id: Option<SessionId>,
    tab_filter: Option<(SessionId, TabId)>,
    value: &str,
) -> Result<TargetPane> {
    let panes: Vec<TargetPane> = layout
        .sessions
        .iter()
        .filter(|session| session_id.is_none_or(|id| session.id == id))
        .flat_map(|session| session.tabs.iter().map(move |tab| (session, tab)))
        .filter(|(session, tab)| {
            tab_filter.is_none_or(|(sid, tid)| session.id == sid && tab.id == tid)
        })
        .flat_map(|(session, tab)| {
            tab.panes.iter().map(move |pane| TargetPane {
                session_id: session.id,
                session_label: session.label.clone(),
                tab_id: tab.id,
                tab_title: tab.title.clone(),
                pane_key: pane.pane_key.clone(),
            })
        })
        .collect();
    if let Some(pane) = panes.iter().find(|pane| pane.pane_key == value) {
        return Ok(pane.clone());
    }
    let title_matches: Vec<&TargetPane> = panes
        .iter()
        .filter(|pane| pane.tab_title.eq_ignore_ascii_case(value))
        .collect();
    if let [pane] = title_matches.as_slice() {
        return Ok((*pane).clone());
    }
    let suffix_matches: Vec<&TargetPane> = if value.chars().count() >= 4 {
        panes
            .iter()
            .filter(|pane| pane.pane_key.ends_with(value))
            .collect()
    } else {
        Vec::new()
    };
    if let [pane] = suffix_matches.as_slice() {
        return Ok((*pane).clone());
    }
    if let Ok(position) = value.parse::<usize>()
        && position >= 1
        && let Some(pane) = panes.get(position - 1)
    {
        return Ok(pane.clone());
    }
    Err(CliError::Target(format!(
        "no layout pane matches {value:?}; run `nexus ls --panes`"
    )))
}

fn focused_pane_of(session: &LayoutSession, tab: &LayoutTab) -> Result<TargetPane> {
    let pane = tab
        .focused_pane
        .as_deref()
        .and_then(|key| tab.panes.iter().find(|pane| pane.pane_key == key))
        .or_else(|| tab.panes.first())
        .ok_or_else(|| CliError::Target(format!("tab {} has no panes", tab.id)))?;
    Ok(TargetPane {
        session_id: session.id,
        session_label: session.label.clone(),
        tab_id: tab.id,
        tab_title: tab.title.clone(),
        pane_key: pane.pane_key.clone(),
    })
}

fn active_pane_of(session: &LayoutSession) -> Result<TargetPane> {
    let tab = session
        .active_tab
        .and_then(|id| session.tabs.iter().find(|tab| tab.id == id))
        .or_else(|| session.tabs.first())
        .ok_or_else(|| CliError::Target(format!("session {} has no tabs", session.label)))?;
    focused_pane_of(session, tab)
}

fn find_by_key(layout: &nexus_domain::WorkspaceLayout, key: &str) -> Option<TargetPane> {
    layout.sessions.iter().find_map(|session| {
        session.tabs.iter().find_map(|tab| {
            tab.panes
                .iter()
                .find(|pane| pane.pane_key == key)
                .map(|pane| TargetPane {
                    session_id: session.id,
                    session_label: session.label.clone(),
                    tab_id: tab.id,
                    tab_title: tab.title.clone(),
                    pane_key: pane.pane_key.clone(),
                })
        })
    })
}

fn ambiguous_session(value: &str, sessions: &[&LayoutSession]) -> CliError {
    let labels = sessions
        .iter()
        .map(|session| format!("{} ({})", session.label, session.id))
        .collect::<Vec<_>>()
        .join(", ");
    CliError::Target(format!(
        "session target {value:?} is ambiguous: {labels}; use a full id"
    ))
}

#[allow(clippy::too_many_arguments)]
fn spawn_pane(
    client: &DaemonClient,
    config: &AppConfig,
    pane_key: &str,
    cwd: PathBuf,
    environment: &[String],
    shell_override: Option<&str>,
    command: &[String],
    keep_open: bool,
    meta: PaneMeta,
    is_remote: bool,
) -> Result<()> {
    let (environment, remove) = parse_environment(environment)?;
    let mut shell = if is_remote {
        nexus_domain::ShellConfig::default()
    } else {
        config.shell.clone()
    };
    if let Some(shell_override) = shell_override {
        shell.executable = Some(PathBuf::from(shell_override));
        shell.args.clear();
        shell.login = false;
    }
    if !command.is_empty() {
        if is_remote {
            // The remote daemon resolves its own shell; only the command line is client data.
            let line = command.join(" ");
            shell.args = vec![
                "-lc".to_owned(),
                if keep_open {
                    format!("{line}; exec \"${{SHELL:-/bin/sh}}\"")
                } else {
                    line
                },
            ];
            shell.login = false;
        } else {
            let executable = shell
                .executable
                .clone()
                .or_else(|| env::var_os("SHELL").map(PathBuf::from))
                .unwrap_or_else(|| PathBuf::from(default_shell()));
            shell.executable = Some(executable.clone());
            shell.login = false;
            shell.args = command_args(&executable, &command.join(" "), keep_open);
        }
    }
    let spec = PaneSpawnSpec::LocalShell {
        shell,
        cwd,
        environment,
        environment_remove: remove,
    };
    let launch = TerminalLaunchSettings {
        scrollback_lines: config.terminal.scrollback_lines,
        max_live_lines: config.blocks.max_live_lines,
        vt_engine: config.terminal.vt_engine,
    };
    client
        .attach_or_create(
            pane_key,
            spec,
            launch,
            TerminalDimensions::default(),
            nexus_domain::theme::active_theme_key().to_owned(),
            meta,
        )
        .map(|_| ())
        .map_err(|error| CliError::Command(format!("cannot start pane: {error}")))
}

fn command_args(executable: &std::path::Path, command: &str, keep_open: bool) -> Vec<String> {
    let line = if keep_open {
        format!("{command}; exec \"${{SHELL:-{}}}\"", executable.display())
    } else {
        command.to_owned()
    };
    #[cfg(windows)]
    {
        let name = executable
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if name.eq_ignore_ascii_case("powershell.exe") || name.eq_ignore_ascii_case("pwsh.exe") {
            vec!["-NoLogo".to_owned(), "-Command".to_owned(), line]
        } else {
            vec!["/C".to_owned(), line]
        }
    }
    #[cfg(not(windows))]
    {
        vec!["-lc".to_owned(), line]
    }
}

type EnvironmentChanges = (Vec<(String, String)>, Vec<String>);

fn parse_environment(values: &[String]) -> Result<EnvironmentChanges> {
    let mut environment = Vec::new();
    let mut remove = Vec::new();
    for value in values {
        if let Some((name, value)) = value.split_once('=') {
            if name.is_empty() {
                return Err(CliError::Usage(format!("invalid --env value {value:?}")));
            }
            environment.push((name.to_owned(), value.to_owned()));
        } else if let Ok(value) = env::var(value) {
            environment.push((value.clone(), value));
        } else {
            remove.push(value.clone());
        }
    }
    Ok((environment, remove))
}

fn load_config() -> AppConfig {
    AppConfig::load_or_default().unwrap_or_default()
}

fn current_directory() -> PathBuf {
    env::current_dir().unwrap_or_else(|_| PathBuf::from("/"))
}

fn default_shell() -> &'static str {
    #[cfg(windows)]
    {
        "cmd.exe"
    }
    #[cfg(not(windows))]
    {
        "/bin/sh"
    }
}

fn new_pane_key() -> String {
    SessionId::new().to_string()
}

fn idempotency_key(kind: &str) -> String {
    format!("{kind}-{}", SessionId::new())
}

fn rollback_pane(client: &DaemonClient, pane_key: &str) {
    let _ = client.close_pane(pane_key);
    client.detach_pane(pane_key);
}
