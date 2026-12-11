//! Optional Lua layer for Nexus Terminal.
//!
//! Iteration 160 starts with the behaviour layer that users actually move between machines: the
//! keymap. `~/.config/nexus/init.lua` (next to `config.toml`) may call `nexus.bind` and
//! `nexus.unbind`; this crate evaluates it once, in a Luau sandbox with a memory, instruction and
//! wall-time budget, and returns ordinary [`nexus_keymap::Binding`] values plus diagnostics.
//!
//! Design rules that keep the layer small and maintainable:
//!
//! - the crate never depends on `nexus-ui`, GPUI or the PTY path;
//! - Lua runs once at startup or on an explicit reload, never per keystroke or per frame;
//! - only the user-owned config file is executed; a project-local `init.lua` is not read;
//! - a malformed entry becomes a diagnostic and costs only that entry; a fatal Lua error leaves
//!   defaults and recorded Settings bindings intact.
//!
//! Iteration 165 adds `nexus.action` and `nexus.invoke`, the Rex relation between the command
//! palette and the Lua config. Startup keeps only action metadata; [`run_action`] evaluates the
//! file again in a fresh bounded VM and calls one action's `run` function, so the app never holds
//! a long-lived Lua state.
//!
//! `nexus.config` data overrides and `nexus.command` are deliberately not part of this layer; they
//! need a two-writer config story that the keymap and actions do not.

use mlua::{Lua, Table, Value, VmState};
use nexus_keymap::{Binding, Diagnostic, KeySequence, Layer};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// A keymap layer produced by one `init.lua` evaluation.
#[derive(Clone, Debug, Default)]
pub struct KeymapLayer {
    pub path: Option<PathBuf>,
    /// The file existed and was evaluated.
    pub loaded: bool,
    /// A syntax/runtime/budget error stopped the script. Bindings collected before the error are
    /// still returned, but the caller must keep the previous layer if it wants an atomic reload.
    pub fatal: bool,
    pub bindings: Vec<Binding>,
    pub actions: Vec<LuaAction>,
    pub diagnostics: Vec<Diagnostic>,
}

impl KeymapLayer {
    #[must_use]
    pub fn lua_binding_count(&self) -> usize {
        self.bindings
            .iter()
            .filter(|binding| binding.kind == nexus_keymap::BindingKind::Bind)
            .count()
    }
}

/// One `nexus.action { ... }` definition from `init.lua`.
///
/// Only the metadata is kept in the startup layer. The `run` function lives in the Lua state and is
/// evaluated on demand by [`run_action`], so the app never holds a long-lived Lua VM.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LuaAction {
    pub name: String,
    pub title: String,
    pub description: String,
    pub category: String,
    pub keywords: Vec<String>,
    pub source: String,
}

/// The result of running one custom action: built-in action ids it queued via `nexus.invoke`, plus
/// an optional string result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionOutcome {
    pub invocations: Vec<String>,
    pub value: Option<String>,
}

/// `init.lua` sits next to `config.toml` in the platform config directory.
#[must_use]
pub fn default_init_path() -> Option<PathBuf> {
    nexus_domain::paths::config_dir().map(|directory| directory.join("init.lua"))
}

/// Evaluate the user's `init.lua` if it exists.
///
/// Missing file: `loaded = false`, no diagnostics. Empty file: `loaded = true`, no bindings.
#[must_use]
pub fn load_default_keymap_layer() -> KeymapLayer {
    default_init_path().map_or_else(
        || {
            let mut layer = KeymapLayer::default();
            layer.diagnostics.push(Diagnostic::error(
                "init.lua",
                "unable to determine the Nexus Terminal configuration directory",
            ));
            layer.fatal = true;
            layer
        },
        |path| load_keymap_layer(&path),
    )
}

