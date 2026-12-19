//! Coding-agent integration: skill stub, `SessionStart` hooks, `OpenCode` plugin, and the dynamic
//! guide/session-start output. The model follows Rex: the agent stays a normal PTY program; the
//! skill is a tiny stub that asks the installed CLI for the current guide, hooks only print a
//! short context, and every hook is fail-open and idempotent.

use crate::context::Context;
use crate::error::{CliError, Result};
use clap::ValueEnum;
use serde_json::{Value, json};
use std::{
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

pub const SKILL_STUB: &str = include_str!("../../assets/nexus-agent-skill.md");
pub const OPENCODE_PLUGIN: &str = include_str!("../../assets/nexus-opencode.js");
const HOOK_MARKER: &str = "__internal session-start";
const OWNER_MARKER: &str = "Installed by \"nexus skill setup\"";

pub const GUIDE: &str = r#"# Nexus Terminal agent guide

You are running inside a Nexus Terminal pane. The Nexus CLI controls sessions, tabs and panes
through the local daemon with stable JSON output and immutable ids. Use the CLI instead of
scraping the screen.

## Context

The shell sets these environment variables in every daemon-owned pane:
- `NEXUS_SERVER` — daemon endpoint the CLI uses by default.
- `NEXUS_PANE_KEY` — the pane this shell belongs to.
- `NEXUS_TAB_ID` — the tab that owns this pane.
- `NEXUS_BIN_DIR` — directory that contains the `nexus` binary.

Run `nexus whoami --json` to see the resolved server, pane, tab and session.

## Terms

| User says | Nexus term | CLI |
|---|---|---|
| session / workspace | session | `nexus new NAME` |
| tab | window / tab | `nexus run -- COMMAND...` opens a new tab |
| pane / terminal | pane | `nexus split`, `-p PANE` |
| read output | capture | `nexus capture -p PANE --trim` |
| type text / press a key | send / send-key | `nexus send -p PANE 'text'`, `nexus send-key -p PANE enter` |

## Targets

- Commands without selectors use the pane from `NEXUS_PANE_KEY` when it exists.
- Use `-p PANE`, `-t TAB` (tab id) or `-s SESSION` when the user names a target.
- Prefer full ids from JSON output over short labels. Labels can match more than one object;
  ambiguity is an error, not a guess.
- Inspect first when you are unsure:
  `nexus ls --json`
  `nexus ls --panes --json`
  `nexus inspect -p "$NEXUS_PANE_KEY" --json`

## Commands

Create a session with one tab and one pane:
`nexus new NAME --window TITLE -c DIR --json`

Open a command in a new tab (or split):
`nexus run --json -- COMMAND...`
`nexus run --split right --json -p PANE -- COMMAND...`

Split a pane:
`nexus split -p PANE --direction right --json`

Type, press keys, read and wait:
`nexus send -p PANE 'text'`
`nexus send -p PANE --submit 'command text'`
`nexus send-key -p PANE Enter`
`nexus capture -p PANE --trim`
`nexus wait -p PANE --for 30s`

Watch daemon events:
`nexus events --session SESSION --json`

## Report status and session title

Report what you are doing so the Nexus tab can show a live status ring and your session title:
`nexus agent report --state working --agent NAME --title "session title"`
`nexus agent report --state blocked --agent NAME --kind permission --message "needs approval"`
`nexus agent report --state done --agent NAME --title "session title"`
`nexus agent report --state error --agent NAME --message "failure summary"`
`nexus agent report --state idle --agent NAME`
`nexus agent report --state clear --agent NAME`

States: `idle`, `working`, `done`, `blocked`, `error`, `clear`. `blocked` accepts
`--kind permission|question|auth`. `--progress 0-100` is optional. `--session-id ID` stores the
agent's own session id. The report targets the pane from `NEXUS_PANE_KEY` unless `-p`/selectors
are given. Reporting must never block your task: ignore failures.

Programs can also send the same state directly to the terminal with Rex-compatible
`OSC 7501` (`state=working:app=opencode:title=<base64>`); `OSC 7501;?` returns the supported
states and kinds.

## Skills

`nexus skill status --json` shows installed agent integrations.
`nexus skill setup [--agent opencode|claude|codex|gemini|pi] [--dry-run] [--json]`
`nexus skill remove [--agent ...]`
`nexus skill show` prints this guide.

The skill stub only points here; this guide always matches the installed CLI version.
"#;

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum AgentKind {
    #[value(alias = "open-code")]
    Opencode,
    #[value(alias = "claude-code")]
    Claude,
    Codex,
    Gemini,
    #[value(alias = "pi-coding-agent")]
    Pi,
}

impl AgentKind {
    const ALL: [Self; 5] = [
        Self::Opencode,
        Self::Claude,
        Self::Codex,
        Self::Gemini,
        Self::Pi,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::Opencode => "opencode",
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Gemini => "gemini",
            Self::Pi => "pi",
        }
    }

    const fn display(self) -> &'static str {
        match self {
            Self::Opencode => "OpenCode",
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Gemini => "Gemini CLI",
            Self::Pi => "Pi",
        }
    }

    const fn binary(self) -> &'static str {
        match self {
            Self::Opencode => "opencode",
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Gemini => "gemini",
            Self::Pi => "pi",
        }
    }

    const fn integration_kind(self) -> &'static str {
        match self {
            Self::Opencode => "plugin",
            Self::Claude | Self::Codex | Self::Gemini => "hook",
            Self::Pi => "unsupported",
        }
    }

    const fn uses_shared_skill(self) -> bool {
        !matches!(self, Self::Claude)
    }
}

