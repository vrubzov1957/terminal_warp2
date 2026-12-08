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
        SetThemeHorizon,
        SetThemeHorizonBright,
        SetThemeLegacy,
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
        "set-theme-horizon",
        "Theme: Horizon",
        ["appearance", "colors", "theme"],
        SetThemeHorizon
    ),
    command!(
        "set-theme-horizon-bright",
        "Theme: Horizon Bright",
        ["appearance", "colors", "theme", "light"],
        SetThemeHorizonBright
    ),
    command!(
        "set-theme-legacy",
        "Theme: Legacy",
        ["appearance", "colors", "theme", "eva"],
        SetThemeLegacy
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
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl-t", OpenQuickOpen, Some("NexusPrompt")),
        #[cfg(not(target_os = "macos"))]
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
        KeyBinding::new("cmd-n", NewTab, Some("NexusWorkspace")),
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
        KeyBinding::new("cmd-comma", OpenSettings, Some("NexusWorkspace")),
        // Iteration 155 moves Rex's `Go to Session` onto Cmd+K. The old clear-terminal chord is
        // kept, one modifier up, instead of disappearing.
        KeyBinding::new("cmd-k", OpenSessionSwitcher, Some("NexusWorkspace")),
        KeyBinding::new("cmd-shift-k", ClearVisualHistory, Some("NexusWorkspace")),
        // Session-first model: Cmd+N creates a session (Rex parity); a new tab inside the current
        // session moves to Cmd+Shift+N.
        KeyBinding::new("cmd-n", NewSession, Some("NexusWorkspace")),
        KeyBinding::new("cmd-alt-n", NewTab, Some("NexusWorkspace")),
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
    fn iteration_148_has_theme_and_vertical_tab_commands() {
        for id in [
            "toggle-vertical-tabs",
            "set-theme-horizon",
            "set-theme-legacy",
            "reset-composer-height",
            "toggle-notifications",
        ] {
            assert!(COMMANDS.iter().any(|command| command.id == id), "{id}");
        }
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
}
