use gpui::{App, KeyBinding, Window, actions};
use gpui_component::input::{Enter, SelectAll as InputSelectAll};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// Pending action→first-render probe for the visual harness.
///
/// Self-capture itself costs ~100 ms per frame, so frame mtimes cannot measure interaction
/// latency. The harness sets `NEXUS_VISUAL_TEST_LATENCY=1`; `dispatch_named_action` records the
/// dispatch instant and `WorkspaceView::render` logs the elapsed time on the next frame.
static VISUAL_ACTION_PROBE: Mutex<Option<(String, Instant)>> = Mutex::new(None);
static VISUAL_LATENCY_ENABLED: OnceLock<bool> = OnceLock::new();

fn visual_latency_enabled() -> bool {
    *VISUAL_LATENCY_ENABLED.get_or_init(|| std::env::var_os("NEXUS_VISUAL_TEST_LATENCY").is_some())
}

/// Consume the pending probe and return `(action, milliseconds)`.
#[must_use]
pub fn take_visual_action_probe() -> Option<(String, f64)> {
    if !visual_latency_enabled() {
        return None;
    }
    let mut probe = VISUAL_ACTION_PROBE.lock().ok()?;
    let (name, at) = probe.take()?;
    Some((name, at.elapsed().as_secs_f64() * 1_000.0))
}

actions!(
    nexus_prompt,
    [
        OpenHistory,
        OpenFiles,
        OpenWorkspaceSearch,
        OpenQuickOpen,
        OpenCompletion,
        AcceptSuggestion,
        AcceptSuggestionRight,
        AcceptSuggestionWord,
        RequestIntentTip,
        CancelOverlay,
        ClearPromptInput,
        InterruptRunningCommand,
        PasteForegroundInput,
        // gpui-component's Root widget binds plain "tab"/"shift-tab" under the "Root"
        // context, which sits on every dispatch path. Without foreground-scoped
        // bindings those keystrokes become actions before they can reach the pane as
        // KeyDownEvents, so a fullscreen TUI never receives them.
        ForegroundTab,
        ForegroundShiftTab,
        PreviousCommand,
        NextCommand,
        PickerNext,
        PickerPrevious,
        PickerAccept,
        /// Tab inside an open overlay: completion/files menus cycle like zsh's
        /// menuselect (oh-my-zsh), history/commands/skills keep their accept-on-Tab.
        PickerCycle,
        CycleWorkspaceSearchMatch,
        PickerPreviousPage,
        DeleteHistoryEntry,
        ToggleCwdFilter,
        ToggleRepositoryFilter,
        SelectAllTerminalText,
        CopyTerminalSelection,
        SubmitPrompt,
    ]
);

actions!(
    nexus_workspace,
    [
        NewTab,
        CloseTab,
        ReopenClosedTab,
        NextTab,
        PreviousTab,
        DuplicateTab,
        TogglePinTab,
        MoveTabLeft,
        MoveTabRight,
        OpenSettings,
        ClearVisualHistory,
        PreviousBlock,
        NextBlock,
        ToggleSidePanel,
        OpenAiPanel,
        OpenSessionLauncher,
        OpenHostsManager,
        ToggleFullScreen,
        IncreaseTextSize,
        DecreaseTextSize,
        ResetTextSize,
        OpenCommandPalette,
        OpenGitReview,
        SplitRight,
        SplitDown,
        ClosePane,
        ToggleMaximizePane,
        FocusPaneLeft,
        FocusPaneRight,
        FocusPaneUp,
        FocusPaneDown,
        OpenKeyboardShortcuts,
        ShowTerminal,
        TogglePrivateMode,
        ToggleClassicTerminal,
        ResetComposerHeight,
        ToggleNotifications,
        ToggleVerticalTabs,
        OpenSessionSwitcher,
        NewSession,
        RenameSession,
        CloseSession,
        NextSession,
        PreviousSession,
        SelectSession1,
        SelectSession2,
        SelectSession3,
        SelectSession4,
        SelectSession5,
        SelectSession6,
        SelectSession7,
        SelectSession8,
        BackgroundSessionsStatus,
        StartBackgroundSessions,
        StopBackgroundSessions,
        RestartBackgroundSessions,
        ReconnectBackgroundSessions,
    ]
);

/// One user-facing command, shared by the command palette and the visual harness.
///
/// `id` is the stable name accepted by [`dispatch_named_action`] and
/// `scripts/visual_test.py --action`; `label` and `keywords` drive palette search. Keeping the
/// action factory in the same record is what stops a command from existing in the palette but
/// missing from the harness, or the other way round.
#[derive(Debug)]
pub struct CommandSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub keywords: &'static [&'static str],
    action: fn() -> Box<dyn gpui::Action>,
}

impl CommandSpec {
    #[must_use]
    pub fn action(&self) -> Box<dyn gpui::Action> {
        (self.action)()
    }
}

macro_rules! command {
    ($id:literal, $label:literal, [$($keyword:literal),* $(,)?], $action:ident) => {
        CommandSpec {
            id: $id,
            label: $label,
            keywords: &[$($keyword),*],
            action: || Box::new($action),
        }
    };
}