#[derive(Clone, Debug)]
struct AgentDirs {
    home: PathBuf,
    claude: PathBuf,
    codex: PathBuf,
    opencode: PathBuf,
    gemini: PathBuf,
    pi: PathBuf,
}

impl AgentDirs {
    fn from_env() -> Self {
        let home = env::var_os("HOME")
            .or_else(|| env::var_os("USERPROFILE"))
            .map_or_else(|| PathBuf::from("."), PathBuf::from);
        let claude = env_path("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude"));
        let codex = env_path("CODEX_HOME").unwrap_or_else(|| home.join(".codex"));
        let opencode = env_path("OPENCODE_CONFIG_DIR").unwrap_or_else(|| {
            env_path("XDG_CONFIG_HOME")
                .unwrap_or_else(|| home.join(".config"))
                .join("opencode")
        });
        let gemini = home.join(".gemini");
        let pi = env_path("PI_CODING_AGENT_DIR").unwrap_or_else(|| home.join(".pi").join("agent"));
        Self {
            home,
            claude,
            codex,
            opencode,
            gemini,
            pi,
        }
    }

    fn shared_skill(&self) -> PathBuf {
        self.home.join(".agents/skills/nexus/SKILL.md")
    }

    fn skill_path(&self, agent: AgentKind) -> PathBuf {
        if agent.uses_shared_skill() {
            self.shared_skill()
        } else {
            self.claude.join("skills/nexus/SKILL.md")
        }
    }

    fn config_dir(&self, agent: AgentKind) -> &Path {
        match agent {
            AgentKind::Opencode => &self.opencode,
            AgentKind::Claude => &self.claude,
            AgentKind::Codex => &self.codex,
            AgentKind::Gemini => &self.gemini,
            AgentKind::Pi => &self.pi,
        }
    }

    fn hook_path(&self, agent: AgentKind) -> Option<PathBuf> {
        match agent {
            AgentKind::Claude => Some(self.claude.join("settings.json")),
            AgentKind::Codex => Some(self.codex.join("hooks.json")),
            AgentKind::Gemini => Some(self.gemini.join("settings.json")),
            AgentKind::Opencode | AgentKind::Pi => None,
        }
    }

    fn plugin_path(&self, agent: AgentKind) -> Option<PathBuf> {
        match agent {
            AgentKind::Opencode => Some(self.opencode.join("plugins/nexus-agent-state.js")),
            _ => None,
        }
    }
}

fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn binary_in_path(name: &str) -> bool {
    let Some(path) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path).any(|directory| {
        let candidate = directory.join(name);
        candidate.is_file() || (cfg!(windows) && directory.join(format!("{name}.exe")).is_file())
    })
}

fn selected_agents(agents: &[AgentKind]) -> Vec<AgentKind> {
    let mut result = Vec::new();
    if agents.is_empty() {
        return AgentKind::ALL.to_vec();
    }
    for agent in agents {
        if !result.contains(agent) {
            result.push(*agent);
        }
    }
    result
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FileState {
    Current,
    Outdated,
    Missing,
    Foreign,
    Unreadable,
}

impl FileState {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Outdated => "outdated",
            Self::Missing => "missing",
            Self::Foreign => "foreign",
            Self::Unreadable => "unreadable",
        }
    }
}

