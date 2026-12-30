//! Process-wide shortcut runtime: resolve the built-in defaults, the optional Lua layer and the
//! recorded Settings overrides into the GPUI keymap.
//!
//! The runtime is installed once during `actions::init`. Settings asks `current()` for provenance
//! and diagnostics, and calls `refresh` after a recorded change or `reload` after editing
//! `init.lua`. Nothing here runs in the input or render hot path.

use crate::actions::{SHORTCUTS, settings_entry_bindings, shortcut_display, shortcut_spec};
use gpui::App;
use nexus_keymap::{
    Binding, Diagnostic, KeySequence, Layer, Resolution, ResolvedBinding, Severity,
};
#[cfg(feature = "lua-config")]
use std::path::Path;
use std::{
    collections::{BTreeMap, HashSet},
    sync::{Mutex, OnceLock},
};

#[derive(Clone, Debug, Default)]
pub struct KeymapRuntime {
    pub resolution: Resolution,
    pub diagnostics: Vec<Diagnostic>,
    lua_bindings: Vec<Binding>,
    lua_actions: Vec<CustomAction>,
    lua_diagnostics: Vec<Diagnostic>,
    lua_loaded: bool,
    lua_fatal: bool,
}

impl KeymapRuntime {
    #[must_use]
    pub fn lua_loaded(&self) -> bool {
        self.lua_loaded
    }

    #[must_use]
    pub fn lua_fatal(&self) -> bool {
        self.lua_fatal
    }

    #[must_use]
    pub fn lua_binding_count(&self) -> usize {
        self.resolution
            .bindings
            .iter()
            .filter(|binding| binding.layer == Layer::Lua)
            .count()
    }

    #[must_use]
    pub fn has_lua_binding(&self, action: &str) -> bool {
        self.resolution.has_layer(action, Layer::Lua)
    }

    #[must_use]
    pub fn is_recorded(&self, action: &str) -> bool {
        self.resolution.has_layer(action, Layer::Recorded)
    }

    /// The row chord plus its provenance. `None` means the action has no binding left (an
    /// `nexus.unbind` removed the default and nothing recorded a replacement).
    #[must_use]
    pub fn primary(&self, action: &str, context: &str) -> Option<&ResolvedBinding> {
        self.resolution.primary_for(action, context)
    }

    /// The `nexus.action` entries the palette offers, in definition order.
    #[must_use]
    pub fn lua_actions(&self) -> &[CustomAction] {
        &self.lua_actions
    }

    #[must_use]
    pub fn diagnostics_for_display(&self) -> Vec<&Diagnostic> {
        self.diagnostics.iter().take(8).collect()
    }
}

/// One custom action from `init.lua` as the palette sees it: metadata only. The `run` function is
/// evaluated on demand by [`run_custom_action`], never at startup.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomAction {
    pub name: String,
    pub title: String,
    pub description: String,
    pub category: String,
    pub keywords: Vec<String>,
    pub source: String,
}

/// What one custom action asked the app to do: built-in command ids it queued with
/// `nexus.invoke`, plus the optional string the Lua function returned.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomActionOutcome {
    pub invocations: Vec<String>,
    pub value: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct LuaLayer {
    bindings: Vec<Binding>,
    actions: Vec<CustomAction>,
    diagnostics: Vec<Diagnostic>,
    loaded: bool,
    fatal: bool,
}

#[must_use]
pub fn lua_supported() -> bool {
    cfg!(feature = "lua-config")
}

/// Install the initial keymap and remember it for Settings.
pub fn init(cx: &mut App, overrides: &BTreeMap<String, String>) {
    let lua = load_lua_layer();
    let runtime = resolve_runtime(overrides, lua);
    install(cx, &runtime);
    store(runtime);
}

/// Re-resolve with the already-loaded Lua layer. Used after a recorded Settings change.
pub fn refresh(cx: &mut App, overrides: &BTreeMap<String, String>) -> KeymapRuntime {
    let previous = current();
    let lua = LuaLayer {
        bindings: previous.lua_bindings,
        actions: previous.lua_actions,
        diagnostics: previous.lua_diagnostics,
        loaded: previous.lua_loaded,
        fatal: previous.lua_fatal,
    };
    let runtime = resolve_runtime(overrides, lua);
    install(cx, &runtime);
    store(runtime.clone());
    runtime
}

