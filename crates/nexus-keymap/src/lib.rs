//! Pure keymap model for Nexus Terminal.
//!
//! This crate knows chords, key sequences, layers, provenance and the rules that turn the
//! built-in defaults, an optional `init.lua` layer and recorded Settings overrides into one
//! resolved keymap. It deliberately has no dependency on GPUI, `mlua`, TOML or the UI: those
//! layers convert their data into [`Binding`] values and let [`resolve`] answer the questions
//! both the keymap installer and the Settings screen need.
//!
//! Precedence is `Default < Lua < Recorded`. Resolution is a pure function so the same input
//! always produces the same bindings and diagnostics; the UI never has to guess why a chord is
//! active.

use std::collections::{HashMap, HashSet};
use std::fmt;

/// One or more modifier keys held with the final key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Modifiers(u8);

impl Modifiers {
    pub const CTRL: Self = Self(1 << 0);
    pub const ALT: Self = Self(1 << 1);
    pub const SHIFT: Self = Self(1 << 2);
    pub const CMD: Self = Self(1 << 3);
    pub const NONE: Self = Self(0);

    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Modifier names in the spelling the rest of the app stores.
    #[must_use]
    pub fn names(self) -> Vec<&'static str> {
        let mut names = Vec::with_capacity(4);
        if self.contains(Self::CTRL) {
            names.push("ctrl");
        }
        if self.contains(Self::ALT) {
            names.push("alt");
        }
        if self.contains(Self::CMD) {
            names.push("cmd");
        }
        if self.contains(Self::SHIFT) {
            names.push("shift");
        }
        names
    }
}

/// A single chord: modifiers plus one non-modifier key.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyChord {
    pub modifiers: Modifiers,
    pub key: String,
}

impl KeyChord {
    /// Parse Rex/WezTerm/GPUI spellings: `cmd+k`, `ctrl+alt+shift+cmd+k`, `ctrl-b`.
    ///
    /// The key is lower-cased and common aliases (`esc`, `return`, `del`, `pgup`) are expanded.
    /// A bare modifier (`ctrl`) is rejected; the UI keeps waiting for the real key.
    pub fn parse(input: &str) -> Result<Self, KeymapError> {
        let mut rest = input.trim();
        if rest.is_empty() {
            return Err(KeymapError::EmptyChord);
        }
        let mut modifiers = Modifiers::NONE;
        while let Some((name, after_separator)) = split_modifier(rest) {
            let Some(bit) = modifier_bit(name) else {
                break;
            };
            if after_separator.is_empty() {
                return Err(KeymapError::MissingKey);
            }
            modifiers = modifiers.union(bit);
            rest = after_separator;
        }
        let key = rest.trim();
        if key.is_empty() {
            return Err(KeymapError::MissingKey);
        }
        if is_modifier_name(key) {
            return Err(KeymapError::BareModifier);
        }
        if key.chars().any(char::is_whitespace) || key.contains('>') {
            return Err(KeymapError::InvalidKey(key.to_owned()));
        }
        let key = normalize_key(key);
        if !valid_key(&key) {
            return Err(KeymapError::InvalidKey(key));
        }
        Ok(Self { modifiers, key })
    }

    /// The canonical spelling stored in `config.toml` and read by GPUI.
    #[must_use]
    pub fn to_gpui(&self) -> String {
        let mut parts = self.modifiers.names();
        parts.push(&self.key);
        parts.join("-")
    }

    /// The Rex spelling used in `init.lua` and in the Settings source label.
    #[must_use]
    pub fn to_rex(&self) -> String {
        let names = self.modifiers.names();
        let mut parts = Vec::with_capacity(names.len() + 1);
        // Rex documents modifiers in this order; the order does not affect matching.
        for wanted in ["ctrl", "alt", "shift", "cmd"] {
            if names.contains(&wanted) {
                parts.push(wanted);
            }
        }
        parts.push(&self.key);
        parts.join("+")
    }

    #[must_use]
    pub fn display(&self) -> String {
        self.to_rex()
    }
}

impl fmt::Display for KeyChord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.display())
    }
}

/// One or more chords pressed in order, e.g. `ctrl+b>n` or `ctrl-b n` in GPUI spelling.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeySequence(pub Vec<KeyChord>);