fn owned_file_state(path: &Path, content: &str) -> FileState {
    match fs::read_to_string(path) {
        Ok(existing) if existing == content => FileState::Current,
        Ok(existing) if existing.contains(OWNER_MARKER) || existing.contains("nexus-stub") => {
            FileState::Outdated
        }
        Ok(_) => FileState::Foreign,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => FileState::Missing,
        Err(_) => FileState::Unreadable,
    }
}

fn hook_state(path: &Path) -> FileState {
    let Ok(raw) = fs::read_to_string(path) else {
        return if path.exists() {
            FileState::Unreadable
        } else {
            FileState::Missing
        };
    };
    let Ok(value) = serde_json::from_str::<Value>(&raw) else {
        return FileState::Unreadable;
    };
    if value_contains_marker(&value) {
        FileState::Current
    } else {
        FileState::Missing
    }
}

fn value_contains_marker(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains(HOOK_MARKER),
        Value::Array(items) => items.iter().any(value_contains_marker),
        Value::Object(map) => map.values().any(value_contains_marker),
        _ => false,
    }
}

fn skill_state(agent: AgentKind, dirs: &AgentDirs) -> FileState {
    owned_file_state(&dirs.skill_path(agent), SKILL_STUB)
}

fn integration_state(agent: AgentKind, dirs: &AgentDirs) -> FileState {
    if let Some(path) = dirs.hook_path(agent) {
        hook_state(&path)
    } else if let Some(path) = dirs.plugin_path(agent) {
        owned_file_state(&path, OPENCODE_PLUGIN)
    } else {
        FileState::Missing
    }
}

fn agent_found(agent: AgentKind, dirs: &AgentDirs) -> bool {
    dirs.config_dir(agent).exists() || binary_in_path(agent.binary())
}

fn ensure_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            CliError::Command(format!("cannot create {}: {error}", parent.display()))
        })?;
    }
    Ok(())
}

fn write_file(path: &Path, content: &str) -> Result<()> {
    ensure_parent(path)?;
    fs::write(path, content)
        .map_err(|error| CliError::Command(format!("cannot write {}: {error}", path.display())))
}

fn write_owned_file(path: &Path, content: &str, force: bool, dry_run: bool) -> Result<String> {
    let state = owned_file_state(path, content);
    match state {
        FileState::Current => Ok(format!("current   {}", path.display())),
        FileState::Outdated | FileState::Missing => {
            if dry_run {
                Ok(format!("would write {}", path.display()))
            } else {
                write_file(path, content)?;
                Ok(format!("installed {}", path.display()))
            }
        }
        FileState::Foreign if force => {
            if dry_run {
                Ok(format!("would replace foreign {}", path.display()))
            } else {
                write_file(path, content)?;
                Ok(format!("replaced  {}", path.display()))
            }
        }
        FileState::Foreign => Err(CliError::Command(format!(
            "{} exists and is not a Nexus skill; pass --force to replace it",
            path.display()
        ))),
        FileState::Unreadable => Err(CliError::Command(format!(
            "{} cannot be read",
            path.display()
        ))),
    }
}

fn hook_command(agent: AgentKind) -> String {
    format!(
        "/bin/sh -c 'nexus __internal session-start --agent {} 2>/dev/null || true'",
        agent.name()
    )
}

fn read_hook_document(path: &Path) -> Result<Value> {
    match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).map_err(|error| {
            CliError::Command(format!(
                "{} is not valid JSON ({error}); refusing to change it",
                path.display()
            ))
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(json!({"hooks": {}})),
        Err(error) => Err(CliError::Command(format!(
            "cannot read {}: {error}",
            path.display()
        ))),
    }
}