/// The palette's command list in display order.
pub const COMMANDS: &[CommandSpec] = &[
    command!(
        "open-command-palette",
        "Command Palette",
        ["search", "commands"],
        OpenCommandPalette
    ),
    command!(
        "split-right",
        "Split Right",
        ["pane", "layout", "vertical"],
        SplitRight
    ),
    command!(
        "split-down",
        "Split Down",
        ["pane", "layout", "horizontal"],
        SplitDown
    ),
    command!(
        "open-git-review",
        "Git Review",
        ["git", "diff", "changes", "review"],
        OpenGitReview
    ),
    command!("close-pane", "Close Pane", ["pane", "split"], ClosePane),
    command!(
        "maximize-pane",
        "Toggle Maximize Pane",
        ["pane", "zoom", "full"],
        ToggleMaximizePane
    ),
    command!(
        "open-history",
        "Search History",
        ["history", "commands", "recall"],
        OpenHistory
    ),
    command!(
        "open-quick-open",
        "Quick Open File or Folder",
        ["files", "folders", "navigation"],
        OpenQuickOpen
    ),
    command!(
        "toggle-private-mode",
        "Toggle Private Mode",
        ["history", "incognito", "privacy"],
        TogglePrivateMode
    ),
    command!(
        "toggle-classic-terminal",
        "Toggle Classic / Blocks",
        ["mode", "classic", "blocks"],
        ToggleClassicTerminal
    ),
    command!(
        "toggle-vertical-tabs",
        "Toggle Vertical Tabs",
        ["layout", "sidebar", "rail"],
        ToggleVerticalTabs
    ),
    command!(
        "toggle-full-screen",
        "Toggle Full Screen",
        ["window", "display"],
        ToggleFullScreen
    ),
    command!(
        "toggle-notifications",
        "Show Notifications",
        ["alerts", "messages"],
        ToggleNotifications
    ),
    command!(
        "reset-composer-height",
        "Reset Composer Height",
        ["panel", "resize", "layout"],
        ResetComposerHeight
    ),
    command!(
        "background-sessions-status",
        "Background Sessions: Status",
        ["daemon", "server", "server status", "sessions"],
        BackgroundSessionsStatus
    ),
    command!(
        "start-background-sessions",
        "Background Sessions: Start",
        ["daemon", "server", "background"],
        StartBackgroundSessions
    ),
    command!(
        "reconnect-background-sessions",
        "Background Sessions: Reconnect",
        ["daemon", "server", "attach", "background"],
        ReconnectBackgroundSessions
    ),
    command!(
        "restart-background-sessions",
        "Background Sessions: Restart (Ends Sessions)",
        ["daemon", "server", "restart", "kill"],
        RestartBackgroundSessions
    ),
    command!(
        "stop-background-sessions",
        "Background Sessions: Stop (Ends Sessions)",
        ["daemon", "server", "stop", "kill"],
        StopBackgroundSessions
    ),
    command!(
        "open-session-switcher",
        "Go to Session",
        ["workspace", "switch", "session"],
        OpenSessionSwitcher
    ),
    command!(
        "new-session",
        "New Session",
        ["workspace", "session", "group"],
        NewSession
    ),
    command!(
        "rename-session",
        "Rename Session",
        ["workspace", "session", "label"],
        RenameSession
    ),
    command!(
        "close-session",
        "Close Session",
        ["workspace", "session"],
        CloseSession
    ),
    command!("next-session", "Next Session", ["switch"], NextSession),
    command!(
        "previous-session",
        "Previous Session",
        ["switch"],
        PreviousSession
    ),
    command!("new-tab", "New Tab", ["session", "shell"], NewTab),
    command!("close-tab", "Close Tab", ["session"], CloseTab),
    command!(
        "reopen-closed-tab",
        "Reopen Closed Tab",
        ["restore", "session"],
        ReopenClosedTab
    ),
    command!("next-tab", "Next Tab", ["switch"], NextTab),
    command!("previous-tab", "Previous Tab", ["switch"], PreviousTab),
    command!(
        "duplicate-tab",
        "Duplicate Tab",
        ["copy", "session"],
        DuplicateTab
    ),
    command!("move-tab-left", "Move Tab Left", ["reorder"], MoveTabLeft),
    command!(
        "move-tab-right",
        "Move Tab Right",
        ["reorder"],
        MoveTabRight
    ),
    command!(
        "open-settings",
        "Open Settings",
        ["preferences", "config"],
        OpenSettings
    ),
    command!(
        "open-keyboard-shortcuts",
        "Keyboard Shortcuts",
        ["keys", "bindings", "settings"],
        OpenKeyboardShortcuts
    ),
    command!(
        "show-terminal",
        "Back to Terminal",
        ["workspace", "home"],
        ShowTerminal
    ),
    #[cfg(feature = "side-panel")]
    command!(
        "open-session-launcher",
        "Toggle Hosts / SSH",
        ["hosts", "remote", "ssh"],
        OpenSessionLauncher
    ),
    command!(
        "open-hosts",
        "Open Hosts",
        ["hosts", "ssh", "inventory"],
        OpenHostsManager
    ),
    #[cfg(feature = "side-panel")]
    command!(
        "toggle-side-panel",
        "Toggle Side Panel",
        ["workspaces", "ai", "ssh"],
        ToggleSidePanel
    ),
    #[cfg(feature = "side-panel")]
    command!(
        "open-ai-panel",
        "Open AI Panel",
        ["assistant", "chat"],
        OpenAiPanel
    ),
    command!(
        "clear-terminal",
        "Clear Terminal",
        ["visual", "history"],
        ClearVisualHistory
    ),
    command!(
        "focus-pane-left",
        "Focus Pane Left",
        ["split", "navigation"],
        FocusPaneLeft
    ),
    command!(
        "focus-pane-right",
        "Focus Pane Right",
        ["split", "navigation"],
        FocusPaneRight
    ),
    command!(
        "focus-pane-up",
        "Focus Pane Up",
        ["split", "navigation"],
        FocusPaneUp
    ),
    command!(
        "focus-pane-down",
        "Focus Pane Down",
        ["split", "navigation"],
        FocusPaneDown
    ),
];

#[must_use]
pub fn command_for(id: &str) -> Option<&'static CommandSpec> {
    COMMANDS.iter().find(|command| command.id == id)
}

/// One rebindable shortcut: the stable action id, its Rex-style group, the default chord for this
/// platform, the GPUI context it lives in, and the factory that turns a chord into a binding.
///
/// This table is the single source of truth for user-rebindable shortcuts. The default `init`
/// array still owns every non-rebindable and context-specific alias; this table is layered on top
/// and replaced wholesale when the user records a chord. A future Lua config layer compiles into
/// the same `action id -> chord` map instead of introducing a second keymap model.
pub struct ShortcutSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub context: &'static str,
    pub default_chord: &'static str,
    action_name: fn() -> &'static str,
    make: fn(&str, Option<&str>, &App) -> Option<KeyBinding>,
}

impl ShortcutSpec {
    /// GPUI's fully-qualified action name, used to remove the previous binding before re-adding.
    #[must_use]
    pub fn action_name(&self) -> &'static str {
        (self.action_name)()
    }

    /// Build a GPUI binding for a recorded or Lua chord. GPUI 0.3 resolves dynamic chords
    /// through `KeyBinding::load`, which needs the running app for the host keyboard mapper.
    #[must_use]
    pub fn binding_in_context(
        &self,
        chord: &str,
        context: Option<&str>,
        cx: &App,
    ) -> Option<KeyBinding> {
        (self.make)(chord, context, cx)
    }
}

macro_rules! shortcut {
    ($id:literal, $label:literal, $group:literal, $context:literal, $chord:expr, $action:ty) => {
        ShortcutSpec {
            id: $id,
            label: $label,
            group: $group,
            context: $context,
            default_chord: $chord,
            action_name: <$action as gpui::Action>::name_for_type,
            make: |chord: &str, context: Option<&str>, cx: &App| {
                let predicate = context
                    .or(Some($context))
                    .and_then(|context| gpui::KeyBindingContextPredicate::parse(context).ok())
                    .map(std::rc::Rc::new);
                KeyBinding::load(
                    chord,
                    Box::new(<$action>::default()),
                    predicate,
                    false,
                    None,
                    cx,
                )
                .ok()
            },
        }
    };
}

