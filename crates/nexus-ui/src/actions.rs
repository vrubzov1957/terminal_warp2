use gpui::{App, KeyBinding, actions};
use gpui_component::input::Enter;

actions!(
    nexus_prompt,
    [
        OpenHistory,
        OpenFiles,
        OpenCompletion,
        AcceptSuggestion,
        AcceptSuggestionRight,
        AcceptSuggestionWord,
        CancelOverlay,
        ClearPromptInput,
        PreviousCommand,
        NextCommand,
        PickerNext,
        PickerPrevious,
        PickerAccept,
        PickerPreviousPage,
        DeleteHistoryEntry,
        ToggleCwdFilter,
        ToggleRepositoryFilter,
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
        ToggleSshManager,
        ToggleFullScreen,
    ]
);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-r", OpenHistory, Some("NexusPrompt")),
        KeyBinding::new("ctrl-r", OpenHistory, Some("NexusOverlay")),
        KeyBinding::new("ctrl-t", OpenFiles, Some("NexusPrompt")),
        KeyBinding::new("ctrl-space", OpenCompletion, Some("NexusPrompt")),
        KeyBinding::new("tab", AcceptSuggestion, Some("NexusPrompt")),
        KeyBinding::new("right", AcceptSuggestionRight, Some("NexusPrompt")),
        KeyBinding::new("alt-right", AcceptSuggestionWord, Some("NexusPrompt")),
        KeyBinding::new("escape", CancelOverlay, Some("NexusPrompt")),
        KeyBinding::new("escape", CancelOverlay, Some("NexusOverlay")),
        KeyBinding::new("escape", CancelOverlay, Some("NexusOverlay && Input")),
        KeyBinding::new("ctrl-c", ClearPromptInput, Some("NexusPrompt")),
        KeyBinding::new("ctrl-z", ClearPromptInput, Some("NexusPrompt")),
        KeyBinding::new("ctrl-c", ClearPromptInput, Some("NexusOverlay")),
        KeyBinding::new("ctrl-z", ClearPromptInput, Some("NexusOverlay")),
        KeyBinding::new("up", PickerPrevious, Some("NexusOverlay")),
        KeyBinding::new("down", PickerNext, Some("NexusOverlay")),
        KeyBinding::new("enter", PickerAccept, Some("NexusOverlay")),
        KeyBinding::new("tab", PickerAccept, Some("NexusOverlay")),
        KeyBinding::new("shift-tab", PickerPreviousPage, Some("NexusOverlay")),
        KeyBinding::new("shift-delete", DeleteHistoryEntry, Some("NexusOverlay")),
        KeyBinding::new("ctrl-f", ToggleCwdFilter, Some("NexusOverlay")),
        KeyBinding::new("ctrl-g", ToggleRepositoryFilter, Some("NexusOverlay")),
        KeyBinding::new("cmd-t", NewTab, Some("NexusWorkspace")),
        KeyBinding::new("cmd-w", CloseTab, Some("NexusWorkspace")),
        KeyBinding::new("cmd-shift-t", ReopenClosedTab, Some("NexusWorkspace")),
        KeyBinding::new("ctrl-tab", NextTab, Some("NexusWorkspace")),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, Some("NexusWorkspace")),
        KeyBinding::new("cmd-shift-d", DuplicateTab, Some("NexusWorkspace")),
        KeyBinding::new("cmd-shift-p", TogglePinTab, Some("NexusWorkspace")),
        KeyBinding::new("cmd-alt-left", MoveTabLeft, Some("NexusWorkspace")),
        KeyBinding::new("cmd-alt-right", MoveTabRight, Some("NexusWorkspace")),
        KeyBinding::new("cmd-comma", OpenSettings, Some("NexusWorkspace")),
        KeyBinding::new("cmd-k", ClearVisualHistory, Some("NexusWorkspace")),
        KeyBinding::new("cmd-up", PreviousBlock, Some("NexusWorkspace")),
        KeyBinding::new("cmd-down", NextBlock, Some("NexusWorkspace")),
        KeyBinding::new("cmd-shift-s", ToggleSshManager, Some("NexusWorkspace")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, Some("NexusWorkspace")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("f11", ToggleFullScreen, Some("NexusWorkspace")),
        // InputState owns a more specific `Input` key context. These combined
        // bindings intentionally override its cursor/indent actions only in the
        // single-line command composer, not in settings fields or multi-line drafts.
        KeyBinding::new("up", PreviousCommand, Some("ComposerSingleLine && Input")),
        KeyBinding::new("down", NextCommand, Some("ComposerSingleLine && Input")),
        KeyBinding::new("tab", AcceptSuggestion, Some("NexusPrompt && Input")),
        KeyBinding::new("right", AcceptSuggestionRight, Some("NexusPrompt && Input")),
        KeyBinding::new(
            "alt-right",
            AcceptSuggestionWord,
            Some("NexusPrompt && Input"),
        ),
        KeyBinding::new(
            "shift-enter",
            Enter { secondary: true },
            Some("NexusPrompt && Input"),
        ),
        KeyBinding::new("ctrl-c", ClearPromptInput, Some("NexusPrompt && Input")),
        KeyBinding::new("ctrl-z", ClearPromptInput, Some("NexusPrompt && Input")),
    ]);
}