fn session_start_entries(root: &mut Value, create: bool) -> Result<Option<&mut Vec<Value>>> {
    let Some(object) = root.as_object_mut() else {
        return Err(CliError::Command(
            "hook configuration must be a JSON object".to_owned(),
        ));
    };
    if !object.contains_key("hooks") {
        if !create {
            return Ok(None);
        }
        object.insert("hooks".to_owned(), json!({}));
    }
    let Some(hooks) = object.get_mut("hooks").and_then(Value::as_object_mut) else {
        return Err(CliError::Command(
            "hook configuration `hooks` must be an object".to_owned(),
        ));
    };
    if !hooks.contains_key("SessionStart") {
        if !create {
            return Ok(None);
        }
        hooks.insert("SessionStart".to_owned(), json!([]));
    }
    let Some(entries) = hooks.get_mut("SessionStart").and_then(Value::as_array_mut) else {
        return Err(CliError::Command(
            "hook configuration `hooks.SessionStart` must be an array".to_owned(),
        ));
    };
    Ok(Some(entries))
}

fn hook_wrapper(agent: AgentKind) -> Value {
    let command = hook_command(agent);
    match agent {
        AgentKind::Gemini => json!({
            "matcher": "*",
            "hooks": [{
                "name": "nexus-session-start",
                "type": "command",
                "command": command,
                "timeout": 5000
            }]
        }),
        AgentKind::Codex => json!({
            "hooks": [{
                "type": "command",
                "command": command,
                "timeout": 5,
                "statusMessage": "Loading Nexus terminal context"
            }]
        }),
        _ => json!({
            "hooks": [{
                "type": "command",
                "command": command,
                "timeout": 5
            }]
        }),
    }
}

fn install_hook(agent: AgentKind, dirs: &AgentDirs, dry_run: bool) -> Result<String> {
    let Some(path) = dirs.hook_path(agent) else {
        return Ok(format!("unsupported {}", agent.display()));
    };
    let mut document = read_hook_document(&path)?;
    if value_contains_marker(&document) {
        return Ok(format!("current   {}", path.display()));
    }
    let Some(entries) = session_start_entries(&mut document, true)? else {
        unreachable!("create=true always creates SessionStart");
    };
    entries.push(hook_wrapper(agent));
    if dry_run {
        return Ok(format!("would add SessionStart hook to {}", path.display()));
    }
    ensure_parent(&path)?;
    let mut text = serde_json::to_string_pretty(&document)
        .map_err(|error| CliError::Command(format!("cannot encode hook JSON: {error}")))?;
    text.push('\n');
    fs::write(&path, text)
        .map_err(|error| CliError::Command(format!("cannot write {}: {error}", path.display())))?;
    Ok(format!("installed {}", path.display()))
}

fn remove_hook(agent: AgentKind, dirs: &AgentDirs, dry_run: bool) -> Result<String> {
    let Some(path) = dirs.hook_path(agent) else {
        return Ok(format!("unsupported {}", agent.display()));
    };
    let Ok(raw) = fs::read_to_string(&path) else {
        return Ok(format!("missing   {}", path.display()));
    };
    let mut document: Value = serde_json::from_str(&raw).map_err(|error| {
        CliError::Command(format!(
            "{} is not valid JSON ({error}); refusing to change it",
            path.display()
        ))
    })?;
    let Some(entries) = session_start_entries(&mut document, false)? else {
        return Ok(format!("missing   {}", path.display()));
    };
    let mut changed = false;
    entries.retain_mut(|entry| {
        if !value_contains_marker(entry) {
            return true;
        }
        changed = true;
        if let Some(hooks) = entry.get_mut("hooks").and_then(Value::as_array_mut) {
            hooks.retain(|hook| !value_contains_marker(hook));
            !hooks.is_empty()
        } else {
            false
        }
    });
    if !changed {
        return Ok(format!("missing   {}", path.display()));
    }
    if dry_run {
        return Ok(format!("would remove Nexus hook from {}", path.display()));
    }
    let mut text = serde_json::to_string_pretty(&document)
        .map_err(|error| CliError::Command(format!("cannot encode hook JSON: {error}")))?;
    text.push('\n');
    fs::write(&path, text)
        .map_err(|error| CliError::Command(format!("cannot write {}: {error}", path.display())))?;
    Ok(format!("removed   {}", path.display()))
}

fn install_plugin(
    agent: AgentKind,
    dirs: &AgentDirs,
    force: bool,
    dry_run: bool,
) -> Result<String> {
    let Some(path) = dirs.plugin_path(agent) else {
        return Ok(format!("unsupported {}", agent.display()));
    };
    write_owned_file(&path, OPENCODE_PLUGIN, force, dry_run)
}