/// Shortcuts shown in Settings → Keyboard shortcuts.
///
/// Only actions that have a single primary binding are listed. Actions with several context
/// aliases (history, quick open) stay on their built-in bindings so a rebind cannot silently
/// remove the alias used inside an overlay.
pub const SHORTCUTS: &[ShortcutSpec] = &[
    shortcut!(
        "new-session",
        "New Session",
        "Workspace",
        "NexusWorkspace",
        // Iteration 182: Cmd+Option+N creates a new space/session; Cmd+N creates a tab (same as `+`).
        // Non-macOS keeps the same physical chord with Ctrl in place of Cmd.
        platform_chord("cmd-alt-n", "ctrl-alt-n"),
        NewSession
    ),
    shortcut!(
        "new-tab",
        "New Tab",
        "Workspace",
        "NexusWorkspace",
        platform_chord("cmd-n", "ctrl-n"),
        NewTab
    ),
    shortcut!(
        "close-tab",
        "Close Tab",
        "Workspace",
        "NexusWorkspace",
        platform_chord("cmd-w", "ctrl-w"),
        CloseTab
    ),
    shortcut!(
        "reopen-closed-tab",
        "Reopen Closed Tab",
        "Workspace",
        "NexusWorkspace",
        platform_chord("cmd-shift-t", "ctrl-shift-t"),
        ReopenClosedTab
    ),
    shortcut!(
        "command-palette",
        "Command Palette",
        "Workspace",
        "NexusWorkspace",
        platform_chord("cmd-p", "ctrl-p"),
        OpenCommandPalette
    ),
    shortcut!(
        "session-switcher",
        "Switch Session",
        "Workspace",
        "NexusWorkspace",
        platform_chord("cmd-k", "ctrl-k"),
        OpenSessionSwitcher
    ),
    shortcut!(
        "open-settings",
        "Settings",
        "Workspace",
        "NexusWorkspace",
        platform_chord("cmd-,", "ctrl-,"),
        OpenSettings
    ),
    shortcut!(
        "next-tab",
        "Next Tab",
        "Tabs",
        "NexusWorkspace",
        "ctrl-tab",
        NextTab
    ),
    shortcut!(
        "previous-tab",
        "Previous Tab",
        "Tabs",
        "NexusWorkspace",
        "ctrl-shift-tab",
        PreviousTab
    ),
    shortcut!(
        "duplicate-tab",
        "Duplicate Tab",
        "Tabs",
        "NexusWorkspace",
        platform_chord("cmd-alt-d", "ctrl-alt-d"),
        DuplicateTab
    ),
    shortcut!(
        "toggle-pin-tab",
        "Pin / Unpin Tab",
        "Tabs",
        "NexusWorkspace",
        platform_chord("cmd-shift-p", "ctrl-shift-p"),
        TogglePinTab
    ),
    shortcut!(
        "move-tab-left",
        "Move Tab Left",
        "Tabs",
        "NexusWorkspace",
        platform_chord("cmd-alt-left", "ctrl-alt-left"),
        MoveTabLeft
    ),
    shortcut!(
        "move-tab-right",
        "Move Tab Right",
        "Tabs",
        "NexusWorkspace",
        platform_chord("cmd-alt-right", "ctrl-alt-right"),
        MoveTabRight
    ),
    shortcut!(
        "split-right",
        "Split Right",
        "Panes",
        "NexusWorkspace",
        platform_chord("cmd-d", "ctrl-d"),
        SplitRight
    ),
    shortcut!(
        "split-down",
        "Split Down",
        "Panes",
        "NexusWorkspace",
        platform_chord("cmd-shift-d", "ctrl-shift-d"),
        SplitDown
    ),
    shortcut!(
        "maximize-pane",
        "Maximize Pane",
        "Panes",
        "NexusWorkspace",
        platform_chord("cmd-shift-enter", "ctrl-shift-enter"),
        ToggleMaximizePane
    ),
    shortcut!(
        "focus-pane-left",
        "Focus Pane Left",
        "Panes",
        "NexusWorkspace",
        "ctrl-cmd-left",
        FocusPaneLeft
    ),
    shortcut!(
        "focus-pane-right",
        "Focus Pane Right",
        "Panes",
        "NexusWorkspace",
        "ctrl-cmd-right",
        FocusPaneRight
    ),
    shortcut!(
        "focus-pane-up",
        "Focus Pane Up",
        "Panes",
        "NexusWorkspace",
        "ctrl-cmd-up",
        FocusPaneUp
    ),
    shortcut!(
        "focus-pane-down",
        "Focus Pane Down",
        "Panes",
        "NexusWorkspace",
        "ctrl-cmd-down",
        FocusPaneDown
    ),
    shortcut!(
        "previous-block",
        "Previous Block",
        "Panes",
        "NexusWorkspace",
        platform_chord("cmd-up", "ctrl-up"),
        PreviousBlock
    ),
    shortcut!(
        "next-block",
        "Next Block",
        "Panes",
        "NexusWorkspace",
        platform_chord("cmd-down", "ctrl-down"),
        NextBlock
    ),
    shortcut!(
        "increase-text-size",
        "Increase Text Size",
        "View",
        "NexusWorkspace",
        platform_chord("cmd-=", "ctrl-="),
        IncreaseTextSize
    ),
    shortcut!(
        "decrease-text-size",
        "Decrease Text Size",
        "View",
        "NexusWorkspace",
        platform_chord("cmd--", "ctrl--"),
        DecreaseTextSize
    ),
    shortcut!(
        "reset-text-size",
        "Reset Text Size",
        "View",
        "NexusWorkspace",
        platform_chord("cmd-0", "ctrl-0"),
        ResetTextSize
    ),
    shortcut!(
        "toggle-full-screen",
        "Toggle Full Screen",
        "View",
        "NexusWorkspace",
        platform_chord("ctrl-cmd-f", "f11"),
        ToggleFullScreen
    ),
];

/// The default chord for the current platform. Kept as a small helper so the table reads like
/// Rex's keymap documentation instead of repeating `cfg!` at every entry.
#[must_use]
pub const fn platform_chord(macos: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        macos
    } else {
        other
    }
}

#[must_use]
pub fn shortcut_spec(id: &str) -> Option<&'static ShortcutSpec> {
    SHORTCUTS.iter().find(|spec| spec.id == id)
}