impl KeySequence {
    /// Parse a single chord, a Rex sequence (`ctrl+b>n`) or a GPUI sequence (`ctrl-b n`).
    pub fn parse(input: &str) -> Result<Self, KeymapError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(KeymapError::EmptyChord);
        }
        let raw_steps: Vec<&str> = if trimmed.contains('>') {
            trimmed.split('>').collect()
        } else if trimmed.contains(char::is_whitespace) {
            trimmed.split_whitespace().collect()
        } else {
            vec![trimmed]
        };
        let mut chords = Vec::with_capacity(raw_steps.len());
        for step in raw_steps {
            let step = step.trim();
            if step.is_empty() {
                return Err(KeymapError::EmptyStep);
            }
            chords.push(KeyChord::parse(step)?);
        }
        if chords.len() > 8 {
            return Err(KeymapError::TooManySteps);
        }
        Ok(Self(chords))
    }

    #[must_use]
    pub fn to_gpui(&self) -> String {
        self.0
            .iter()
            .map(KeyChord::to_gpui)
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The Rex spelling used in `init.lua`: steps joined with `>`.
    #[must_use]
    pub fn to_rex(&self) -> String {
        self.0
            .iter()
            .map(KeyChord::to_rex)
            .collect::<Vec<_>>()
            .join(">")
    }

    #[must_use]
    pub fn display(&self) -> String {
        self.0
            .iter()
            .map(KeyChord::display)
            .collect::<Vec<_>>()
            .join(" > ")
    }

    /// True when `self` is a strict prefix of `other` (for example `ctrl+b` and `ctrl+b>n`).
    #[must_use]
    pub fn is_strict_prefix_of(&self, other: &Self) -> bool {
        self.0.len() < other.0.len() && other.0.starts_with(&self.0)
    }

    #[must_use]
    pub fn is_single_chord(&self) -> bool {
        self.0.len() == 1
    }
}

impl fmt::Display for KeySequence {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.display())
    }
}

/// Where a binding came from. The numeric order is the resolution order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Layer {
    #[default]
    Default,
    Lua,
    Recorded,
}

impl Layer {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Lua => "lua",
            Self::Recorded => "settings",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingKind {
    Bind,
    Unbind,
}

/// One instruction from a layer: bind an action or remove an existing binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub kind: BindingKind,
    /// `Some` for a bind; for an unbind this narrows the removal to one action.
    pub action: Option<String>,
    pub sequence: KeySequence,
    pub context: Option<String>,
    pub layer: Layer,
    pub source: String,
}

impl Binding {
    #[must_use]
    pub fn bind(
        action: impl Into<String>,
        sequence: KeySequence,
        context: Option<String>,
        layer: Layer,
        source: impl Into<String>,
    ) -> Self {
        Self {
            kind: BindingKind::Bind,
            action: Some(action.into()),
            sequence,
            context,
            layer,
            source: source.into(),
        }
    }

    #[must_use]
    pub fn unbind(
        sequence: KeySequence,
        action: Option<String>,
        context: Option<String>,
        layer: Layer,
        source: impl Into<String>,
    ) -> Self {
        Self {
            kind: BindingKind::Unbind,
            action,
            sequence,
            context,
            layer,
            source: source.into(),
        }
    }

    #[must_use]
    pub fn action(&self) -> Option<&str> {
        self.action.as_deref()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Warning,
    Error,
}

/// A user-facing problem with a layer. `source` is already a `file:line`-shaped label where the
/// producer knows the location, so the UI can print it without reformatting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub source: String,
    pub message: String,
    pub hint: Option<String>,
}

impl Diagnostic {
    #[must_use]
    pub fn error(source: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            source: source.into(),
            message: message.into(),
            hint: None,
        }
    }

    #[must_use]
    pub fn warning(source: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            source: source.into(),
            message: message.into(),
            hint: None,
        }
    }

    #[must_use]
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.source.is_empty() {
            formatter.write_str(&self.message)
        } else {
            write!(formatter, "{}: {}", self.source, self.message)
        }
    }
}

/// A binding that won resolution and is ready to install into GPUI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedBinding {
    pub action: String,
    pub sequence: KeySequence,
    pub context: Option<String>,
    pub layer: Layer,
    pub source: String,
}