/// Evaluate an explicit `init.lua` path. Used by tests and by `nexus config check` later.
#[must_use]
pub fn load_keymap_layer(path: &Path) -> KeymapLayer {
    let mut layer = KeymapLayer {
        path: Some(path.to_path_buf()),
        ..KeymapLayer::default()
    };
    let source = match std::fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return layer,
        Err(error) => {
            layer.loaded = true;
            layer.fatal = true;
            layer.diagnostics.push(Diagnostic::error(
                source_label(path),
                format!("unable to read init.lua: {error}"),
            ));
            return layer;
        }
    };
    layer.loaded = true;
    let source_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("init.lua")
        .to_owned();
    let state = Arc::new(LoaderState::default());
    match evaluate(&source, &source_name, &state) {
        Ok(()) => {}
        Err(error) => {
            layer.fatal = true;
            layer
                .diagnostics
                .push(error_diagnostic(&source_name, &error));
        }
    }
    let (bindings, actions, diagnostics) = state.take();
    layer.bindings = bindings;
    layer.actions = actions;
    layer.diagnostics.extend(diagnostics);
    if layer.diagnostics.len() > MAX_DIAGNOSTICS {
        layer.diagnostics.truncate(MAX_DIAGNOSTICS);
        layer.diagnostics.push(Diagnostic::warning(
            source_name,
            "too many diagnostics; older entries are hidden",
        ));
    }
    layer
}

const MEMORY_LIMIT_BYTES: usize = 32 * 1024 * 1024;
const INSTRUCTION_BUDGET: u64 = 2_000_000;
const WALL_TIME_BUDGET: Duration = Duration::from_millis(500);
const MAX_DIAGNOSTICS: usize = 64;

#[derive(Default)]
struct LoaderState {
    bindings: Mutex<Vec<Binding>>,
    actions: Mutex<Vec<LuaAction>>,
    invocations: Mutex<Vec<String>>,
    diagnostics: Mutex<Vec<Diagnostic>>,
}