/// The chord the user actually gets: the recorded override when present, otherwise the default.
#[must_use]
pub fn effective_shortcut<'a>(
    overrides: &'a std::collections::BTreeMap<String, String>,
    spec: &'a ShortcutSpec,
) -> &'a str {
    overrides
        .get(spec.id)
        .map(String::as_str)
        .filter(|chord| !chord.trim().is_empty())
        .unwrap_or(spec.default_chord)
}

/// Validate a recorded chord before it is written to the config.
pub fn validate_shortcut(
    overrides: &std::collections::BTreeMap<String, String>,
    id: &str,
    chord: &str,
) -> Result<(), String> {
    let spec = shortcut_spec(id)
        .ok_or_else(|| format!("Unknown shortcut action \u{201c}{id}\u{201d}."))?;
    let sequence = nexus_keymap::KeySequence::parse(chord)
        .map_err(|error| format!("\u{201c}{chord}\u{201d} is not a key combination: {error}"))?;
    if !sequence.is_single_chord() {
        return Err(
            "Settings records one chord. Use init.lua for a multi-step sequence.".to_owned(),
        );
    }
    let keystroke =
        gpui::Keystroke::parse_with_os(&sequence.to_gpui(), host_os()).map_err(|_| {
            format!("\u{201c}{chord}\u{201d} is not a key combination GPUI understands.")
        })?;
    let key = keystroke.key.as_str();
    if matches!(
        key,
        "shift" | "control" | "alt" | "platform" | "fn" | "super" | "win"
    ) {
        return Err("Press a key together with its modifiers.".to_owned());
    }
    let function_key = key.len() > 1 && key.starts_with('f') && key[1..].parse::<u8>().is_ok();
    if !function_key
        && !keystroke.modifiers.control
        && !keystroke.modifiers.alt
        && !keystroke.modifiers.platform
    {
        return Err("A shortcut needs Ctrl, Alt or Cmd, unless it is a function key.".to_owned());
    }
    if keystroke.modifiers.platform && is_macos_reserved(key) {
        return Err(format!("{chord} is reserved by macOS."));
    }
    // Check the live resolved map first: it includes Lua bindings and sequences that the static
    // table cannot see.
    let runtime = crate::keymap::current();
    for existing in &runtime.resolution.bindings {
        if existing.action == id {
            continue;
        }
        let same_context = existing
            .context
            .as_deref()
            .is_none_or(|context| context == spec.context);
        if !same_context {
            continue;
        }
        if existing.sequence == sequence
            || existing.sequence.is_strict_prefix_of(&sequence)
            || sequence.is_strict_prefix_of(&existing.sequence)
        {
            return Err(format!(
                "{} already uses {}.",
                action_label(&existing.action),
                existing.sequence.display()
            ));
        }
    }
    if let Some(other) = SHORTCUTS.iter().find(|other| {
        other.id != id
            && other.context == spec.context
            && chords_equal(effective_shortcut(overrides, other), chord)
    }) {
        return Err(format!("{} already uses {chord}.", other.label));
    }
    Ok(())
}

fn action_label(id: &str) -> &str {
    shortcut_spec(id).map_or(id, |spec| spec.label)
}

/// Compare chords by parsed key and modifiers, not by modifier spelling order.
#[must_use]
pub fn chords_equal(left: &str, right: &str) -> bool {
    nexus_keymap::chords_equal(left, right)
}

fn is_macos_reserved(key: &str) -> bool {
    cfg!(target_os = "macos")
        && matches!(
            key,
            "q" | "h" | "m" | "space" | "tab" | "`" | "3" | "4" | "5"
        )
}

/// Turn a key event into the canonical `ctrl-alt-cmd-shift-key` spelling stored in the config.
#[must_use]
pub fn chord_from_keystroke(keystroke: &gpui::Keystroke) -> Option<String> {
    let key = keystroke.key.as_str();
    if matches!(
        key,
        "shift" | "control" | "alt" | "platform" | "fn" | "super" | "win"
    ) {
        return None;
    }
    let mut parts = Vec::with_capacity(5);
    if keystroke.modifiers.control {
        parts.push("ctrl");
    }
    if keystroke.modifiers.alt {
        parts.push("alt");
    }
    if keystroke.modifiers.platform {
        parts.push("cmd");
    }
    if keystroke.modifiers.shift {
        parts.push("shift");
    }
    parts.push(key);
    Some(parts.join("-"))
}

/// Human-readable chord for the settings UI: `⌘⇧D` on macOS, `ctrl-shift-d` elsewhere.
/// Compact shortcut hint for the new-session control: `⌥⌘N` on macOS, `Ctrl+Alt+N` elsewhere.
#[must_use]
pub const fn new_session_shortcut_label() -> &'static str {
    platform_chord("⌥⌘N", "Ctrl+Alt+N")
}

/// Compact shortcut hint for the new-tab control: `⌘N` on macOS, `Ctrl+N` elsewhere.
#[must_use]
pub const fn new_tab_shortcut_label() -> &'static str {
    platform_chord("⌘N", "Ctrl+N")
}

#[must_use]
pub fn shortcut_display(chord: &str) -> String {
    gpui::Keystroke::parse_with_os(chord, host_os()).map_or_else(
        |_| chord.to_owned(),
        |keystroke| keystroke.display(host_os()).to_string(),
    )
}

/// Host operating system for GPUI APIs that resolve platform-specific key spellings without an
/// `App` handle (shortcut validation, settings labels and tests).
#[must_use]
pub fn host_os() -> gpui::OperatingSystem {
    if cfg!(target_os = "macos") {
        gpui::OperatingSystem::Mac
    } else if cfg!(target_os = "windows") {
        gpui::OperatingSystem::Windows
    } else if cfg!(target_os = "linux") {
        gpui::OperatingSystem::Linux
    } else if cfg!(target_os = "freebsd") {
        gpui::OperatingSystem::FreeBsd
    } else if cfg!(target_os = "ios") {
        gpui::OperatingSystem::Ios
    } else if cfg!(target_os = "android") {
        gpui::OperatingSystem::Android
    } else {
        gpui::OperatingSystem::Unknown
    }
}