impl ResolvedBinding {
    #[must_use]
    pub fn label(&self) -> String {
        self.sequence.display()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Resolution {
    pub bindings: Vec<ResolvedBinding>,
    pub diagnostics: Vec<Diagnostic>,
}

impl Resolution {
    /// The binding Settings should show for an action in its built-in context.
    #[must_use]
    pub fn primary_for(&self, action: &str, context: &str) -> Option<&ResolvedBinding> {
        let mut best: Option<&ResolvedBinding> = None;
        for binding in &self.bindings {
            if binding.action != action {
                continue;
            }
            if binding
                .context
                .as_deref()
                .is_some_and(|value| value != context)
            {
                continue;
            }
            if best.is_none_or(|current| binding.layer > current.layer) {
                best = Some(binding);
            }
        }
        best
    }

    /// The highest-precedence binding for an action regardless of context, for compact rows.
    #[must_use]
    pub fn primary_for_action(&self, action: &str) -> Option<&ResolvedBinding> {
        let mut best: Option<&ResolvedBinding> = None;
        for binding in &self.bindings {
            if binding.action != action {
                continue;
            }
            if best.is_none_or(|current| binding.layer > current.layer) {
                best = Some(binding);
            }
        }
        best
    }

    pub fn bindings_for_action<'a>(
        &'a self,
        action: &'a str,
    ) -> impl Iterator<Item = &'a ResolvedBinding> {
        self.bindings.iter().filter(move |b| b.action == action)
    }

    #[must_use]
    pub fn has_layer(&self, action: &str, layer: Layer) -> bool {
        self.bindings
            .iter()
            .any(|binding| binding.action == action && binding.layer == layer)
    }

    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == Severity::Error)
    }
}

/// Resolve defaults and user layers into the final bindings.
///
/// Rules:
/// - layers are applied in [`Layer`] order; a later binding with the same context and sequence
///   replaces the earlier one;
/// - an unbind removes the matching binding, including a built-in default;
/// - an action unknown to `known_actions` is rejected with a diagnostic;
/// - two different actions on the same sequence and context inside one layer are an error and the
///   first one wins;
/// - a sequence that is both a complete binding and a prefix of another binding in the same
///   context is an error, because the user must unbind the shorter one explicitly.
///
/// The function always returns the bindings that could be resolved. A malformed user entry costs
/// that entry, not the whole keymap; callers decide whether to ignore the layer when a fatal
/// loader error was reported separately.
#[must_use]
pub fn resolve<S: std::hash::BuildHasher>(
    defaults: &[Binding],
    layers: &[Binding],
    known_actions: &HashSet<String, S>,
) -> Resolution {
    let mut all = Vec::with_capacity(defaults.len() + layers.len());
    all.extend_from_slice(defaults);
    all.extend_from_slice(layers);
    all.sort_by_key(|binding| binding.layer);

    let mut resolution = Resolution::default();
    let mut active: Vec<ResolvedBinding> = Vec::new();
    let mut current_layer = Layer::Default;
    let mut seen_in_layer: HashMap<(Option<String>, KeySequence), (String, String)> =
        HashMap::new();

    for binding in all {
        if binding.layer != current_layer {
            current_layer = binding.layer;
            seen_in_layer.clear();
        }
        match binding.kind {
            BindingKind::Unbind => {
                active.retain(|existing| {
                    let same_sequence = existing.sequence == binding.sequence;
                    let same_context = binding.context.as_ref().is_none_or(|context| {
                        existing
                            .context
                            .as_ref()
                            .is_none_or(|current| current == context)
                    });
                    let same_action = binding
                        .action
                        .as_deref()
                        .is_none_or(|action| existing.action == action);
                    !(same_sequence && same_context && same_action)
                });
                seen_in_layer.retain(|(context, sequence), _| {
                    let same_context = binding.context.as_ref().is_none_or(|wanted| {
                        context.as_ref().is_none_or(|current| current == wanted)
                    });
                    !(same_context && *sequence == binding.sequence)
                });
            }
            BindingKind::Bind => {
                let Some(action) = binding.action.clone() else {
                    resolution.diagnostics.push(Diagnostic::error(
                        binding.source,
                        "internal keymap error: a bind without an action",
                    ));
                    continue;
                };
                if !known_actions.is_empty() && !known_actions.contains(&action) {
                    resolution.diagnostics.push(
                        Diagnostic::error(
                            binding.source,
                            format!("unknown action \u{201c}{action}\u{201d}"),
                        )
                        .with_hint(
                            "Use the stable command id shown in Settings → Keyboard shortcuts.",
                        ),
                    );
                    continue;
                }
                let key = (binding.context.clone(), binding.sequence.clone());
                if let Some((existing_action, existing_source)) = seen_in_layer.get(&key) {
                    if existing_action == &action {
                        continue;
                    }
                    resolution.diagnostics.push(Diagnostic::error(
                        binding.source.clone(),
                        format!(
                            "{} is already bound to \u{201c}{existing_action}\u{201d} in this layer",
                            binding.sequence.display()
                        ),
                    ).with_hint(format!("The earlier binding came from {existing_source}.")));
                    continue;
                }
                if let Some(conflict) = active.iter().find(|existing| {
                    existing.context == binding.context
                        && (existing.sequence.is_strict_prefix_of(&binding.sequence)
                            || binding.sequence.is_strict_prefix_of(&existing.sequence))
                }) {
                    resolution.diagnostics.push(
                        Diagnostic::error(
                            binding.source.clone(),
                            format!(
                                "{} is both a complete binding and a prefix of {} (\u{201c}{}\u{201d})",
                                binding.sequence.display(),
                                conflict.sequence.display(),
                                conflict.action
                            ),
                        )
                        .with_hint(
                            "Unbind the shorter sequence first; GPUI would otherwise wait for the \
                             longer one and make the shorter binding unreachable.",
                        ),
                    );
                    continue;
                }
                seen_in_layer.insert(key.clone(), (action.clone(), binding.source.clone()));
                active.retain(|existing| {
                    !(existing.context == binding.context && existing.sequence == binding.sequence)
                });
                active.push(ResolvedBinding {
                    action,
                    sequence: binding.sequence,
                    context: binding.context,
                    layer: binding.layer,
                    source: binding.source,
                });
            }
        }
    }
    resolution.bindings = active;
    resolution
}