impl LoaderState {
    fn bindings(&self) -> std::sync::MutexGuard<'_, Vec<Binding>> {
        self.bindings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn actions(&self) -> std::sync::MutexGuard<'_, Vec<LuaAction>> {
        self.actions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn invocations(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.invocations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn diagnostics(&self) -> std::sync::MutexGuard<'_, Vec<Diagnostic>> {
        self.diagnostics
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn push(&self, diagnostic: Diagnostic) {
        self.diagnostics().push(diagnostic);
    }

    fn take(&self) -> (Vec<Binding>, Vec<LuaAction>, Vec<Diagnostic>) {
        let bindings = std::mem::take(&mut *self.bindings());
        let actions = std::mem::take(&mut *self.actions());
        let diagnostics = std::mem::take(&mut *self.diagnostics());
        (bindings, actions, diagnostics)
    }

    fn take_invocations(&self) -> Vec<String> {
        std::mem::take(&mut *self.invocations())
    }
}

/// Registry slot that holds one `nexus.action` definition table.
fn action_key(name: &str) -> String {
    format!("nexus.action.{name}")
}

fn prepare_lua(source_name: &str, state: &Arc<LoaderState>) -> Result<Lua, mlua::Error> {
    let lua = Lua::new();
    lua.set_memory_limit(MEMORY_LIMIT_BYTES)?;
    install_safe_environment(&lua)?;
    install_api(&lua, source_name, state)?;
    let instructions = Arc::new(AtomicU64::new(0));
    let started = Instant::now();
    let interrupt_instructions = Arc::clone(&instructions);
    lua.set_interrupt(move |_| {
        let current = interrupt_instructions.fetch_add(1, Ordering::Relaxed) + 1;
        if current > INSTRUCTION_BUDGET {
            return Err(mlua::Error::runtime("config instruction budget exceeded"));
        }
        if started.elapsed() > WALL_TIME_BUDGET {
            return Err(mlua::Error::runtime("config wall-time budget exceeded"));
        }
        Ok(VmState::Continue)
    });
    lua.sandbox(true)?;
    Ok(lua)
}

fn evaluate(source: &str, source_name: &str, state: &Arc<LoaderState>) -> Result<(), mlua::Error> {
    let lua = prepare_lua(source_name, state)?;
    lua.load(source).set_name(format!("@{source_name}")).exec()
}

/// Evaluate `init.lua` again and call one `nexus.action` by name.
///
/// The startup layer only keeps action metadata; a fresh bounded Lua VM executes the action on
/// demand. This keeps the app free of a long-lived, non-`Send` Lua state and means an edited
/// `init.lua` is picked up the next time the action runs.
pub fn run_action(path: &Path, name: &str) -> Result<ActionOutcome, String> {
    let source = std::fs::read_to_string(path)
        .map_err(|error| format!("unable to read init.lua: {error}"))?;
    let source_name = source_label(path);
    let state = Arc::new(LoaderState::default());
    let lua = prepare_lua(&source_name, &state).map_err(|error| error.to_string())?;
    lua.load(&source)
        .set_name(format!("@{source_name}"))
        .exec()
        .map_err(|error| error_diagnostic(&source_name, &error).message)?;
    let action: Table = lua
        .named_registry_value(&action_key(name))
        .map_err(|_| format!("no action named \u{201c}{name}\u{201d}"))?;
    let run: mlua::Function = action
        .get("run")
        .map_err(|error| format!("action {name} has no run function: {error}"))?;
    let ctx = lua.create_table().map_err(|error| error.to_string())?;
    ctx.set("origin", "palette")
        .map_err(|error| error.to_string())?;
    let args = lua.create_table().map_err(|error| error.to_string())?;
    let value: Value = run
        .call((ctx, args))
        .map_err(|error| error_diagnostic(&source_name, &error).message)?;
    let value = match value {
        Value::String(value) => Some(
            value
                .to_str()
                .map_err(|error| error.to_string())?
                .to_owned(),
        ),
        _ => None,
    };
    Ok(ActionOutcome {
        invocations: state.take_invocations(),
        value,
    })
}

fn install_safe_environment(lua: &Lua) -> mlua::Result<()> {
    let globals = lua.globals();
    for forbidden in [
        "os",
        "io",
        "package",
        "debug",
        "load",
        "loadstring",
        "loadfile",
        "dofile",
        "require",
        "collectgarbage",
        "print",
    ] {
        globals.set(forbidden, Value::Nil)?;
    }
    Ok(())
}

fn install_api(lua: &Lua, source_name: &str, state: &Arc<LoaderState>) -> mlua::Result<()> {
    let bind_state = Arc::clone(state);
    let bind_source = source_name.to_owned();
    let bind = lua.create_function(
        move |lua, (chord, action, options): (String, String, Option<Table>)| {
            let source = call_site(lua, &bind_source);
            let sequence = match KeySequence::parse(&chord) {
                Ok(sequence) => sequence,
                Err(error) => {
                    bind_state.push(Diagnostic::error(
                        source,
                        format!("\u{201c}{chord}\u{201d} is not a key combination: {error}"),
                    ));
                    return Ok(());
                }
            };
            if action.trim().is_empty() {
                bind_state.push(Diagnostic::error(
                    source,
                    "nexus.bind needs a non-empty action id",
                ));
                return Ok(());
            }
            let mut context = None;
            if let Some(options) = options {
                match options.get::<Value>("context") {
                    Ok(Value::Nil) => {}
                    Ok(Value::String(value)) => match value.to_str() {
                        Ok(value) => context = Some(value.to_owned()),
                        Err(error) => {
                            bind_state.push(Diagnostic::error(
                                source,
                                format!("nexus.bind context is not valid UTF-8: {error}"),
                            ));
                            return Ok(());
                        }
                    },
                    Ok(_) => {
                        bind_state.push(Diagnostic::error(
                            source,
                            "nexus.bind context must be a string",
                        ));
                        return Ok(());
                    }
                    Err(error) => {
                        bind_state.push(Diagnostic::error(
                            source,
                            format!("nexus.bind options are invalid: {error}"),
                        ));
                        return Ok(());
                    }
                }
                let args: Value = options.get("args")?;
                if !matches!(args, Value::Nil) {
                    bind_state.push(Diagnostic::warning(
                        source.clone(),
                        "nexus.bind args are not supported yet and were ignored",
                    ));
                }
            }
            bind_state.bindings().push(Binding::bind(
                action,
                sequence,
                context,
                Layer::Lua,
                source,
            ));
            Ok(())
        },
    )?;

    let unbind_state = Arc::clone(state);
    let unbind_source = source_name.to_owned();
    let unbind = lua.create_function(move |lua, (chord, action): (String, Option<String>)| {
        let source = call_site(lua, &unbind_source);
        let sequence = match KeySequence::parse(&chord) {
            Ok(sequence) => sequence,
            Err(error) => {
                unbind_state.push(Diagnostic::error(
                    source,
                    format!("\u{201c}{chord}\u{201d} is not a key combination: {error}"),
                ));
                return Ok(());
            }
        };
        unbind_state
            .bindings()
            .push(Binding::unbind(sequence, action, None, Layer::Lua, source));
        Ok(())
    })?;

    let action_state = Arc::clone(state);
    let action_source = source_name.to_owned();
    let action = lua.create_function(move |lua, definition: Table| {
        let source = call_site(lua, &action_source);
        let Ok(name) = definition.get::<String>("name") else {
            action_state.push(Diagnostic::error(
                source,
                "nexus.action needs a string name",
            ));
            return Ok(());
        };
        if name.is_empty()
            || !name
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
        {
            action_state.push(Diagnostic::error(
                source,
                "nexus.action name must use lowercase letters, digits and underscores only",
            ));
            return Ok(());
        }
        let title: String = match definition.get::<String>("title") {
            Ok(title) if !title.trim().is_empty() => title,
            _ => {
                action_state.push(Diagnostic::error(
                    source,
                    "nexus.action needs a non-empty title",
                ));
                return Ok(());
            }
        };
        // The definition is stored whole below, so only its type is checked here.
        if definition.get::<mlua::Function>("run").is_err() {
            action_state.push(Diagnostic::error(
                source,
                "nexus.action needs a run function",
            ));
            return Ok(());
        }
        let description = definition
            .get::<Option<String>>("description")
            .ok()
            .flatten()
            .unwrap_or_default();
        let category = definition
            .get::<Option<String>>("category")
            .ok()
            .flatten()
            .unwrap_or_else(|| "Actions".to_owned());
        let keywords = definition
            .get::<Option<Vec<String>>>("keywords")
            .ok()
            .flatten()
            .unwrap_or_default();
        if let Ok(Value::Table(_)) = definition.get::<Value>("args") {
            action_state.push(Diagnostic::warning(
                source.clone(),
                "nexus.action args are not supported yet and were ignored",
            ));
        }
        let mut actions = action_state.actions();
        if actions.iter().any(|action| action.name == name) {
            action_state.push(Diagnostic::warning(
                source.clone(),
                format!("nexus.action \u{201c}{name}\u{201d} is defined twice; the later definition wins"),
            ));
            actions.retain(|action| action.name != name);
        }
        actions.push(LuaAction {
            name: name.clone(),
            title,
            description,
            category,
            keywords,
            source,
        });
        // The global table is frozen by `lua.sandbox(true)`, so the definition lives in the
        // registry instead; `run_action` reads it back from there.
        lua.set_named_registry_value(&action_key(&name), definition)?;
        Ok(())
    })?;

    let invoke_state = Arc::clone(state);
    let invoke = lua.create_function(move |_, action: String| {
        if !action.trim().is_empty() {
            invoke_state.invocations().push(action);
        }
        Ok(())
    })?;

    let nexus = lua.create_table()?;
    nexus.set("bind", bind)?;
    nexus.set("unbind", unbind)?;
    nexus.set("action", action)?;
    nexus.set("invoke", invoke)?;
    nexus.set("platform", std::env::consts::OS)?;
    nexus.set("version", env!("CARGO_PKG_VERSION"))?;
    lua.globals().set("nexus", nexus)?;
    Ok(())
}

fn debug_line(debug: &mlua::Debug<'_>) -> Option<usize> {
    debug.current_line()
}

/// The source of a binding created from Lua. `inspect_stack` points at the Lua call site inside the
/// callback; fall back to the chunk name when line information is unavailable.
fn call_site(lua: &Lua, source_name: &str) -> String {
    for level in 1..=3 {
        let line = lua.inspect_stack(level, debug_line);
        if let Some(line) = line.flatten().filter(|line| *line > 0) {
            return format!("{source_name}:{line}");
        }
    }
    source_name.to_owned()
}

fn source_label(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("init.lua")
        .to_owned()
}

fn error_diagnostic(source_name: &str, error: &mlua::Error) -> Diagnostic {
    let message = error.to_string();
    let (source, message) = split_lua_error(source_name, &message);
    let diagnostic = Diagnostic::error(source, message);
    if error_text_contains(&error.to_string(), "budget") {
        diagnostic.with_hint("The config script must finish quickly; check for an infinite loop.")
    } else {
        diagnostic
    }
}

fn error_text_contains(message: &str, needle: &str) -> bool {
    message.to_ascii_lowercase().contains(needle)
}

/// Turn `runtime error: init.lua:7: message` into `init.lua:7` + `message` without pulling in a
/// regex dependency for one prefix.
fn split_lua_error(source_name: &str, message: &str) -> (String, String) {
    let trimmed = message
        .trim()
        .strip_prefix("runtime error: ")
        .or_else(|| message.trim().strip_prefix("syntax error: "))
        .unwrap_or(message.trim());
    // Only the first line carries `source:line: message`; the rest is a traceback that would
    // otherwise hide the actual reason (a Rust callback error has no position of its own).
    let first_line = trimmed.lines().next().unwrap_or(trimmed).trim();
    if let Some(position) = first_line.find(source_name) {
        let after = &first_line[position + source_name.len()..];
        let after = after.strip_prefix("\"]").unwrap_or(after);
        let after = after.strip_prefix(':').unwrap_or(after);
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() {
            let rest = after[digits.len()..].trim_start_matches(':').trim();
            if !rest.is_empty() {
                return (format!("{source_name}:{digits}"), rest.to_owned());
            }
        }
    }
    (source_name.to_owned(), first_line.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_lua(dir: &tempfile::TempDir, source: &str) -> PathBuf {
        let path = dir.path().join("init.lua");
        std::fs::write(&path, source).expect("write fixture");
        path
    }

    #[test]
    fn missing_file_is_not_an_error() {
        let layer = load_keymap_layer(Path::new("/nonexistent/nexus/init.lua"));
        assert!(!layer.loaded);
        assert!(!layer.fatal);
        assert!(layer.bindings.is_empty());
        assert!(layer.diagnostics.is_empty());
    }

    #[test]
    fn binds_sequences_contexts_and_unbinds_with_line_sources() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(
            &dir,
            r#"
nexus.bind("cmd+k", "session-switcher")
nexus.bind("ctrl+b>n", "next-tab", { context = "NexusWorkspace" })
nexus.unbind("cmd-w", "close-tab")
"#,
        );
        let layer = load_keymap_layer(&path);
        assert!(layer.loaded);
        assert!(!layer.fatal, "{:?}", layer.diagnostics);
        assert_eq!(layer.bindings.len(), 3);
        assert_eq!(
            layer.bindings[0].action.as_deref(),
            Some("session-switcher")
        );
        assert!(
            layer.bindings[0].source.ends_with('2'),
            "{:?}",
            layer.bindings[0]
        );
        assert_eq!(layer.bindings[1].sequence.display(), "ctrl+b > n");
        assert_eq!(layer.bindings[1].context.as_deref(), Some("NexusWorkspace"));
        assert_eq!(layer.bindings[2].kind, nexus_keymap::BindingKind::Unbind);
        assert_eq!(layer.bindings[2].source, "init.lua:4");
    }

    #[test]
    fn syntax_error_names_the_file_and_line_and_is_fatal() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(&dir, "nexus.bind(\"cmd+k\",\n");
        let layer = load_keymap_layer(&path);
        assert!(layer.fatal);
        let diagnostic = layer.diagnostics.first().expect("diagnostic");
        assert!(diagnostic.source.starts_with("init.lua:"), "{diagnostic:?}");
    }