fn remove_owned_file(path: &Path, content: &str, dry_run: bool) -> Result<String> {
    let state = owned_file_state(path, content);
    match state {
        FileState::Current | FileState::Outdated => {
            if dry_run {
                Ok(format!("would remove {}", path.display()))
            } else {
                fs::remove_file(path).map_err(|error| {
                    CliError::Command(format!("cannot remove {}: {error}", path.display()))
                })?;
                Ok(format!("removed   {}", path.display()))
            }
        }
        FileState::Missing => Ok(format!("missing   {}", path.display())),
        FileState::Foreign => Ok(format!("kept foreign {}", path.display())),
        FileState::Unreadable => Ok(format!("unreadable {}", path.display())),
    }
}

#[derive(Debug, Default)]
pub struct SkillOptions {
    pub agents: Vec<AgentKind>,
    pub dry_run: bool,
    pub force: bool,
}

pub fn setup(context: &Context, options: &SkillOptions) -> Result<i32> {
    let dirs = AgentDirs::from_env();
    let agents = selected_agents(&options.agents);
    let mut actions = Vec::new();
    // Preflight hook/plugin files before writing anything, so a malformed user config does not
    // leave a half-installed set of agents.
    for &agent in &agents {
        if let Some(path) = dirs.hook_path(agent) {
            let _ = read_hook_document(&path)?;
        }
        if let Some(path) = dirs.plugin_path(agent)
            && let Some(action) = preflight_owned(&path, OPENCODE_PLUGIN, options.force)?
        {
            actions.push(action);
        }
    }
    let mut shared_done = false;
    for &agent in &agents {
        if agent.uses_shared_skill() {
            if !shared_done {
                actions.push(install_skill_file(
                    &dirs.shared_skill(),
                    options.force,
                    options.dry_run,
                )?);
                shared_done = true;
            }
        } else {
            actions.push(install_skill_file(
                &dirs.skill_path(agent),
                options.force,
                options.dry_run,
            )?);
        }
        if agent == AgentKind::Opencode {
            actions.push(install_plugin(
                agent,
                &dirs,
                options.force,
                options.dry_run,
            )?);
        } else if dirs.hook_path(agent).is_some() {
            actions.push(install_hook(agent, &dirs, options.dry_run)?);
        }
    }
    if context.json {
        context.write_json(&json!({
            "agents": agents.iter().map(|agent| agent.name()).collect::<Vec<_>>(),
            "dry_run": options.dry_run,
            "actions": actions,
        }))?;
    } else {
        for action in actions {
            context.write_text(&format!("{action}\n"))?;
        }
    }
    Ok(0)
}

fn preflight_owned(path: &Path, content: &str, force: bool) -> Result<Option<String>> {
    match owned_file_state(path, content) {
        FileState::Foreign if !force => Err(CliError::Command(format!(
            "{} exists and is not a Nexus skill; pass --force to replace it",
            path.display()
        ))),
        FileState::Unreadable => Err(CliError::Command(format!(
            "{} cannot be read",
            path.display()
        ))),
        _ => Ok(None),
    }
}

fn install_skill_file(path: &Path, force: bool, dry_run: bool) -> Result<String> {
    write_owned_file(path, SKILL_STUB, force, dry_run)
}

pub fn status(context: &Context, agents: &[AgentKind]) -> Result<i32> {
    let dirs = AgentDirs::from_env();
    let agents = selected_agents(agents);
    let rows = agents
        .iter()
        .map(|&agent| {
            let skill_path = dirs.skill_path(agent);
            let skill_state = skill_state(agent, &dirs).as_str();
            let integration = dirs.hook_path(agent).or_else(|| dirs.plugin_path(agent));
            let integration_state =
                if dirs.hook_path(agent).is_some() || dirs.plugin_path(agent).is_some() {
                    integration_state(agent, &dirs).as_str()
                } else {
                    "unsupported"
                };
            json!({
                "agent": agent.name(),
                "found": agent_found(agent, &dirs),
                "skill": {"path": skill_path, "state": skill_state},
                "integration": {
                    "kind": agent.integration_kind(),
                    "path": integration,
                    "state": integration_state,
                }
            })
        })
        .collect::<Vec<_>>();
    if context.json {
        context.write_json(&json!({"agents": rows}))?;
    } else {
        for agent in agents {
            let found = if agent_found(agent, &dirs) {
                "found"
            } else {
                "not found"
            };
            let skill = skill_state(agent, &dirs);
            let mut text = format!(
                "{} ({found})\n  skill  {:<11} {}\n",
                agent.display(),
                skill.as_str(),
                dirs.skill_path(agent).display()
            );
            if let Some(path) = dirs.hook_path(agent) {
                let _ = writeln!(
                    text,
                    "  hook   {:<11} {}",
                    hook_state(&path).as_str(),
                    path.display()
                );
            } else if let Some(path) = dirs.plugin_path(agent) {
                let _ = writeln!(
                    text,
                    "  plugin {:<11} {}",
                    owned_file_state(&path, OPENCODE_PLUGIN).as_str(),
                    path.display()
                );
            } else {
                text.push_str("  hook   unsupported\n");
            }
            context.write_text(&text)?;
        }
    }
    Ok(0)
}