/// Compare two chord strings by parsed key and modifiers, falling back to the normalized Rex
/// spelling. Used by the Settings recorder so modifier spelling order does not create a conflict.
#[must_use]
pub fn chords_equal(left: &str, right: &str) -> bool {
    match (KeySequence::parse(left), KeySequence::parse(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => normalize_fallback(left) == normalize_fallback(right),
    }
}

fn normalize_fallback(value: &str) -> String {
    value
        .trim()
        .to_lowercase()
        .replace([' '], "")
        .replace('-', "+")
}

fn split_modifier(input: &str) -> Option<(&str, &str)> {
    let separator = input.find(['+', '-'])?;
    let (name, rest) = input.split_at(separator);
    let after_separator = rest.strip_prefix(['+', '-'])?;
    Some((name.trim(), after_separator))
}

fn modifier_bit(name: &str) -> Option<Modifiers> {
    match name.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => Some(Modifiers::CTRL),
        "alt" | "opt" | "option" => Some(Modifiers::ALT),
        "shift" => Some(Modifiers::SHIFT),
        "cmd" | "command" | "super" | "win" | "meta" => Some(Modifiers::CMD),
        _ => None,
    }
}

fn is_modifier_name(name: &str) -> bool {
    modifier_bit(name).is_some()
}

fn normalize_key(key: &str) -> String {
    let lower = key.trim().to_ascii_lowercase();
    match lower.as_str() {
        "esc" => "escape".to_owned(),
        "return" => "enter".to_owned(),
        "del" => "delete".to_owned(),
        "pgup" | "page_up" => "pageup".to_owned(),
        "pgdn" | "page_down" => "pagedown".to_owned(),
        "spacebar" => "space".to_owned(),
        _ => lower,
    }
}