/// Dispatch one of the workspace/prompt actions by a stable harness name.
///
/// This is the deterministic interaction path for `scripts/visual-test.sh`: it exercises the
/// same action handlers as a menu item or a key binding without synthesising pointer coordinates.
/// Returns `false` for an unknown name so the harness can fail loudly.
pub fn dispatch_named_action(name: &str, window: &mut Window, cx: &mut App) -> bool {
    if visual_latency_enabled()
        && let Ok(mut probe) = VISUAL_ACTION_PROBE.lock()
    {
        *probe = Some((name.to_owned(), Instant::now()));
    }
    if let Some(command) = command_for(name) {
        window.dispatch_action(command.action(), cx);
        return true;
    }
    match name {
        "open-session-switcher" => window.dispatch_action(Box::new(OpenSessionSwitcher), cx),
        "toggle-cwd-filter" => window.dispatch_action(Box::new(ToggleCwdFilter), cx),
        "toggle-repository-filter" => {
            window.dispatch_action(Box::new(ToggleRepositoryFilter), cx);
        }
        "interrupt-running-command" => {
            window.dispatch_action(Box::new(InterruptRunningCommand), cx);
        }
        _ => return false,
    }
    true
}

/// The two documented settings entry points, registered at the deepest matching context.
///
/// `gpui-base` binds `cmd-.` to a code-action command in the bare `Input` context. Because GPUI
/// prefers the deepest matching context (and then the most recently added binding), a
/// workspace-only chord would be shadowed while the composer has focus. Registering the same
/// chord under `NexusWorkspace && Input` keeps the documented settings shortcut reachable from
/// the prompt and the overlay inputs.
pub(crate) fn settings_entry_bindings() -> Vec<KeyBinding> {
    let mut bindings = Vec::with_capacity(4);
    for chord in ["cmd-,", "cmd-."] {
        bindings.push(KeyBinding::new(chord, OpenSettings, Some("NexusWorkspace")));
        bindings.push(KeyBinding::new(
            chord,
            OpenSettings,
            Some("NexusWorkspace > Input"),
        ));
    }
    bindings
}