pub fn remove(context: &Context, options: &SkillOptions) -> Result<i32> {
    let dirs = AgentDirs::from_env();
    let explicit = !options.agents.is_empty();
    let agents = selected_agents(&options.agents);
    let mut actions = Vec::new();
    for &agent in &agents {
        if agent == AgentKind::Claude {
            actions.push(remove_owned_file(
                &dirs.skill_path(agent),
                SKILL_STUB,
                options.dry_run,
            )?);
        }
        if let Some(path) = dirs.plugin_path(agent) {
            actions.push(remove_owned_file(&path, OPENCODE_PLUGIN, options.dry_run)?);
        }
        if dirs.hook_path(agent).is_some() {
            actions.push(remove_hook(agent, &dirs, options.dry_run)?);
        }
    }
    // The shared skill is used by OpenCode, Codex, Gemini CLI and Pi. Remove it only when all
    // shared users were selected (or when no specific agent was requested).
    let shared_users = [
        AgentKind::Opencode,
        AgentKind::Codex,
        AgentKind::Gemini,
        AgentKind::Pi,
    ];
    let remove_shared = !explicit || shared_users.iter().all(|agent| agents.contains(agent));
    if remove_shared {
        actions.push(remove_owned_file(
            &dirs.shared_skill(),
            SKILL_STUB,
            options.dry_run,
        )?);
    }
    if context.json {
        context.write_json(&json!({
            "agents": agents.iter().map(|agent| agent.name()).collect::<Vec<_>>(),
            "dry_run": options.dry_run,
            "actions": actions,
        }))?;
    } else {
        for action in actions {
            context.write_text(&format!("{action}\n"))?;
        }
    }
    Ok(0)
}

pub fn show(context: &Context) -> Result<i32> {
    context.write_text(GUIDE)?;
    Ok(0)
}

pub fn session_start(context: &Context, agent: &str) -> Result<i32> {
    let text = session_start_text();
    if agent.eq_ignore_ascii_case("gemini") {
        let payload = json!({
            "hookSpecificOutput": {
                "hookEventName": "SessionStart",
                "additionalContext": text,
            }
        });
        context.write_json(&payload)?;
    } else {
        context.write_text(&text)?;
    }
    Ok(0)
}