/// Keys GPUI can match. A single character is always a key; multi-character names must be in this
/// list so a typo such as `cmd-notakey` becomes a diagnostic instead of a binding that never fires
/// (and `KeyBinding::new` would otherwise panic on an unparseable name).
fn valid_key(key: &str) -> bool {
    let mut chars = key.chars();
    if let (Some(_), None) = (chars.next(), chars.next()) {
        return true;
    }
    matches!(
        key,
        "backspace"
            | "delete"
            | "enter"
            | "escape"
            | "tab"
            | "space"
            | "home"
            | "end"
            | "pageup"
            | "pagedown"
            | "left"
            | "right"
            | "up"
            | "down"
            | "insert"
            | "capslock"
            | "numlock"
            | "scrolllock"
            | "printscreen"
            | "pause"
            | "menu"
            | "comma"
            | "period"
            | "minus"
            | "equal"
            | "slash"
            | "backslash"
            | "semicolon"
            | "quote"
            | "backtick"
            | "bracketleft"
            | "bracketright"
            | "plus"
    ) || key
        .strip_prefix('f')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=35).contains(&number))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeymapError {
    EmptyChord,
    EmptyStep,
    MissingKey,
    BareModifier,
    InvalidKey(String),
    TooManySteps,
}

impl fmt::Display for KeymapError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyChord => formatter.write_str("enter a key combination"),
            Self::EmptyStep => formatter.write_str("a key sequence has an empty step"),
            Self::MissingKey => formatter.write_str("a modifier must be followed by a key"),
            Self::BareModifier => formatter.write_str("press a key together with its modifiers"),
            Self::InvalidKey(key) => write!(formatter, "\u{201c}{key}\u{201d} is not a single key"),
            Self::TooManySteps => formatter.write_str("a key sequence has too many steps"),
        }
    }
}