/// Re-evaluate `init.lua`, then install. A fatal error keeps the previous Lua layer so a typo in a
/// half-saved file cannot wipe working bindings; the diagnostics still point at the error.
pub fn reload(cx: &mut App, overrides: &BTreeMap<String, String>) -> KeymapRuntime {
    let previous = current();
    let mut lua = load_lua_layer();
    if lua.fatal {
        if !previous.lua_bindings.is_empty() {
            lua.bindings = previous.lua_bindings;
        }
        lua.actions = previous.lua_actions;
    }
    let runtime = resolve_runtime(overrides, lua);
    install(cx, &runtime);
    store(runtime.clone());
    runtime
}

#[must_use]
pub fn current() -> KeymapRuntime {
    RUNTIME
        .get_or_init(|| Mutex::new(KeymapRuntime::default()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// The Settings row text for a resolved binding: a single chord uses the platform glyphs, a
/// sequence shows each step with a space.
#[must_use]
pub fn display_binding(binding: &ResolvedBinding) -> String {
    if binding.sequence.is_single_chord() {
        shortcut_display(&binding.sequence.to_gpui())
    } else {
        binding
            .sequence
            .0
            .iter()
            .map(|chord| shortcut_display(&chord.to_gpui()))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn install(cx: &mut App, runtime: &KeymapRuntime) {
    let owned = SHORTCUTS
        .iter()
        .map(crate::actions::ShortcutSpec::action_name)
        .collect::<HashSet<_>>();
    let retained = {
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        keymap
            .bindings()
            .filter(|binding| !owned.contains(binding.action().name()))
            .cloned()
            .collect::<Vec<_>>()
    };
    cx.clear_key_bindings();
    cx.bind_keys(retained);
    let mut bindings = Vec::with_capacity(runtime.resolution.bindings.len());
    for resolved in &runtime.resolution.bindings {
        let Some(spec) = shortcut_spec(&resolved.action) else {
            continue;
        };
        if let Some(binding) = spec.binding_in_context(
            &resolved.sequence.to_gpui(),
            resolved.context.as_deref(),
            cx,
        ) {
            bindings.push(binding);
        }
    }
    cx.bind_keys(bindings);
    // The clearing pass drops every `OpenSettings` binding; add the punctuation chords back last
    // so they keep the highest precedence after a live change.
    cx.bind_keys(settings_entry_bindings());
}

fn resolve_runtime(overrides: &BTreeMap<String, String>, lua: LuaLayer) -> KeymapRuntime {
    let known = SHORTCUTS
        .iter()
        .map(|spec| spec.id.to_owned())
        .collect::<HashSet<_>>();
    let defaults = default_bindings();
    let recorded = recorded_bindings(overrides);
    let mut layers = Vec::with_capacity(lua.bindings.len() + recorded.len());
    layers.extend(lua.bindings.clone());
    layers.extend(recorded);
    let mut resolution = nexus_keymap::resolve(&defaults, &layers, &known);
    let lua_diagnostics = lua.diagnostics.clone();
    let mut diagnostics = lua.diagnostics;
    diagnostics.append(&mut resolution.diagnostics);
    validate_gpui_bindings(&mut resolution, &mut diagnostics);
    KeymapRuntime {
        resolution,
        diagnostics,
        lua_bindings: lua.bindings,
        lua_actions: lua.actions,
        lua_diagnostics,
        lua_loaded: lua.loaded,
        lua_fatal: lua.fatal,
    }
}

fn validate_gpui_bindings(resolution: &mut Resolution, diagnostics: &mut Vec<Diagnostic>) {
    resolution.bindings.retain(|binding| {
        let chord = binding.sequence.to_gpui();
        let chord_ok = binding.sequence.0.iter().all(|chord| {
            gpui::Keystroke::parse_with_os(&chord.to_gpui(), crate::host_os()).is_ok()
        });
        if !chord_ok {
            diagnostics.push(Diagnostic::error(
                binding.source.clone(),
                format!("\u{201c}{chord}\u{201d} is not a key combination GPUI understands"),
            ));
            return false;
        }
        if let Some(context) = &binding.context
            && !known_context(context)
        {
            diagnostics.push(Diagnostic::error(
                binding.source.clone(),
                format!("unknown key context \u{201c}{context}\u{201d}"),
            ));
            return false;
        }
        if cfg!(target_os = "macos") && binding.sequence.is_single_chord() {
            let chord = &binding.sequence.0[0];
            if chord.modifiers.contains(nexus_keymap::Modifiers::CMD)
                && matches!(
                    chord.key.as_str(),
                    "q" | "h" | "m" | "space" | "tab" | "`" | "3" | "4" | "5"
                )
            {
                diagnostics.push(Diagnostic::warning(
                    binding.source.clone(),
                    format!("{} is reserved by macOS", chord.display()),
                ));
            }
        }
        true
    });
}

fn known_context(context: &str) -> bool {
    matches!(
        context,
        "NexusWorkspace"
            | "NexusPrompt"
            | "NexusOverlay"
            | "NexusOverlay && Input"
            | "NexusPane"
            | "NexusTimelineSelection"
            | "NexusForegroundProcess"
            | "NexusBusyPrompt"
            | "NexusWorkspaceSearchOverlay"
    )
}

fn default_bindings() -> Vec<Binding> {
    let mut bindings = Vec::with_capacity(SHORTCUTS.len());
    for spec in SHORTCUTS {
        match KeySequence::parse(spec.default_chord) {
            Ok(sequence) => bindings.push(Binding::bind(
                spec.id,
                sequence,
                Some(spec.context.to_owned()),
                Layer::Default,
                "default",
            )),
            Err(error) => {
                tracing::warn!(
                    shortcut = spec.id,
                    chord = spec.default_chord,
                    %error,
                    "built-in shortcut could not be parsed"
                );
            }
        }
    }
    bindings
}

fn recorded_bindings(overrides: &BTreeMap<String, String>) -> Vec<Binding> {
    let mut bindings = Vec::with_capacity(overrides.len());
    for (id, chord) in overrides {
        let Some(spec) = shortcut_spec(id) else {
            continue;
        };
        match KeySequence::parse(chord) {
            Ok(sequence) => bindings.push(Binding::bind(
                id,
                sequence,
                Some(spec.context.to_owned()),
                Layer::Recorded,
                "settings",
            )),
            Err(error) => tracing::warn!(shortcut = id, chord, %error, "recorded shortcut ignored"),
        }
    }
    bindings
}

#[cfg(feature = "lua-config")]
fn load_lua_layer() -> LuaLayer {
    let layer = nexus_config::load_default_keymap_layer();
    LuaLayer {
        bindings: layer.bindings,
        actions: layer.actions.into_iter().map(custom_action).collect(),
        diagnostics: layer.diagnostics,
        loaded: layer.loaded,
        fatal: layer.fatal,
    }
}

#[cfg(feature = "lua-config")]
fn custom_action(action: nexus_config::LuaAction) -> CustomAction {
    CustomAction {
        name: action.name,
        title: action.title,
        description: action.description,
        category: action.category,
        keywords: action.keywords,
        source: action.source,
    }
}

/// Run one `nexus.action` from the user's `init.lua`.
///
/// The file is re-evaluated in a fresh bounded Lua VM on every run, so an edited action takes
/// effect without restarting the app and no long-lived Lua state is kept in the UI process.
pub fn run_custom_action(name: &str) -> Result<CustomActionOutcome, String> {
    #[cfg(feature = "lua-config")]
    {
        let path = nexus_config::default_init_path()
            .ok_or_else(|| "unable to locate init.lua".to_owned())?;
        run_custom_action_at(&path, name)
    }
    #[cfg(not(feature = "lua-config"))]
    {
        let _ = name;
        Err("Lua config support is not compiled into this build".to_owned())
    }
}

/// [`run_custom_action`] against an explicit `init.lua`; used by tests.
#[cfg(feature = "lua-config")]
pub fn run_custom_action_at(path: &Path, name: &str) -> Result<CustomActionOutcome, String> {
    let outcome = nexus_config::run_action(path, name)?;
    Ok(CustomActionOutcome {
        invocations: outcome.invocations,
        value: outcome.value,
    })
}

#[cfg(not(feature = "lua-config"))]
fn load_lua_layer() -> LuaLayer {
    LuaLayer::default()
}

static RUNTIME: OnceLock<Mutex<KeymapRuntime>> = OnceLock::new();

fn store(runtime: KeymapRuntime) {
    *RUNTIME
        .get_or_init(|| Mutex::new(KeymapRuntime::default()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = runtime;
}

/// A warning/error row for the Settings banner.
#[must_use]
pub fn diagnostic_label(diagnostic: &Diagnostic) -> String {
    let severity = match diagnostic.severity {
        Severity::Error => "Error",
        Severity::Warning => "Warning",
    };
    if diagnostic.source.is_empty() {
        format!("{severity}: {}", diagnostic.message)
    } else {
        format!(
            "{severity} · {} · {}",
            diagnostic.source, diagnostic.message
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overrides(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(id, chord)| ((*id).to_owned(), (*chord).to_owned()))
            .collect()
    }

    #[test]
    fn defaults_resolve_to_the_current_spec_table() {
        let runtime = resolve_runtime(&BTreeMap::new(), LuaLayer::default());
        assert_eq!(runtime.resolution.bindings.len(), SHORTCUTS.len());
        assert!(runtime.diagnostics.is_empty());
        let split = runtime
            .primary("split-right", "NexusWorkspace")
            .expect("split-right");
        assert_eq!(split.layer, Layer::Default);
    }

    #[test]
    fn recorded_binding_wins_over_a_lua_binding() {
        let lua = LuaLayer {
            bindings: vec![Binding::bind(
                "split-right",
                KeySequence::parse("ctrl+alt+r").expect("chord"),
                Some("NexusWorkspace".to_owned()),
                Layer::Lua,
                "init.lua:4",
            )],
            loaded: true,
            ..LuaLayer::default()
        };
        let runtime = resolve_runtime(&overrides(&[("split-right", "cmd-alt-r")]), lua);
        let primary = runtime
            .primary("split-right", "NexusWorkspace")
            .expect("primary");
        assert_eq!(primary.layer, Layer::Recorded);
        assert_eq!(primary.source, "settings");
        assert!(runtime.has_lua_binding("split-right"));
    }

    #[test]
    fn lua_unbind_removes_the_default_and_is_visible_in_settings() {
        // The spec table owns the platform default (`cmd-d` on macOS, `ctrl-d` elsewhere).
        let default_chord = shortcut_spec("split-right")
            .expect("split-right spec")
            .default_chord;
        let lua = LuaLayer {
            bindings: vec![Binding::unbind(
                KeySequence::parse(default_chord).expect("chord"),
                None,
                None,
                Layer::Lua,
                "init.lua:2",
            )],
            loaded: true,
            ..LuaLayer::default()
        };
        let runtime = resolve_runtime(&BTreeMap::new(), lua);
        assert!(runtime.primary("split-right", "NexusWorkspace").is_none());
    }

    #[test]
    fn unknown_recorded_id_is_skipped_without_touching_defaults() {
        let runtime = resolve_runtime(
            &overrides(&[("removed-action", "cmd-y")]),
            LuaLayer::default(),
        );
        assert_eq!(runtime.resolution.bindings.len(), SHORTCUTS.len());
    }

    #[test]
    fn lua_actions_reach_the_runtime() {
        let lua = LuaLayer {
            actions: vec![CustomAction {
                name: "open_docs".to_owned(),
                title: "Open Docs".to_owned(),
                description: "Open the documentation".to_owned(),
                category: "Web".to_owned(),
                keywords: vec!["docs".to_owned()],
                source: "init.lua:3".to_owned(),
            }],
            loaded: true,
            ..LuaLayer::default()
        };
        let runtime = resolve_runtime(&BTreeMap::new(), lua);
        assert_eq!(runtime.lua_actions().len(), 1);
        assert_eq!(runtime.lua_actions()[0].title, "Open Docs");
    }

    #[cfg(feature = "lua-config")]
    #[test]
    fn run_custom_action_at_runs_a_temp_init_lua() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("init.lua");
        std::fs::write(
            &path,
            r#"
nexus.action {
    name = "split_twice",
    title = "Split Twice",
    run = function()
        nexus.invoke("split-right")
        nexus.invoke("split-down")
        return "done"
    end,
}
"#,
        )
        .expect("write init.lua");
        let outcome = run_custom_action_at(&path, "split_twice").expect("action runs");
        assert_eq!(
            outcome.invocations,
            vec!["split-right".to_owned(), "split-down".to_owned()]
        );
        assert_eq!(outcome.value.as_deref(), Some("done"));
        assert!(run_custom_action_at(&path, "missing").is_err());
    }

    #[test]
    fn diagnostics_display_source_and_severity() {
        let diagnostic = Diagnostic::error("init.lua:7", "unknown action");
        assert_eq!(
            diagnostic_label(&diagnostic),
            "Error · init.lua:7 · unknown action"
        );
    }

    #[test]
    fn an_unknown_context_is_dropped_with_a_diagnostic() {
        let lua = LuaLayer {
            bindings: vec![Binding::bind(
                "split-right",
                KeySequence::parse("ctrl+alt+r").expect("chord"),
                Some("NexusNowhere".to_owned()),
                Layer::Lua,
                "init.lua:9",
            )],
            loaded: true,
            ..LuaLayer::default()
        };
        let runtime = resolve_runtime(&BTreeMap::new(), lua);
        assert!(runtime.diagnostics.iter().any(|diagnostic| {
            diagnostic.source == "init.lua:9" && diagnostic.message.contains("context")
        }));
    }
}