fn env_value(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

fn session_start_text() -> String {
    let server = env_value("NEXUS_SERVER").unwrap_or_else(|| "-".to_owned());
    let pane = env_value("NEXUS_PANE_KEY");
    let tab = env_value("NEXUS_TAB_ID").unwrap_or_else(|| "-".to_owned());
    let mut text = String::from("You're running in a Nexus Terminal pane.\n\n");
    let _ = writeln!(text, "NEXUS_SERVER={server}");
    match pane {
        Some(pane) => {
            let _ = writeln!(text, "NEXUS_PANE_KEY={pane}");
            let _ = writeln!(text, "NEXUS_TAB_ID={tab}\n");
            text.push_str(
                "`NEXUS_PANE_KEY` identifies your terminal pane and is set in your shell.\n",
            );
            text.push_str(
                "Nexus CLI commands work on that pane unless you pass `-p`, `-t` or `-s`.\n",
            );
        }
        None => {
            text.push_str(
                "`NEXUS_PANE_KEY` is not set; this shell is not inside a Nexus-owned pane.\n",
            );
        }
    }
    text.push_str(
        "Run `nexus whoami --json` for the resolved server, pane, tab and session.\n\
         The `nexus` skill explains the CLI; run `nexus __internal skill` for the full guide.\n\
         Report your state with `nexus agent report --state working|blocked|done|error|idle --agent <name> --title \"<session title>\"`.\n\
         The report is optional and must never block your task.\n",
    );
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs(home: &Path) -> AgentDirs {
        AgentDirs {
            home: home.to_path_buf(),
            claude: home.join(".claude"),
            codex: home.join(".codex"),
            opencode: home.join(".config/opencode"),
            gemini: home.join(".gemini"),
            pi: home.join(".pi/agent"),
        }
    }

    #[test]
    fn skill_stub_has_front_matter_and_owner_marker() {
        assert!(SKILL_STUB.starts_with("---\nname: nexus\n"));
        assert!(SKILL_STUB.contains(OWNER_MARKER));
        assert!(SKILL_STUB.contains("nexus __internal skill"));
    }

    #[test]
    fn shared_skill_path_is_shared_by_four_agents_and_claude_is_separate() {
        let dirs = dirs(Path::new("/tmp/nexus-test-home"));
        assert_eq!(
            dirs.skill_path(AgentKind::Opencode),
            dirs.skill_path(AgentKind::Codex)
        );
        assert_eq!(
            dirs.skill_path(AgentKind::Gemini),
            dirs.skill_path(AgentKind::Pi)
        );
        assert_eq!(dirs.skill_path(AgentKind::Pi), dirs.shared_skill());
        assert!(
            dirs.skill_path(AgentKind::Claude)
                .starts_with("/tmp/nexus-test-home/.claude")
        );
    }

    #[test]
    fn owned_file_state_distinguishes_current_outdated_foreign_and_missing() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("SKILL.md");
        assert_eq!(owned_file_state(&path, "new"), FileState::Missing);
        fs::write(&path, "foreign").expect("write");
        assert_eq!(owned_file_state(&path, "new"), FileState::Foreign);
        fs::write(&path, format!("old\n{OWNER_MARKER}\n")).expect("write");
        assert_eq!(owned_file_state(&path, "new"), FileState::Outdated);
        fs::write(&path, "new").expect("write");
        assert_eq!(owned_file_state(&path, "new"), FileState::Current);
    }

    #[test]
    fn hook_install_preserves_existing_hooks_and_is_idempotent() {
        let temp = tempfile::tempdir().expect("tempdir");
        let dirs = dirs(temp.path());
        let path = dirs.hook_path(AgentKind::Claude).expect("claude hook");
        ensure_parent(&path).expect("parent");
        fs::write(
            &path,
            r#"{"env":{"A":"1"},"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"other"}]}],"Stop":[]}}"#,
        )
        .expect("write");
        install_hook(AgentKind::Claude, &dirs, false).expect("install");
        install_hook(AgentKind::Claude, &dirs, false).expect("install again");
        let value: Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read")).expect("json");
        assert_eq!(value["env"]["A"], "1");
        assert_eq!(value["hooks"]["Stop"], json!([]));
        let entries = value["hooks"]["SessionStart"].as_array().expect("array");
        assert_eq!(
            entries.len(),
            2,
            "existing entry kept, one Nexus entry added"
        );
        let nexus_entries = entries
            .iter()
            .filter(|entry| value_contains_marker(entry))
            .count();
        assert_eq!(nexus_entries, 1);
        remove_hook(AgentKind::Claude, &dirs, false).expect("remove");
        let value: Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read")).expect("json");
        let entries = value["hooks"]["SessionStart"].as_array().expect("array");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["hooks"][0]["command"], "other");
    }

    #[test]
    fn malformed_hook_json_is_refused_without_writing() {
        let temp = tempfile::tempdir().expect("tempdir");
        let dirs = dirs(temp.path());
        let path = dirs.hook_path(AgentKind::Codex).expect("codex hook");
        ensure_parent(&path).expect("parent");
        fs::write(&path, "{not json").expect("write");
        assert!(install_hook(AgentKind::Codex, &dirs, false).is_err());
        assert_eq!(fs::read_to_string(&path).expect("read"), "{not json");
    }

    #[test]
    fn session_start_context_mentions_reported_state_and_guide() {
        let text = session_start_text();
        assert!(text.contains("nexus __internal skill"));
        assert!(text.contains("nexus agent report"));
        assert!(text.contains("NEXUS_SERVER"));
    }
}
