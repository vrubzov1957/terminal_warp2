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
//! `nexus.config` data overrides and `nexus.command` are deliberately not part of this first
//! stage; they need a two-writer config story that the keymap does not.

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
    let (bindings, diagnostics) = state.take();
    layer.bindings = bindings;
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
    diagnostics: Mutex<Vec<Diagnostic>>,
}

impl LoaderState {
    fn bindings(&self) -> std::sync::MutexGuard<'_, Vec<Binding>> {
        self.bindings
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

    fn take(&self) -> (Vec<Binding>, Vec<Diagnostic>) {
        let bindings = std::mem::take(&mut *self.bindings());
        let diagnostics = std::mem::take(&mut *self.diagnostics());
        (bindings, diagnostics)
    }
}

fn evaluate(source: &str, source_name: &str, state: &Arc<LoaderState>) -> Result<(), mlua::Error> {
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
    lua.load(source).set_name(format!("@{source_name}")).exec()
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

    let nexus = lua.create_table()?;
    nexus.set("bind", bind)?;
    nexus.set("unbind", unbind)?;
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
    let marker = source_name;
    if let Some(position) = trimmed.find(marker) {
        let after = &trimmed[position + marker.len()..];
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
    (source_name.to_owned(), trimmed.to_owned())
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
    fn empty_file_loads_without_bindings() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_lua(&dir, "");
        let layer = load_keymap_layer(&path);
        assert!(layer.loaded);
        assert!(!layer.fatal);
        assert!(layer.bindings.is_empty());
    }
}