impl std::error::Error for KeymapError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(actions: &[&str]) -> HashSet<String> {
        actions.iter().map(|action| (*action).to_owned()).collect()
    }

    fn bind(action: &str, chord: &str, layer: Layer, source: &str) -> Binding {
        Binding::bind(
            action,
            KeySequence::parse(chord).expect("test chord"),
            Some("NexusWorkspace".to_owned()),
            layer,
            source,
        )
    }

    #[test]
    fn parses_rex_and_gpui_chords_to_the_same_value() {
        let rex = KeyChord::parse("ctrl+alt+shift+cmd+k").expect("rex chord");
        let gpui = KeyChord::parse("ctrl-alt-cmd-shift-k").expect("gpui chord");
        assert_eq!(rex, gpui);
        assert_eq!(rex.to_gpui(), "ctrl-alt-cmd-shift-k");
        assert_eq!(rex.to_rex(), "ctrl+alt+shift+cmd+k");
        assert_eq!(KeyChord::parse("esc").expect("alias").key, "escape");
    }

    #[test]
    fn accepts_punctuation_keys_and_rejects_bare_modifiers() {
        assert_eq!(KeyChord::parse("cmd--").expect("minus").key, "-");
        assert_eq!(KeyChord::parse("cmd-,").expect("comma").key, ",");
        assert_eq!(
            KeyChord::parse("ctrl").unwrap_err(),
            KeymapError::BareModifier
        );
        assert_eq!(
            KeyChord::parse("ctrl+").unwrap_err(),
            KeymapError::MissingKey
        );
        assert!(matches!(
            KeyChord::parse("cmd-notakey").unwrap_err(),
            KeymapError::InvalidKey(key) if key == "notakey"
        ));
        assert_eq!(KeyChord::parse("f12").expect("function key").key, "f12");
    }

    #[test]
    fn parses_sequences_in_both_spellings() {
        let rex = KeySequence::parse("ctrl+b>n").expect("rex sequence");
        let gpui = KeySequence::parse("ctrl-b n").expect("gpui sequence");
        assert_eq!(rex, gpui);
        assert_eq!(rex.display(), "ctrl+b > n");
        assert_eq!(rex.to_gpui(), "ctrl-b n");
        assert!(
            KeySequence::parse("ctrl+b")
                .expect("prefix")
                .is_strict_prefix_of(&rex)
        );
    }

    #[test]
    fn recorded_layer_replaces_lua_and_lua_replaces_default() {
        let defaults = [bind("new-tab", "cmd-t", Layer::Default, "default")];
        let layers = [
            bind("new-tab", "cmd-alt-t", Layer::Lua, "init.lua:3"),
            bind("new-tab", "cmd-shift-t", Layer::Recorded, "settings"),
        ];
        let resolution = resolve(&defaults, &layers, &known(&["new-tab"]));
        assert_eq!(resolution.bindings.len(), 3);
        let primary = resolution
            .primary_for("new-tab", "NexusWorkspace")
            .expect("primary");
        assert_eq!(primary.layer, Layer::Recorded);
        assert_eq!(primary.sequence.display(), "shift+cmd+t");
        assert!(resolution.diagnostics.is_empty());
    }

    #[test]
    fn unbind_removes_a_default_and_a_recorded_binding_can_return_it() {
        let defaults = [bind("new-tab", "cmd-t", Layer::Default, "default")];
        let unbind = Binding::unbind(
            KeySequence::parse("cmd-t").expect("chord"),
            None,
            Some("NexusWorkspace".to_owned()),
            Layer::Lua,
            "init.lua:2",
        );
        let resolution = resolve(
            &defaults,
            std::slice::from_ref(&unbind),
            &known(&["new-tab"]),
        );
        assert!(resolution.bindings.is_empty());

        let recorded = bind("new-tab", "ctrl-t", Layer::Recorded, "settings");
        let resolution = resolve(&defaults, &[unbind, recorded], &known(&["new-tab"]));
        assert_eq!(resolution.bindings.len(), 1);
        assert_eq!(resolution.bindings[0].layer, Layer::Recorded);
    }

    #[test]
    fn same_layer_conflict_is_reported_and_first_wins() {
        let defaults = [
            bind("tab-a", "cmd-t", Layer::Default, "default"),
            bind("tab-b", "cmd-t", Layer::Default, "default"),
        ];
        let resolution = resolve(&defaults, &[], &known(&["tab-a", "tab-b"]));
        assert_eq!(resolution.bindings.len(), 1);
        assert_eq!(resolution.bindings[0].action, "tab-a");
        assert_eq!(resolution.errors().count(), 1);
        assert!(resolution.diagnostics[0].message.contains("already bound"));
    }

    #[test]
    fn unknown_action_is_reported_and_skipped() {
        let defaults = [bind("new-tab", "cmd-t", Layer::Default, "default")];
        let layers = [bind("no-such-action", "cmd-y", Layer::Lua, "init.lua:7")];
        let resolution = resolve(&defaults, &layers, &known(&["new-tab"]));
        assert_eq!(resolution.bindings.len(), 1);
        assert_eq!(resolution.errors().count(), 1);
        assert_eq!(resolution.diagnostics[0].source, "init.lua:7");
    }

    #[test]
    fn a_prefix_of_a_complete_binding_is_rejected_with_a_hint() {
        let defaults = [bind("new-tab", "cmd-t", Layer::Default, "default")];
        let layers = [
            bind("new-tab", "ctrl-b>n", Layer::Lua, "init.lua:4"),
            bind("new-tab", "ctrl-b", Layer::Lua, "init.lua:5"),
        ];
        let resolution = resolve(&defaults, &layers, &known(&["new-tab"]));
        assert!(resolution.diagnostics.iter().any(|diagnostic| {
            diagnostic.severity == Severity::Error
                && diagnostic.message.contains("prefix")
                && diagnostic.hint.is_some()
        }));
        assert_eq!(
            resolution.bindings.len(),
            2,
            "the default and the longer sequence stay installed"
        );
    }

    #[test]
    fn same_layer_later_binding_on_the_same_sequence_wins_across_layers() {
        let defaults = [bind("new-tab", "cmd-t", Layer::Default, "default")];
        let layers = [bind("new-tab", "cmd-t", Layer::Lua, "init.lua:2")];
        let resolution = resolve(&defaults, &layers, &known(&["new-tab"]));
        assert_eq!(resolution.bindings.len(), 1);
        assert_eq!(resolution.bindings[0].layer, Layer::Lua);
    }

    #[test]
    fn chords_equal_ignores_modifier_order_and_aliases() {
        assert!(chords_equal("ctrl+alt+cmd+k", "ctrl-alt-cmd-k"));
        assert!(chords_equal("esc", "escape"));
        assert!(!chords_equal("cmd+k", "cmd+shift+k"));
    }
}