    #[test]
    fn bad_entry_becomes_a_diagnostic_and_costs_only_that_entry() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(
            &dir,
            r#"
nexus.bind("ctrl", "new-tab")
nexus.bind("cmd+k", "session-switcher")
"#,
        );
        let layer = load_keymap_layer(&path);
        assert!(!layer.fatal);
        assert_eq!(layer.bindings.len(), 1);
        assert_eq!(layer.diagnostics.len(), 1);
        assert!(
            layer.diagnostics[0]
                .message
                .contains("not a key combination")
        );
    }

    #[test]
    fn a_non_string_context_costs_only_that_binding() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(
            &dir,
            r#"
nexus.bind("cmd+k", "session-switcher", { context = 42 })
nexus.bind("cmd+j", "new-tab")
"#,
        );
        let layer = load_keymap_layer(&path);
        assert!(!layer.fatal);
        assert_eq!(layer.bindings.len(), 1);
        assert_eq!(layer.diagnostics.len(), 1);
        assert!(
            layer.diagnostics[0]
                .message
                .contains("context must be a string")
        );
    }

    #[test]
    fn args_are_reported_as_unsupported_instead_of_silently_dropped() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(
            &dir,
            r#"nexus.bind("cmd+k", "new-tab", { args = { direction = "right" } })"#,
        );
        let layer = load_keymap_layer(&path);
        assert_eq!(layer.bindings.len(), 1);
        assert_eq!(layer.diagnostics.len(), 1);
        assert!(layer.diagnostics[0].message.contains("args"));
    }

    #[test]
    fn os_io_and_require_are_not_available() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(
            &dir,
            "if os ~= nil or io ~= nil or require ~= nil then\n  error(\"leak\")\nend",
        );
        let layer = load_keymap_layer(&path);
        assert!(!layer.fatal, "{:?}", layer.diagnostics);
    }

    #[test]
    fn an_infinite_loop_hits_the_instruction_budget() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(&dir, "while true do end");
        let layer = load_keymap_layer(&path);
        assert!(layer.fatal);
        assert!(
            layer
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.message.to_ascii_lowercase().contains("budget")),
            "{:?}",
            layer.diagnostics
        );
    }

    #[test]
    fn actions_keep_metadata_and_defaults() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(
            &dir,
            r#"
nexus.action {
    name = "open_docs",
    title = "Open Docs",
    description = "Open the Nexus documentation",
    category = "Web",
    keywords = { "docs", "help" },
    run = function(ctx, args) return "opened" end,
}
nexus.action {
    name = "plain",
    title = "Plain",
    run = function() end,
}
"#,
        );
        let layer = load_keymap_layer(&path);
        assert!(layer.loaded);
        assert!(!layer.fatal, "{:?}", layer.diagnostics);
        assert!(layer.diagnostics.is_empty(), "{:?}", layer.diagnostics);
        assert_eq!(layer.actions.len(), 2);
        let docs = &layer.actions[0];
        assert_eq!(docs.name, "open_docs");
        assert_eq!(docs.title, "Open Docs");
        assert_eq!(docs.description, "Open the Nexus documentation");
        assert_eq!(docs.category, "Web");
        assert_eq!(docs.keywords, vec!["docs".to_owned(), "help".to_owned()]);
        assert_eq!(docs.source, "init.lua:2");
        let plain = &layer.actions[1];
        assert_eq!(plain.category, "Actions");
        assert!(plain.description.is_empty());
        assert!(plain.keywords.is_empty());
    }

    #[test]
    fn actions_reject_invalid_names_and_missing_fields() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(
            &dir,
            r#"
nexus.action { name = "Bad Name", title = "Bad", run = function() end }
nexus.action { title = "No Name", run = function() end }
nexus.action { name = "no_title", run = function() end }
nexus.action { name = "no_run", title = "No Run" }
"#,
        );
        let layer = load_keymap_layer(&path);
        assert!(layer.loaded);
        assert!(!layer.fatal);
        assert!(layer.actions.is_empty());
        let messages: Vec<&str> = layer
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.as_str())
            .collect();
        assert!(messages.iter().any(|message| message.contains("lowercase")));
        assert!(
            messages
                .iter()
                .any(|message| message.contains("string name"))
        );
        assert!(messages.iter().any(|message| message.contains("title")));
        assert!(
            messages
                .iter()
                .any(|message| message.contains("run function"))
        );
    }

    #[test]
    fn duplicate_action_names_keep_the_later_definition() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(
            &dir,
            r#"
nexus.action { name = "same", title = "First", run = function() end }
nexus.action { name = "same", title = "Second", run = function() end }
"#,
        );
        let layer = load_keymap_layer(&path);
        assert_eq!(layer.actions.len(), 1);
        assert_eq!(layer.actions[0].title, "Second");
        assert!(
            layer
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.message.contains("defined twice"))
        );
    }

    #[test]
    fn action_args_are_reported_as_unsupported() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(
            &dir,
            r#"nexus.action { name = "with_args", title = "With Args", args = { one = "1" }, run = function() end }"#,
        );
        let layer = load_keymap_layer(&path);
        assert_eq!(layer.actions.len(), 1);
        assert!(
            layer
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.message.contains("args"))
        );
    }

    #[test]
    fn run_action_executes_the_lua_function_and_collects_invocations() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(
            &dir,
            r#"
nexus.action {
    name = "split_and_focus",
    title = "Split and Focus",
    run = function(ctx, args)
        nexus.invoke("split-right")
        nexus.invoke("focus-pane-right")
        return ctx.origin .. ":done"
    end,
}
nexus.action {
    name = "silent",
    title = "Silent",
    run = function() end,
}
"#,
        );
        let outcome = run_action(&path, "split_and_focus").expect("action runs");
        assert_eq!(
            outcome.invocations,
            vec!["split-right".to_owned(), "focus-pane-right".to_owned()]
        );
        assert_eq!(outcome.value.as_deref(), Some("palette:done"));
        let silent = run_action(&path, "silent").expect("silent action runs");
        assert!(silent.invocations.is_empty());
        assert_eq!(silent.value, None);
    }

    #[test]
    fn run_action_reports_missing_actions_and_lua_errors() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(
            &dir,
            r#"nexus.action { name = "boom", title = "Boom", run = function() error("kaboom") end }"#,
        );
        let missing = run_action(&path, "nope").expect_err("missing action");
        assert!(missing.contains("no action named"), "{missing}");
        let failed = run_action(&path, "boom").expect_err("failing action");
        assert!(failed.contains("kaboom"), "{failed}");
    }

    #[test]
    fn empty_file_loads_without_bindings() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(&dir, "");
        let layer = load_keymap_layer(&path);
        assert!(layer.loaded);
        assert!(!layer.fatal);
        assert!(layer.bindings.is_empty());
    }
}