#[allow(clippy::large_stack_arrays)]
// gpui::App::bind_keys takes the binding table as a fixed array.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        // Iteration 148 keeps exactly two pickers on the primary modifier: history and
        // file/folder navigation. Content search and the legacy files picker stay
        // palette-only.
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-r", OpenHistory, Some("NexusPrompt")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl-r", OpenHistory, Some("NexusPrompt")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-r", OpenHistory, Some("NexusPrompt")),
        KeyBinding::new("ctrl-r", OpenHistory, Some("NexusOverlay")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-t", OpenQuickOpen, Some("NexusPrompt")),
        KeyBinding::new("ctrl-t", OpenQuickOpen, Some("NexusPrompt")),
        KeyBinding::new("ctrl-space", OpenCompletion, Some("NexusPrompt")),
        KeyBinding::new("up", PreviousCommand, Some("NexusPrompt")),
        KeyBinding::new("down", NextCommand, Some("NexusPrompt")),
        KeyBinding::new("ctrl-p", PreviousCommand, Some("NexusPrompt")),
        KeyBinding::new("ctrl-n", NextCommand, Some("NexusPrompt")),
        KeyBinding::new("tab", AcceptSuggestion, Some("NexusPrompt")),
        KeyBinding::new("right", AcceptSuggestionRight, Some("NexusPrompt")),
        KeyBinding::new("alt-right", AcceptSuggestionWord, Some("NexusPrompt")),
        // Ctrl+Y is the explicit Cactus command-tip request. Cmd/Ctrl+Enter are deliberately
        // left to the input widget's multiline editing behavior. The binding is prompt-scoped, so a
        // foreground terminal/TUI still receives its ordinary Ctrl+Y byte.
        KeyBinding::new("ctrl-y", RequestIntentTip, Some("NexusPrompt")),
        KeyBinding::new("escape", CancelOverlay, Some("NexusPrompt")),
        KeyBinding::new("escape", CancelOverlay, Some("NexusOverlay")),
        KeyBinding::new("escape", CancelOverlay, Some("NexusOverlay && Input")),
        KeyBinding::new("ctrl-c", ClearPromptInput, Some("NexusPrompt")),
        KeyBinding::new("ctrl-z", ClearPromptInput, Some("NexusPrompt")),
        // Cmd+C is the macOS primary chord: in the native prompt it must reach the same
        // deselect-then-clear contract as Ctrl+C instead of falling through to
        // InputState's copy, which never cleared the draft (iteration 134, item 4).
        KeyBinding::new("cmd-c", ClearPromptInput, Some("NexusPrompt")),
        KeyBinding::new("ctrl-c", ClearPromptInput, Some("NexusOverlay")),
        KeyBinding::new("ctrl-z", ClearPromptInput, Some("NexusOverlay")),
        KeyBinding::new("cmd-c", ClearPromptInput, Some("NexusOverlay")),
        KeyBinding::new("ctrl-c", InterruptRunningCommand, Some("NexusBusyPrompt")),
        KeyBinding::new(
            "cmd-v",
            PasteForegroundInput,
            Some("NexusForegroundProcess"),
        ),
        // Depth-3 context match beats gpui-component's depth-1 Root bindings, so Tab
        // reaches the foreground program instead of the UI focus cycle.
        KeyBinding::new("tab", ForegroundTab, Some("NexusForegroundProcess")),
        KeyBinding::new(
            "shift-tab",
            ForegroundShiftTab,
            Some("NexusForegroundProcess"),
        ),
        KeyBinding::new("ctrl-a", SelectAllTerminalText, Some("NexusPane")),
        KeyBinding::new("cmd-a", SelectAllTerminalText, Some("NexusPane")),
        KeyBinding::new(
            "ctrl-a",
            SelectAllTerminalText,
            Some("NexusTimelineSelection"),
        ),
        KeyBinding::new(
            "cmd-a",
            SelectAllTerminalText,
            Some("NexusTimelineSelection"),
        ),
        KeyBinding::new(
            "cmd-c",
            CopyTerminalSelection,
            Some("NexusTimelineSelection"),
        ),
        KeyBinding::new(
            "ctrl-shift-c",
            CopyTerminalSelection,
            Some("NexusTimelineSelection"),
        ),
        KeyBinding::new(
            "ctrl-c",
            CopyTerminalSelection,
            Some("NexusTimelineSelection"),
        ),
        // Iteration 134 (item 4): the old `cmd-c`/`ctrl-c` copies bound at
        // "NexusTimelineSelection && Input" were the same depth as the prompt's
        // "NexusPrompt && Input" clear bindings, so with a mouse selection the keystroke
        // resolved non-deterministically — sometimes copying, sometimes clearing, sometimes
        // neither. Focus in the composer now always wins with the prompt contract; the
        // explicit Shift chord below remains the "copy but keep the selection" escape hatch,
        // and `handle_timeline_key_down` covers focus outside the composer.
        KeyBinding::new(
            "cmd-c",
            CopyTerminalSelection,
            Some("NexusTimelineSelection && TextView"),
        ),
        KeyBinding::new(
            "ctrl-shift-c",
            CopyTerminalSelection,
            Some("NexusTimelineSelection && TextView"),
        ),
        KeyBinding::new(
            "ctrl-c",
            CopyTerminalSelection,
            Some("NexusTimelineSelection && TextView"),
        ),
        KeyBinding::new("up", PickerPrevious, Some("NexusOverlay")),
        KeyBinding::new("down", PickerNext, Some("NexusOverlay")),
        KeyBinding::new("enter", PickerAccept, Some("NexusOverlay")),
        KeyBinding::new("tab", PickerCycle, Some("NexusOverlay")),
        KeyBinding::new(
            "tab",
            CycleWorkspaceSearchMatch,
            Some("NexusWorkspaceSearchOverlay"),
        ),
        KeyBinding::new("shift-tab", PickerPreviousPage, Some("NexusOverlay")),
        KeyBinding::new("shift-delete", DeleteHistoryEntry, Some("NexusOverlay")),
        KeyBinding::new("ctrl-f", ToggleCwdFilter, Some("NexusOverlay")),
        KeyBinding::new("ctrl-g", ToggleRepositoryFilter, Some("NexusOverlay")),
        KeyBinding::new("cmd-w", CloseTab, Some("NexusWorkspace")),
        KeyBinding::new("cmd-shift-t", ReopenClosedTab, Some("NexusWorkspace")),
        KeyBinding::new("ctrl-tab", NextTab, Some("NexusWorkspace")),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, Some("NexusWorkspace")),
        KeyBinding::new("cmd-alt-d", DuplicateTab, Some("NexusWorkspace")),
        KeyBinding::new("cmd-d", SplitRight, Some("NexusWorkspace")),
        KeyBinding::new("cmd-shift-d", SplitDown, Some("NexusWorkspace")),
        KeyBinding::new(
            "cmd-shift-enter",
            ToggleMaximizePane,
            Some("NexusWorkspace"),
        ),
        KeyBinding::new("ctrl-cmd-left", FocusPaneLeft, Some("NexusWorkspace")),
        KeyBinding::new("ctrl-cmd-right", FocusPaneRight, Some("NexusWorkspace")),
        KeyBinding::new("ctrl-cmd-up", FocusPaneUp, Some("NexusWorkspace")),
        KeyBinding::new("ctrl-cmd-down", FocusPaneDown, Some("NexusWorkspace")),
        KeyBinding::new("cmd-p", OpenCommandPalette, Some("NexusWorkspace")),
        KeyBinding::new("cmd-shift-p", TogglePinTab, Some("NexusWorkspace")),
        KeyBinding::new("cmd-alt-left", MoveTabLeft, Some("NexusWorkspace")),
        KeyBinding::new("cmd-alt-right", MoveTabRight, Some("NexusWorkspace")),
        // Iteration 155 moves Rex's `Go to Session` onto Cmd+K. The old clear-terminal chord is
        // kept, one modifier up, instead of disappearing.
        KeyBinding::new("cmd-k", OpenSessionSwitcher, Some("NexusWorkspace")),
        KeyBinding::new("cmd-shift-k", ClearVisualHistory, Some("NexusWorkspace")),
        // Session-first model: Cmd+N creates a tab like the `+` button, Cmd+Option+N creates a
        // new session/space. Quick Open stays on Cmd+T in the prompt/overlays and in the palette.
        // On Windows/Linux the platform chord uses Ctrl instead of Cmd.
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-n", NewTab, Some("NexusWorkspace")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-n", NewTab, Some("NexusWorkspace")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-alt-n", NewSession, Some("NexusWorkspace")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-alt-n", NewSession, Some("NexusWorkspace")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-1", SelectSession1, Some("NexusWorkspace")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-2", SelectSession2, Some("NexusWorkspace")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-3", SelectSession3, Some("NexusWorkspace")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-4", SelectSession4, Some("NexusWorkspace")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-5", SelectSession5, Some("NexusWorkspace")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-6", SelectSession6, Some("NexusWorkspace")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-7", SelectSession7, Some("NexusWorkspace")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-8", SelectSession8, Some("NexusWorkspace")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-1", SelectSession1, Some("NexusWorkspace")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-2", SelectSession2, Some("NexusWorkspace")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-3", SelectSession3, Some("NexusWorkspace")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-4", SelectSession4, Some("NexusWorkspace")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-5", SelectSession5, Some("NexusWorkspace")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-6", SelectSession6, Some("NexusWorkspace")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-7", SelectSession7, Some("NexusWorkspace")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-8", SelectSession8, Some("NexusWorkspace")),
        KeyBinding::new("cmd-up", PreviousBlock, Some("NexusWorkspace")),
        KeyBinding::new("cmd-down", NextBlock, Some("NexusWorkspace")),
        #[cfg(feature = "side-panel")]
        KeyBinding::new("cmd-shift-s", ToggleSidePanel, Some("NexusWorkspace")),
        #[cfg(feature = "side-panel")]
        KeyBinding::new("cmd-shift-a", OpenAiPanel, Some("NexusWorkspace")),
        #[cfg(feature = "side-panel")]
        KeyBinding::new("cmd-shift-n", OpenSessionLauncher, Some("NexusWorkspace")),
        KeyBinding::new("ctrl-=", IncreaseTextSize, Some("NexusWorkspace")),
        KeyBinding::new("ctrl--", DecreaseTextSize, Some("NexusWorkspace")),
        KeyBinding::new("ctrl-0", ResetTextSize, Some("NexusWorkspace")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-=", IncreaseTextSize, Some("NexusWorkspace")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd--", DecreaseTextSize, Some("NexusWorkspace")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-0", ResetTextSize, Some("NexusWorkspace")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, Some("NexusWorkspace")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("f11", ToggleFullScreen, Some("NexusWorkspace")),
        // InputState owns a more specific `Input` key context. These combined
        // bindings override its cursor/indent actions only inside the Nexus composer.
        // Plain Enter is a Nexus action so the code-editor widget cannot insert a
        // newline before the command is submitted. Shift+Enter remains the explicit
        // multiline-editing action.
        KeyBinding::new("up", PreviousCommand, Some("NexusPrompt && Input")),
        KeyBinding::new("down", NextCommand, Some("NexusPrompt && Input")),
        KeyBinding::new("ctrl-p", PreviousCommand, Some("NexusPrompt && Input")),
        KeyBinding::new("ctrl-n", NextCommand, Some("NexusPrompt && Input")),
        KeyBinding::new("enter", SubmitPrompt, Some("NexusPrompt && Input")),
        KeyBinding::new("tab", AcceptSuggestion, Some("NexusPrompt && Input")),
        KeyBinding::new("right", AcceptSuggestionRight, Some("NexusPrompt && Input")),
        KeyBinding::new(
            "alt-right",
            AcceptSuggestionWord,
            Some("NexusPrompt && Input"),
        ),
        KeyBinding::new("ctrl-y", RequestIntentTip, Some("NexusPrompt && Input")),
        // Shift+Enter edits a multi-line draft instead of submitting. gpui-base names that key
        // with its own `shift` flag (0.7's `Enter` carries both `secondary` and `shift`), so the
        // binding states the modifier it is bound to instead of borrowing the secondary one.
        KeyBinding::new(
            "shift-enter",
            Enter {
                secondary: false,
                shift: true,
            },
            Some("NexusPrompt && Input"),
        ),
        KeyBinding::new("ctrl-c", ClearPromptInput, Some("NexusPrompt && Input")),
        KeyBinding::new("ctrl-z", ClearPromptInput, Some("NexusPrompt && Input")),
        // Depth-2 Cmd+C must beat both gpui-component's depth-1 InputState copy binding
        // and the timeline-selection copies, otherwise the macOS chord never clears.
        KeyBinding::new("cmd-c", ClearPromptInput, Some("NexusPrompt && Input")),
        KeyBinding::new("ctrl-a", InputSelectAll, Some("NexusPrompt && Input")),
        KeyBinding::new("cmd-a", InputSelectAll, Some("NexusPrompt && Input")),
        KeyBinding::new("ctrl-a", InputSelectAll, Some("NexusOverlay && Input")),
        KeyBinding::new("cmd-a", InputSelectAll, Some("NexusOverlay && Input")),
        // History search deliberately keeps focus in the main composer. These are
        // therefore more specific than the normal prompt bindings and route list
        // navigation/acceptance to the open picker without a second text field.
        KeyBinding::new("ctrl-r", OpenHistory, Some("NexusOverlay && Input")),
        KeyBinding::new("cmd-r", OpenHistory, Some("NexusOverlay && Input")),
        KeyBinding::new(
            "cmd-shift-f",
            OpenWorkspaceSearch,
            Some("NexusOverlay && Input"),
        ),
        KeyBinding::new("cmd-o", OpenQuickOpen, Some("NexusOverlay && Input")),
        KeyBinding::new("ctrl-t", OpenQuickOpen, Some("NexusOverlay && Input")),
        KeyBinding::new("cmd-t", OpenQuickOpen, Some("NexusOverlay && Input")),
        KeyBinding::new("up", PickerPrevious, Some("NexusOverlay && Input")),
        KeyBinding::new("down", PickerNext, Some("NexusOverlay && Input")),
        KeyBinding::new("enter", PickerAccept, Some("NexusOverlay && Input")),
        KeyBinding::new("tab", PickerCycle, Some("NexusOverlay && Input")),
        KeyBinding::new(
            "tab",
            CycleWorkspaceSearchMatch,
            Some("NexusWorkspaceSearchOverlay && Input"),
        ),
        KeyBinding::new(
            "shift-tab",
            PickerPreviousPage,
            Some("NexusOverlay && Input"),
        ),
        KeyBinding::new(
            "shift-delete",
            DeleteHistoryEntry,
            Some("NexusOverlay && Input"),
        ),
        KeyBinding::new("ctrl-f", ToggleCwdFilter, Some("NexusOverlay && Input")),
        KeyBinding::new(
            "ctrl-g",
            ToggleRepositoryFilter,
            Some("NexusOverlay && Input"),
        ),
        KeyBinding::new("escape", CancelOverlay, Some("NexusOverlay && Input")),
        // The composer remains the focused input during Workspace Search. A
        // boundary-specific key context lets Backspace leave the mode before the
        // generic Input action consumes the key, while ordinary Backspace keeps
        // editing non-empty queries away from the left edge.
        KeyBinding::new(
            "backspace",
            CancelOverlay,
            Some("NexusWorkspaceSearchBoundary && Input"),
        ),
        KeyBinding::new("ctrl-c", ClearPromptInput, Some("NexusOverlay && Input")),
        KeyBinding::new("ctrl-z", ClearPromptInput, Some("NexusOverlay && Input")),
        KeyBinding::new("cmd-c", ClearPromptInput, Some("NexusOverlay && Input")),
    ]);
    // Rebindable shortcuts are layered on top of the built-in table. The config and the optional
    // `init.lua` layer are read here (before the first window exists) so a recorded or Lua chord is
    // active from the first frame; the Settings screen later calls the same runtime to apply a
    // change live.
    let overrides = nexus_domain::config::AppConfig::load_or_default()
        .map_or_default(|config| config.shortcuts);
    crate::keymap::init(cx, &overrides);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_command_ids_are_unique() {
        let mut ids = COMMANDS
            .iter()
            .map(|command| command.id)
            .collect::<Vec<_>>();
        ids.sort_unstable();
        let count = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), count, "duplicate palette command id");
    }

    #[test]
    fn iteration_148_palette_keeps_one_history_and_one_file_picker() {
        assert!(COMMANDS.iter().any(|command| command.id == "open-history"));
        assert!(
            COMMANDS
                .iter()
                .any(|command| command.id == "open-quick-open")
        );
        assert!(COMMANDS.iter().any(|command| command.id == "new-tab"));
        assert!(
            COMMANDS
                .iter()
                .any(|command| command.id == "toggle-private-mode")
        );
        assert!(
            COMMANDS
                .iter()
                .any(|command| command.id == "toggle-classic-terminal")
        );
    }

    #[test]
    fn iteration_155_exposes_the_session_commands_and_keeps_the_shell_commands() {
        for id in [
            "open-session-switcher",
            "new-session",
            "rename-session",
            "close-session",
            "next-session",
            "previous-session",
            "new-tab",
        ] {
            assert!(command_for(id).is_some(), "{id}");
        }
    }

    #[test]
    fn iteration_148_has_vertical_tab_and_layout_commands() {
        for id in [
            "toggle-vertical-tabs",
            "reset-composer-height",
            "toggle-notifications",
        ] {
            assert!(COMMANDS.iter().any(|command| command.id == id), "{id}");
        }
    }

    /// Iteration 159 moved themes to Settings only. A palette command that silently changes
    /// the theme is a legacy leftover and must not come back.
    #[test]
    fn iteration_159_removes_theme_commands_from_the_palette() {
        for id in [
            "set-theme-horizon",
            "set-theme-horizon-bright",
            "set-theme-legacy",
        ] {
            assert!(
                command_for(id).is_none(),
                "{id} must not be a palette command"
            );
        }
    }

    /// Both settings chords must parse. `cmd-comma` was the historical bug: GPUI treats the
    /// text after the modifiers as a key name, and there is no key named `comma`.
    #[test]
    fn iteration_159_settings_chords_parse_and_dispatch() {
        for (chord, expected_key) in [("cmd-,", ","), ("cmd-.", ".")] {
            let keystroke = gpui::Keystroke::parse(chord)
                .unwrap_or_else(|error| panic!("{chord} must parse: {error}"));
            assert_eq!(keystroke.key, expected_key);
            assert!(keystroke.modifiers.platform);
        }
        // The old spelling must not be a key name GPUI would ever produce.
        let legacy = gpui::Keystroke::parse("cmd-comma").expect("named keys parse");
        assert_eq!(legacy.key, "comma");
        assert_ne!(legacy.key, ",");
    }

    /// `gpui-base` shadows `cmd-.` with an `Input`-scoped code-action binding. The settings
    /// chord must still win when the composer (an `Input`) has focus.
    #[test]
    fn iteration_159_dot_settings_chord_outranks_an_input_scoped_binding() {
        let mut bindings = vec![
            // Simulate the extension binding registered before the workspace table.
            KeyBinding::new("cmd-.", SplitRight, Some("Input")),
        ];
        bindings.extend(settings_entry_bindings());
        let keymap = gpui::Keymap::new(bindings);
        let context = [
            gpui::KeyContext::parse("NexusWorkspace").expect("context"),
            gpui::KeyContext::parse("Input").expect("context"),
        ];
        let (matched, pending) = keymap.bindings_for_input(
            &[gpui::Keystroke::parse("cmd-.").expect("keystroke")],
            &context,
        );
        assert!(!pending);
        let first = matched.first().expect("cmd-. must resolve to a binding");
        assert!(
            first
                .action()
                .as_any()
                .downcast_ref::<OpenSettings>()
                .is_some(),
            "the deepest context must put OpenSettings first; matched: {matched:?}"
        );
        // GPUI still reports the weaker `Input` binding as a second candidate; the settings
        // action only has to run first, before that binding can stop propagation.
        assert!(
            matched.iter().any(|binding| binding
                .action()
                .as_any()
                .downcast_ref::<SplitRight>()
                .is_some()),
            "the simulation must include the shadowing binding"
        );
    }

    #[cfg(not(feature = "side-panel"))]
    #[test]
    fn side_panel_commands_are_absent_from_the_default_build() {
        for id in [
            "toggle-side-panel",
            "open-ai-panel",
            "open-session-launcher",
        ] {
            assert!(
                command_for(id).is_none(),
                "{id} must not be a palette command when the side-panel feature is off"
            );
        }
    }

    #[cfg(feature = "side-panel")]
    #[test]
    fn side_panel_commands_exist_when_the_feature_is_enabled() {
        for id in [
            "toggle-side-panel",
            "open-ai-panel",
            "open-session-launcher",
        ] {
            assert!(command_for(id).is_some(), "{id}");
        }
    }

    #[test]
    fn iteration_159_shortcut_specs_are_unique_and_parse() {
        let mut ids = std::collections::HashSet::new();
        let mut actions = std::collections::HashSet::new();
        for spec in SHORTCUTS {
            assert!(ids.insert(spec.id), "duplicate shortcut id {}", spec.id);
            assert!(
                actions.insert(spec.action_name()),
                "action {} is listed twice",
                spec.action_name()
            );
            let keystroke = gpui::Keystroke::parse(spec.default_chord)
                .unwrap_or_else(|error| panic!("{} must parse: {error}", spec.default_chord));
            let round_trip = chord_from_keystroke(&keystroke)
                .unwrap_or_else(|| panic!("{} is not a recordable chord", spec.default_chord));
            assert!(
                chords_equal(&round_trip, spec.default_chord),
                "{} and {round_trip} must describe the same chord",
                spec.default_chord
            );
        }
    }

    #[test]
    fn iteration_182_tab_and_session_shortcuts_are_swapped() {
        assert_eq!(
            shortcut_spec("new-tab").expect("new-tab").default_chord,
            platform_chord("cmd-n", "ctrl-n")
        );
        assert_eq!(
            shortcut_spec("new-session")
                .expect("new-session")
                .default_chord,
            platform_chord("cmd-alt-n", "ctrl-alt-n")
        );
        // Cmd must become Ctrl off macOS, never the Super/Windows key.
        let tab_chord = shortcut_spec("new-tab").expect("new-tab").default_chord;
        let session_chord = shortcut_spec("new-session")
            .expect("new-session")
            .default_chord;
        if cfg!(target_os = "macos") {
            assert_eq!(tab_chord, "cmd-n");
            assert_eq!(session_chord, "cmd-alt-n");
        } else {
            assert_eq!(tab_chord, "ctrl-n");
            assert_eq!(session_chord, "ctrl-alt-n");
        }
    }

    #[test]
    fn iteration_159_shortcut_conflicts_are_rejected() {
        let overrides = std::collections::BTreeMap::new();
        let split_down = shortcut_spec("split-down").expect("split-down spec");
        let error = validate_shortcut(&overrides, "split-right", split_down.default_chord)
            .expect_err("two actions cannot share a chord");
        assert!(error.contains("Split Down"), "{error}");
        assert!(
            validate_shortcut(&overrides, "split-right", "ctrl-shift-y").is_ok(),
            "a free chord must be accepted"
        );
        assert!(
            validate_shortcut(&overrides, "split-right", "y").is_err(),
            "a bare key must be rejected"
        );
        assert!(
            validate_shortcut(&overrides, "split-right", "ctrl").is_err(),
            "a modifier alone must be rejected"
        );
    }

    #[test]
    fn iteration_159_shortcut_chords_normalize() {
        let keystroke = gpui::Keystroke::parse("shift-cmd-k").expect("parse");
        assert_eq!(
            chord_from_keystroke(&keystroke).as_deref(),
            Some("cmd-shift-k")
        );
        let keystroke = gpui::Keystroke::parse("ctrl-alt-=").expect("parse");
        assert_eq!(
            chord_from_keystroke(&keystroke).as_deref(),
            Some("ctrl-alt-=")
        );
        assert!(chord_from_keystroke(&gpui::Keystroke::parse("shift").expect("parse")).is_none());
    }
}
