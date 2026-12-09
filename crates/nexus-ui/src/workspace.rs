use crate::{
    LaunchRequest, PaneView, RestoredSessionContext,
    actions::{
        BackgroundSessionsStatus, ClearVisualHistory, ClosePane, CloseSession, CloseTab,
        DecreaseTextSize, DuplicateTab, FocusPaneDown, FocusPaneLeft, FocusPaneRight, FocusPaneUp,
        IncreaseTextSize, MoveTabLeft, MoveTabRight, NewSession, NewTab, NextBlock, NextSession,
        NextTab, OpenAiPanel, OpenCommandPalette, OpenHistory, OpenHostsManager,
        OpenKeyboardShortcuts, OpenQuickOpen, OpenSessionLauncher, OpenSessionSwitcher,
        OpenSettings, PreviousBlock, PreviousSession, PreviousTab, ReconnectBackgroundSessions,
        RenameSession, ReopenClosedTab, ResetComposerHeight, ResetTextSize,
        RestartBackgroundSessions, SelectSession1, SelectSession2, SelectSession3, SelectSession4,
        SelectSession5, SelectSession6, SelectSession7, SelectSession8, SetThemeHorizon,
        SetThemeHorizonBright, SetThemeLegacy, ShowTerminal, SplitDown, SplitRight,
        StartBackgroundSessions, StopBackgroundSessions, ToggleClassicTerminal, ToggleFullScreen,
        ToggleMaximizePane, ToggleNotifications, TogglePinTab, TogglePrivateMode, ToggleSidePanel,
        ToggleVerticalTabs,
    },
    font_family_available,
    motion::{SpringValue, close_config, focus_config, overlay_config, split_config},
    native_window, normalized_font_family_names,
    pane::migrate_snapshot_output_to_store,
    resolve_runtime_terminal_font_family,
    services::{AppServices, AppToast},
    split_tree::{PaneId, SplitAxis, SplitId, SplitNode, SplitOutcome, SplitTree},
    terminal_font_family_name_is_usable,
    theme::Palette,
};
use gpui::{
    AnimationExt, AnyElement, ClipboardItem, Context, DragMoveEvent, Entity, ExternalPaths,
    FocusHandle, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    Point, Render, ScrollHandle, SharedString, Task, TextRun, Window, WindowControlArea, canvas,
    div, font, point, prelude::*, px,
};
use gpui_base::input::{InputBaseState, InputModeKind};
use gpui_component::command::{Command, CommandItem, CommandState};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::scroll::{ScrollableElement, Scrollbar, ScrollbarMode};
use gpui_component::spinner::Spinner;
use nexus_activity::{
    PersistedPaneKind, PersistedPaneState, PersistedSplitAxis, PersistedSplitNode,
    PersistedTabState, PersistedWorkspaceState, SessionTopologyStore,
};
#[cfg(feature = "mascot")]
use nexus_ai::AiActivityState;
use nexus_ai::{AiEvent, AiMessage, AiMessageRole, AiMode, AiTurnControl, AiTurnRequest};
use nexus_domain::{
    AiProviderProfile, AiProviderProfileKind, AppConfig, LayoutAxis, LayoutCommand, LayoutPane,
    LayoutPaneKind, LayoutResult, LayoutSession, LayoutSplit, LayoutTab, PaneKind,
    RunningCommandPresentation, SessionEndpoint, SessionId, SessionRecord, SessionStatus,
    TERMINAL_LINE_HEIGHT_DEFAULT, TabId, TabLineageId, UpdatePolicy, VtEngineKind, WorkspaceLayout,
    diff_layouts, generated_session_label, parse_terminal_line_height, step_terminal_line_height,
};
use nexus_history::HistoryClearScope;
use nexus_intelligence::{TargetLocation, open_local_target};
#[cfg(feature = "mascot")]
use nexus_mascot::{
    ActivityOutcome, AiActivity, AppActivitySummary, MascotState, frame_for, project_mascot_state,
};
use nexus_project_workspace::{
    ProjectWorkspaceDefinition, ProjectWorkspaceId, ProjectWorkspaceSummary,
};
use nexus_session::{IntegrationInstaller, IntegrationPlan};
use nexus_ssh::{
    AuthPrompt, AuthPromptKind, ConnectionStatus, RemoteEditState, RemoteMode, RemotePath,
    SshEvent, SshHost, SshHostDraft, SshHostId, SshHostPlatform, TransferDirection, TransferId,
    TransferRequest, TransferSnapshot, TransferState, default_infrastructure_workspace_root,
    session_command,
};
use nexus_update::{InstallMode, detect_install_mode};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// Serializes background config writes so two quick toggles cannot share the temp path.
static CONFIG_SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

const WORKSPACE_TOPOLOGY_POLL_INTERVAL: Duration = Duration::from_millis(500);
const WORKSPACE_TOPOLOGY_IDLE_POLL_INTERVAL: Duration = Duration::from_secs(2);
/// Draft text is persisted on this cadence instead of on every keystroke.
///
/// The topology clock runs at 500 ms and used to hash `draft_text`, so typing rebuilt the whole
/// `PersistedWorkspaceState` (all tabs, all block metadata) and serialized the archive twice a
/// second. A three-second debounce keeps crash-safety while removing that rewrite storm.
const WORKSPACE_DRAFT_SAVE_DEBOUNCE: Duration = Duration::from_secs(3);
/// A topology pass slower than this is a dropped frame on the interface thread.
const TOPOLOGY_SLOW_PASS: Duration = Duration::from_millis(25);
#[cfg(feature = "mascot")]
const MASCOT_EFFECTIVE_MAX_FPS: u8 = 2;
/// Per-tab block cap. Kept at 500 rather than Warp's 100: block metadata is not what fills
/// the archive. Measured on a real 28 MiB `open-sessions.json`, all block metadata together
/// (ids, timestamps, cwd, status, command) was ~20 KiB across 147 blocks — about 0.07% of the
/// file. Lowering this cap would discard restored history for no measurable size benefit, so
/// the byte and per-block-line budgets below are the levers that actually matter.
const MAX_PERSISTED_BLOCKS_PER_TAB: usize = 100;
const MAX_PERSISTED_OUTPUT_PER_TAB: usize = 4 * 1024 * 1024;
/// Warp's `MAX_SERIALIZED_STYLIZED_OUTPUT_LINES`, adopted verbatim.
///
/// The per-tab byte budget is the wrong shape on its own: one enormous command could consume
/// it and force every older block in the tab to be dropped whole. Measured on the real
/// archive, two `just run` blocks of ~20 000 lines each were 20.7 MiB of a 28 MiB file while
/// 11 of the tab's 16 blocks had already been emptied. A per-block cap keeps the recent tail
/// of *every* block instead of all of a few and none of the rest.
const MAX_PERSISTED_OUTPUT_LINES_PER_BLOCK: usize = 5000;
const SSH_HOST_PLATFORM_OPTIONS: [SshHostPlatform; 11] = [
    SshHostPlatform::Auto,
    SshHostPlatform::Linux,
    SshHostPlatform::Ubuntu,
    SshHostPlatform::Debian,
    SshHostPlatform::Fedora,
    SshHostPlatform::Rhel,
    SshHostPlatform::Centos,
    SshHostPlatform::Alpine,
    SshHostPlatform::Arch,
    SshHostPlatform::Macos,
    SshHostPlatform::Windows,
];

#[cfg(feature = "mascot")]
fn mascot_frame_delay(configured_max_fps: u8) -> Duration {
    let effective_fps = configured_max_fps.clamp(1, MASCOT_EFFECTIVE_MAX_FPS);
    Duration::from_millis(1_000_u64 / u64::from(effective_fps))
}

#[derive(Clone, Debug)]
struct WorkspaceBackgroundMetrics {
    interval_started: Instant,
    topology_polls: u64,
    topology_total: Duration,
    topology_max: Duration,
    topology_changes: u64,
    mascot_polls: u64,
    mascot_total: Duration,
    mascot_max: Duration,
    mascot_notifies: u64,
}

impl Default for WorkspaceBackgroundMetrics {
    fn default() -> Self {
        Self {
            interval_started: Instant::now(),
            topology_polls: 0,
            topology_total: Duration::ZERO,
            topology_max: Duration::ZERO,
            topology_changes: 0,
            mascot_polls: 0,
            mascot_total: Duration::ZERO,
            mascot_max: Duration::ZERO,
            mascot_notifies: 0,
        }
    }
}

impl WorkspaceBackgroundMetrics {
    fn record_topology(&mut self, elapsed: Duration, changed: bool) {
        self.topology_polls = self.topology_polls.saturating_add(1);
        self.topology_total = self.topology_total.saturating_add(elapsed);
        self.topology_max = self.topology_max.max(elapsed);
        if changed {
            self.topology_changes = self.topology_changes.saturating_add(1);
        }
        if elapsed >= TOPOLOGY_SLOW_PASS {
            // This runs on the interface thread, so a slow pass is a dropped frame. The
            // log line exists so a hang can be attributed to persistence work rather than
            // guessed at, and the threshold sits well under a 60 Hz frame budget so the
            // record appears before the stall becomes visible.
            tracing::warn!(
                target: "nexus::frames",
                elapsed_ms = elapsed.as_millis(),
                changed,
                polls = self.topology_polls,
                max_ms = self.topology_max.as_millis(),
                "workspace topology poll blocked the interface thread"
            );
        }
        self.report_if_due();
    }

    #[cfg(feature = "mascot")]
    fn record_mascot(&mut self, elapsed: Duration, notified: bool) {
        self.mascot_polls = self.mascot_polls.saturating_add(1);
        self.mascot_total = self.mascot_total.saturating_add(elapsed);
        self.mascot_max = self.mascot_max.max(elapsed);
        if notified {
            self.mascot_notifies = self.mascot_notifies.saturating_add(1);
        }
        self.report_if_due();
    }

    fn report_if_due(&mut self) {
        let interval = self.interval_started.elapsed();
        if interval < Duration::from_secs(10) {
            return;
        }
        tracing::info!(
            interval_ms = interval.as_millis(),
            topology_polls = self.topology_polls,
            topology_average_ms = duration_average_ms(self.topology_total, self.topology_polls),
            topology_max_ms = self.topology_max.as_secs_f64() * 1_000.0,
            topology_changes = self.topology_changes,
            mascot_polls = self.mascot_polls,
            mascot_average_ms = duration_average_ms(self.mascot_total, self.mascot_polls),
            mascot_max_ms = self.mascot_max.as_secs_f64() * 1_000.0,
            mascot_notifies = self.mascot_notifies,
            "workspace background performance sample"
        );
        *self = Self::default();
    }
}

#[allow(clippy::cast_precision_loss)]
fn duration_average_ms(total: Duration, samples: u64) -> f64 {
    if samples == 0 {
        0.0
    } else {
        total.as_secs_f64() * 1_000.0 / samples as f64
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WorkspaceScreen {
    Terminal,
    Hosts,
    Settings,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum SshSessionOpenIntent {
    #[default]
    ReuseArchived,
    New,
}

#[derive(Clone, Copy, Debug, Default)]
struct SshTabPresence {
    preferred_index: Option<usize>,
    live_count: usize,
    ended_count: usize,
    dormant_count: usize,
}

impl SshTabPresence {
    const fn has_tab(self) -> bool {
        self.preferred_index.is_some()
    }

    const fn has_live_session(self) -> bool {
        self.live_count > 0
    }
}

/// Stable focus handles for one SSH side-panel row.
///
/// The row, favorite and edit controls are custom divs; without tracked focus they can only be
/// reached with the mouse. `tab_index(0)` puts them in the Root tab order and `on_key_down`
/// activates them with Enter/Space, matching the Hosts page row actions.
#[derive(Clone)]
struct SshHostRowFocus {
    open: FocusHandle,
    favorite: FocusHandle,
    edit: FocusHandle,
}

impl SshHostRowFocus {
    fn new(cx: &mut Context<WorkspaceView>) -> Self {
        Self {
            open: cx.focus_handle(),
            favorite: cx.focus_handle(),
            edit: cx.focus_handle(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NotificationLevel {
    Info,
    Success,
    Warning,
    Error,
    /// Neutral, in-flight work such as a remote reconnect. Uses the theme's ordinary foreground
    /// and border instead of a semantic danger/warning colour.
    Progress,
}

#[derive(Clone, Debug)]
struct AppNotification {
    id: u64,
    title: String,
    detail: String,
    level: NotificationLevel,
    unread: bool,
}

/// A transient in-app alert in the style of the Rex connection toast. Errors persist until the
/// user closes or retries them; informational toasts expire.
#[derive(Clone, Debug)]
struct Toast {
    id: u64,
    /// Stable identity for alerts that update in place, such as `remote-reconnect:<host>`.
    key: Option<String>,
    title: String,
    detail: String,
    level: NotificationLevel,
    action: Option<ToastAction>,
}

#[derive(Clone, Debug)]
enum ToastAction {
    /// Reconnect to a remote host and open its session.
    RetryRemote { host_id: String },
    /// Retry the tunnel for one pane, then reattach that same `pane_key`.
    RetryRemotePane { host_id: String, pane_key: String },
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum SettingsSection {
    #[default]
    General,
    Terminal,
    ShellIntegration,
    Appearance,
    Themes,
    Ergonomics,
    ReviewSearch,
    Ai,
    HistoryPrivacy,
    Debug,
    KeyboardShortcuts,
    About,
}

impl SettingsSection {
    const ALL: [(Self, &'static str); 12] = [
        (Self::General, "General"),
        (Self::Terminal, "Terminal"),
        (Self::ShellIntegration, "Shell integration"),
        (Self::Appearance, "Appearance"),
        (Self::Themes, "Themes"),
        (Self::Ergonomics, "Ergonomics"),
        (Self::ReviewSearch, "Review & search"),
        (Self::Ai, "AI & Cactus"),
        (Self::HistoryPrivacy, "History & privacy"),
        (Self::Debug, "Debug"),
        (Self::KeyboardShortcuts, "Keyboard shortcuts"),
        (Self::About, "About"),
    ];

    const fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Terminal => "Terminal",
            Self::ShellIntegration => "Shell integration",
            Self::Appearance => "Appearance",
            Self::Themes => "Themes",
            Self::Ergonomics => "Ergonomics",
            Self::ReviewSearch => "Review & search",
            Self::Ai => "AI & Cactus",
            Self::HistoryPrivacy => "History & privacy",
            Self::Debug => "Debug",
            Self::KeyboardShortcuts => "Keyboard shortcuts",
            Self::About => "About",
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct SettingsSearchEntry {
    section: SettingsSection,
    title: &'static str,
    keywords: &'static str,
}

const SETTINGS_SEARCH_ENTRIES: &[SettingsSearchEntry] = &[
    #[cfg(feature = "mascot")]
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Show Nexus mascot",
        keywords: "assistant title bar icon",
    },
    #[cfg(feature = "mascot")]
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Animate mascot",
        keywords: "animation idle breathing",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Reduced motion",
        keywords: "accessibility animation",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Updates",
        keywords: "update channel release install version",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Context Omnibox",
        keywords: "composer shell search ai modes",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Workspace Search",
        keywords: "quick open ripgrep files content",
    },
    #[cfg(feature = "skills")]
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Skills and mini-apps",
        keywords: "luau packages slash command",
    },
    #[cfg(feature = "skills")]
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Mini-app completion blocks",
        keywords: "skill output terminal timeline",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Reopen closed sessions",
        keywords: "archive restore tabs",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Read-only MCP server",
        keywords: "context protocol integration",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "MCP command history",
        keywords: "history resource",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "MCP workspace search",
        keywords: "search tool",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "MCP failure summaries",
        keywords: "terminal errors context",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "MCP absolute paths",
        keywords: "privacy filesystem paths",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "MCP host labels",
        keywords: "privacy ssh remote",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "MCP protocol baseline",
        keywords: "version compatibility",
    },
    #[cfg(feature = "mascot")]
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Mascot frame asset",
        keywords: "animation toml",
    },
    SettingsSearchEntry {
        section: SettingsSection::Terminal,
        title: "Font family",
        keywords: "terminal typography monospace",
    },
    SettingsSearchEntry {
        section: SettingsSection::Terminal,
        title: "Font size",
        keywords: "terminal text zoom",
    },
    SettingsSearchEntry {
        section: SettingsSection::Terminal,
        title: "Line height",
        keywords: "terminal spacing rows typography",
    },
    SettingsSearchEntry {
        section: SettingsSection::Terminal,
        title: "TERM",
        keywords: "environment terminal type",
    },
    SettingsSearchEntry {
        section: SettingsSection::Terminal,
        title: "VT engine",
        keywords: "libghostty alacritty backend fallback NEXUS_VT_ENGINE",
    },
    SettingsSearchEntry {
        section: SettingsSection::Terminal,
        title: "Scrollback",
        keywords: "history output lines memory",
    },
    SettingsSearchEntry {
        section: SettingsSection::Terminal,
        title: "Window close behavior",
        keywords: "confirm running process",
    },
    SettingsSearchEntry {
        section: SettingsSection::Terminal,
        title: "Blink cursor",
        keywords: "caret animation",
    },
    SettingsSearchEntry {
        section: SettingsSection::Terminal,
        title: "Smooth scrolling",
        keywords: "line pixel wheel momentum scroll history",
    },
    SettingsSearchEntry {
        section: SettingsSection::Terminal,
        title: "Block syntax selector",
        keywords: "text bash python presentation header control",
    },
    SettingsSearchEntry {
        section: SettingsSection::Terminal,
        title: "Restore SSH welcome",
        keywords: "ssh motd banner welcome block remote restoration",
    },
    SettingsSearchEntry {
        section: SettingsSection::ShellIntegration,
        title: "Enable semantic blocks",
        keywords: "osc shell hooks command boundaries",
    },
    SettingsSearchEntry {
        section: SettingsSection::ShellIntegration,
        title: "Install shell integration",
        keywords: "zsh bash rc profile",
    },
    SettingsSearchEntry {
        section: SettingsSection::Appearance,
        title: "Interface font",
        keywords: "ui proportional typography family",
    },
    SettingsSearchEntry {
        section: SettingsSection::Appearance,
        title: "Interface font size",
        keywords: "ui text zoom scale",
    },
    SettingsSearchEntry {
        section: SettingsSection::Appearance,
        title: "Appearance mode",
        keywords: "system appearance follow os dark light",
    },
    SettingsSearchEntry {
        section: SettingsSection::Themes,
        title: "Dark theme",
        keywords: "rex merino colors appearance palette",
    },
    SettingsSearchEntry {
        section: SettingsSection::Themes,
        title: "Light theme",
        keywords: "rex merino colors appearance palette",
    },
    SettingsSearchEntry {
        section: SettingsSection::Appearance,
        title: "Vertical tabs",
        keywords: "sidebar rail layout tabs left",
    },
    SettingsSearchEntry {
        section: SettingsSection::Appearance,
        title: "Private input surface",
        keywords: "incognito private prompt background",
    },
    SettingsSearchEntry {
        section: SettingsSection::Ergonomics,
        title: "Enable ergonomics layer",
        keywords: "history completion highlighting",
    },
    SettingsSearchEntry {
        section: SettingsSection::Ergonomics,
        title: "Inline suggestions",
        keywords: "autosuggestions ghost text tab arrow",
    },
    SettingsSearchEntry {
        section: SettingsSection::Ergonomics,
        title: "Git context",
        keywords: "branch dirty status",
    },
    SettingsSearchEntry {
        section: SettingsSection::ReviewSearch,
        title: "Git Diff Viewer",
        keywords: "review unified split changes",
    },
    SettingsSearchEntry {
        section: SettingsSection::ReviewSearch,
        title: "Word-level differences",
        keywords: "intraline diff highlight",
    },
    SettingsSearchEntry {
        section: SettingsSection::Ai,
        title: "AI assistance",
        keywords: "ask analyze assistant",
    },
    SettingsSearchEntry {
        section: SettingsSection::Ai,
        title: "Provider endpoint",
        keywords: "openai anthropic compatible url",
    },
    SettingsSearchEntry {
        section: SettingsSection::Ai,
        title: "Model / agent preset",
        keywords: "model id agent",
    },
    SettingsSearchEntry {
        section: SettingsSection::Ai,
        title: "System prompt",
        keywords: "ai instructions",
    },
    SettingsSearchEntry {
        section: SettingsSection::Ai,
        title: "API key",
        keywords: "credential api key provider secret",
    },
    SettingsSearchEntry {
        section: SettingsSection::ReviewSearch,
        title: "Search file preview",
        keywords: "workspace search quick open file preview",
    },
    SettingsSearchEntry {
        section: SettingsSection::Ai,
        title: "Cactus command tips",
        keywords: "cactus recommendation ctrl y command tip",
    },
    SettingsSearchEntry {
        section: SettingsSection::Ai,
        title: "Cactus online fallback",
        keywords: "llm fallback provider online network",
    },
    SettingsSearchEntry {
        section: SettingsSection::HistoryPrivacy,
        title: "Local command history",
        keywords: "ctrl r persistence privacy",
    },
    SettingsSearchEntry {
        section: SettingsSection::HistoryPrivacy,
        title: "History database cap",
        keywords: "sqlite size limit",
    },
    SettingsSearchEntry {
        section: SettingsSection::HistoryPrivacy,
        title: "History status",
        keywords: "database health",
    },
    SettingsSearchEntry {
        section: SettingsSection::HistoryPrivacy,
        title: "Clear history",
        keywords: "delete cwd repository all",
    },
    SettingsSearchEntry {
        section: SettingsSection::Debug,
        title: "Repair glued history",
        keywords: "duplicate concatenated command shell zsh bash history diagnostics",
    },
    SettingsSearchEntry {
        section: SettingsSection::Debug,
        title: "Write logs to file",
        keywords: "logging rotate rotation attach report hang freeze crash persisted",
    },
    SettingsSearchEntry {
        section: SettingsSection::Debug,
        title: "Verbose debug logging",
        keywords: "debug trace verbose level file line number instrumentation",
    },
    SettingsSearchEntry {
        section: SettingsSection::Debug,
        title: "Log folder",
        keywords: "logs directory path reveal finder location",
    },
    SettingsSearchEntry {
        section: SettingsSection::KeyboardShortcuts,
        title: "New tab",
        keywords: "command t shortcut",
    },
    SettingsSearchEntry {
        section: SettingsSection::KeyboardShortcuts,
        title: "Close tab / Settings",
        keywords: "command w shortcut",
    },
    SettingsSearchEntry {
        section: SettingsSection::KeyboardShortcuts,
        title: "Reopen closed tab",
        keywords: "shift command t archive",
    },
    SettingsSearchEntry {
        section: SettingsSection::KeyboardShortcuts,
        title: "Switch tab",
        keywords: "control tab navigation",
    },
    SettingsSearchEntry {
        section: SettingsSection::KeyboardShortcuts,
        title: "History search",
        keywords: "control r",
    },
    SettingsSearchEntry {
        section: SettingsSection::KeyboardShortcuts,
        title: "File search",
        keywords: "control t command shift f",
    },
    SettingsSearchEntry {
        section: SettingsSection::KeyboardShortcuts,
        title: "Accept suggestion",
        keywords: "tab right arrow",
    },
    SettingsSearchEntry {
        section: SettingsSection::About,
        title: "Application",
        keywords: "nexus terminal",
    },
    SettingsSearchEntry {
        section: SettingsSection::About,
        title: "Version",
        keywords: "release build",
    },
    SettingsSearchEntry {
        section: SettingsSection::About,
        title: "UI runtime",
        keywords: "rust gpui",
    },
];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum SidePanelSection {
    #[default]
    Ssh,
    Workspaces,
    Ai,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum TabColor {
    #[default]
    Standard,
    Ocean,
    Teal,
    Violet,
    Rose,
    Amber,
    Moss,
}

impl TabColor {
    const ALL: [Self; 7] = [
        Self::Standard,
        Self::Ocean,
        Self::Teal,
        Self::Violet,
        Self::Rose,
        Self::Amber,
        Self::Moss,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::Ocean => "Ocean",
            Self::Teal => "Teal",
            Self::Violet => "Violet",
            Self::Rose => "Rose",
            Self::Amber => "Amber",
            Self::Moss => "Moss",
        }
    }

    fn swatch(self) -> gpui::Rgba {
        match self {
            Self::Standard => Palette::surface(),
            Self::Ocean => gpui::rgb(0x0036_5b7d),
            Self::Teal => gpui::rgb(0x0035_6c6a),
            Self::Violet => gpui::rgb(0x005b_537d),
            Self::Rose => gpui::rgb(0x0074_4f65),
            Self::Amber => gpui::rgb(0x0071_5d3e),
            Self::Moss => gpui::rgb(0x004f_684c),
        }
    }

    const fn storage_name(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Ocean => "ocean",
            Self::Teal => "teal",
            Self::Violet => "violet",
            Self::Rose => "rose",
            Self::Amber => "amber",
            Self::Moss => "moss",
        }
    }

    fn from_storage(value: &str) -> Self {
        match value {
            "ocean" => Self::Ocean,
            "teal" => Self::Teal,
            "violet" => Self::Violet,
            "rose" => Self::Rose,
            "amber" => Self::Amber,
            "moss" => Self::Moss,
            _ => Self::Standard,
        }
    }

    /// Colour accent painted as a thin strip under the pill.
    ///
    /// The tab background stays neutral in both states; only this strip carries the user's
    /// colour, matching the Rex-style chrome where the whole tab is never filled with an accent.
    fn strip(self) -> Option<gpui::Rgba> {
        match self {
            Self::Standard => None,
            custom => Some(custom.swatch()),
        }
    }
}

#[derive(Clone, Debug)]
struct TabDragPayload {
    tab_id: TabId,
    title: String,
    color: TabColor,
    width: Pixels,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct TabDragState {
    tab_id: TabId,
    origin_index: usize,
    target_index: usize,
}

struct TabDragPreview {
    title: String,
    color: TabColor,
    width: Pixels,
}

#[derive(Clone, Debug)]
struct SplitDragPayload {
    split_id: SplitId,
    index: usize,
    axis: SplitAxis,
}

struct SplitDragPreview;

#[derive(Clone, Copy)]
struct VerticalTabsDragPayload;

struct VerticalTabsDragPreview;

#[derive(Clone, Copy, Debug)]
enum PaneHeaderAction {
    SplitRight,
    SplitDown,
    Duplicate,
    Maximize,
    Close,
}

impl PaneHeaderAction {
    const fn tooltip(self) -> &'static str {
        match self {
            Self::SplitRight => "Split Right  ⌘D",
            Self::SplitDown => "Split Down  ⇧⌘D",
            Self::Duplicate => "Duplicate Pane",
            Self::Maximize => "Maximize Pane  ⇧⌘↩",
            Self::Close => "Close Pane",
        }
    }
}

/// Seed split springs so an unmaximize starts from the maximized ratios and springs back to the
/// real tree flexes instead of popping straight to the unmaximized layout.
fn seed_restore_springs(node: &SplitNode, focused: PaneId, seeds: &mut Vec<(SplitId, usize, f32)>) {
    if let SplitNode::Axis { id, children, .. } = node {
        for (index, child) in children.iter().enumerate() {
            // The branch that owned the screen starts at full width; every sibling starts at
            // essentially zero, so the first animated frame still reads as "maximized".
            let start = if split_node_contains(child, focused) {
                1.0
            } else {
                0.001
            };
            seeds.push((*id, index, start));
        }
        for child in children {
            seed_restore_springs(child, focused, seeds);
        }
    }
}

/// Whether a divider touches the closing child and should shrink with it.
///
/// Divider `index` sits before child `index`. The close removes the divider before the closing
/// child and the one after it; collapsing both to zero before removal keeps the survivors from
/// gaining the 17 px boundary in one frame at the end of the animation.
fn closing_divider_factor(divider_index: usize, closing_index: usize, remaining: f32) -> f32 {
    if divider_index == closing_index || divider_index == closing_index.saturating_add(1) {
        remaining
    } else {
        1.0
    }
}

fn split_node_contains(node: &SplitNode, pane_id: PaneId) -> bool {
    match node {
        SplitNode::Leaf { pane_id: id, .. } => *id == pane_id,
        SplitNode::Axis { children, .. } => children
            .iter()
            .any(|child| split_node_contains(child, pane_id)),
    }
}

impl Render for SplitDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size(px(0.0))
    }
}

impl Render for VerticalTabsDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size(px(0.0))
    }
}

impl Render for TabDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // GPUI preserves the cursor offset from the original hitbox when it positions a drag
        // view.  Keep this preview pixel-for-pixel compatible with the source tab geometry so
        // the tab appears to lift out of the strip instead of jumping into a detached card.
        div()
            .relative()
            .flex()
            .items_center()
            .w(self.width)
            .min_w(self.width)
            .max_w(self.width)
            .h(px(42.0))
            .flex_shrink_0()
            .overflow_hidden()
            .rounded_md()
            .bg(Palette::surface())
            .border_1()
            .border_color(rgba_opacity(Palette::foreground(), 0.10))
            .text_size(px(11.0))
            .text_color(Palette::foreground())
            .when_some(self.color.strip(), |this, strip| {
                this.child(
                    div()
                        .absolute()
                        .left(px(7.0))
                        .right(px(7.0))
                        .bottom(px(2.0))
                        .h(px(2.0))
                        .rounded_full()
                        .bg(strip),
                )
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .pl(px(52.0))
                    .pr(px(48.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(self.title.clone()),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(52.0))
                    .text_size(px(9.5))
                    .text_color(Palette::muted())
                    .child(">_"),
            )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct TabMenuState {
    tab_id: TabId,
    anchor: Point<Pixels>,
    color_submenu_open: bool,
}

struct Tab {
    id: TabId,
    /// Owning workspace session. Every tab belongs to exactly one session; the UI filters the flat
    /// tab vector by this edge instead of duplicating tab storage per session.
    session_id: SessionId,
    group: SplitTree,
    pinned: bool,
    ssh_host_id: Option<SshHostId>,
    ssh_title: Option<String>,
    project_workspace_id: Option<ProjectWorkspaceId>,
    color: TabColor,
    dormant: Option<PersistedTabState>,
    maximized: Option<PaneId>,
}

impl Tab {
    /// The pane tab-level operations read: the focused leaf.
    fn active_pane(&self) -> &Entity<PaneView> {
        self.group.focused_pane()
    }

    fn pane_count(&self) -> usize {
        self.group.leaf_count()
    }

    #[cfg(feature = "mascot")]
    fn has_running_job(&self, cx: &gpui::App) -> bool {
        let mut running = false;
        self.group.visit_leaves(&mut |_, pane: &Entity<PaneView>| {
            running |= pane.read(cx).has_running_job();
        });
        running
    }

    fn requires_close_confirmation(&self, cx: &gpui::App) -> bool {
        let mut required = false;
        self.group.visit_leaves(&mut |_, pane: &Entity<PaneView>| {
            required |= pane.read(cx).requires_close_confirmation();
        });
        required
    }

    fn close_all_sessions(&self, cx: &mut gpui::App) {
        for (_, pane) in self.group.panes() {
            pane.update(cx, |pane, _| pane.close_session());
        }
    }

    fn panes(&self) -> Vec<(PaneId, Entity<PaneView>)> {
        self.group.panes()
    }
}

#[derive(Clone, Debug)]
enum ClosedTabKind {
    Local {
        cwd: PathBuf,
    },
    Project {
        root: PathBuf,
    },
    Ssh {
        host_id: SshHostId,
    },
    /// A tab owned by a remote `nexus-daemon`. Reopening reattaches the archived `pane_key` on
    /// that host instead of spawning a local shell.
    Remote {
        host_id: String,
        cwd: PathBuf,
    },
}

#[derive(Clone, Debug)]
struct ClosedTab {
    title: String,
    session_id: SessionId,
    pinned: bool,
    color: TabColor,
    tab_lineage_id: TabLineageId,
    /// Stable daemon identity captured before the pane is detached. Reopening a local daemon tab
    /// attaches to the same live PTY instead of spawning a new shell.
    pane_key: String,
    kind: ClosedTabKind,
    command_count: usize,
}

/// One open session dropdown. The anchor is the pointer position that opened it; Rex anchors the
/// menu under the pill, so the pill passes its own lower-left corner.
#[derive(Clone, Copy, Debug)]
struct SessionSwitcherState {
    anchor: Point<Pixels>,
}

/// The right-click menu on a session row. Kept separate from `TabMenuState` because session rows
/// are not items in the tab strip.
#[derive(Clone, Copy, Debug)]
struct SessionContextMenuState {
    session_id: SessionId,
    anchor: Point<Pixels>,
}

#[derive(Clone, Debug)]
struct PendingPersistedActivation {
    index: usize,
    state: PersistedTabState,
}

/// One pane in the spring-driven close transition. The leaf stays in the tree until the split
/// springs settle, with its flex target at zero; the card keeps its pre-close content size and
/// is clipped by the shrinking card so the terminal does not reflow mid-animation.
#[derive(Clone, Copy, Debug)]
struct PaneCloseTransition {
    tab_id: TabId,
    pane_id: PaneId,
    split_id: SplitId,
    axis: SplitAxis,
    index: usize,
    start_flex: f32,
    content_size: Option<gpui::Size<Pixels>>,
}

/// One removed tab's pill, shrinking in place while the remaining tabs expand.
struct ClosingTabGhost {
    index: usize,
    session_id: SessionId,
    color: TabColor,
    title: SharedString,
    /// Rendered pill width when the tab was removed. Width is animated to zero; without this the
    /// ghost fell back to a 24 px minimum and left a small empty slot at the end of the strip.
    width: f32,
    presence: SpringValue,
}

#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
// Outcome built once per open request; boxing adds churn without a hot path.
enum ProjectWorkspaceOpenOutcome {
    Review(ProjectWorkspaceDefinition),
    Ready {
        definition: ProjectWorkspaceDefinition,
        plan: nexus_project_workspace::WorkspaceSessionPlan,
    },
}

#[derive(Debug)]
struct SystemFontCatalog {
    installed_families: Vec<String>,
    monospace_families: Vec<String>,
    staged_monospace_families: Vec<String>,
    pending_families: VecDeque<String>,
    scan_started: bool,
    loading: bool,
}

impl SystemFontCatalog {
    fn new(installed_families: Vec<String>) -> Self {
        Self {
            pending_families: installed_families.iter().cloned().collect(),
            installed_families,
            monospace_families: Vec::new(),
            staged_monospace_families: Vec::new(),
            scan_started: false,
            loading: false,
        }
    }

    fn begin_scan(&mut self) -> bool {
        if self.scan_started {
            return false;
        }
        self.scan_started = true;
        self.loading = !self.pending_families.is_empty();
        true
    }

    fn record_monospace(&mut self, family: String) -> bool {
        if self
            .staged_monospace_families
            .iter()
            .any(|known| known.eq_ignore_ascii_case(&family))
        {
            return false;
        }
        self.staged_monospace_families.push(family);
        true
    }

    fn finish_scan(&mut self) {
        self.staged_monospace_families.sort_by(|left, right| {
            let left_hack = left.eq_ignore_ascii_case("Hack");
            let right_hack = right.eq_ignore_ascii_case("Hack");
            right_hack
                .cmp(&left_hack)
                .then_with(|| left.to_lowercase().cmp(&right.to_lowercase()))
        });
        self.staged_monospace_families
            .dedup_by(|left, right| left.eq_ignore_ascii_case(right));
        self.monospace_families = std::mem::take(&mut self.staged_monospace_families);
        self.loading = false;
    }
}

// Workspace state mirrors many independent UI toggles by design.
#[allow(clippy::struct_excessive_bools)]
pub struct WorkspaceView {
    config: AppConfig,
    services: Arc<AppServices>,
    install_mode: InstallMode,
    tabs: Vec<Tab>,
    active_tab: usize,
    /// Named tab groups. Every local session has an endpoint; 155 only produces `Local`.
    sessions: Vec<SessionRecord>,
    active_session: usize,
    session_switcher: Option<SessionSwitcherState>,
    session_filter: Entity<InputState>,
    session_switcher_index: usize,
    session_rename_target: Option<SessionId>,
    session_context_menu: Option<SessionContextMenuState>,
    session_close_confirmation: Option<SessionId>,
    recently_closed: VecDeque<ClosedTab>,
    pending_reopen: Option<ClosedTab>,
    pending_persisted_activation: Option<PendingPersistedActivation>,
    topology_clock_running: bool,
    last_topology_signature: u64,
    /// Daemon layout mirror. `layout_base` is the last revision this window observed; local
    /// topology changes are diffed against it and sent as one atomic command batch.
    layout_events: Option<flume::Receiver<u64>>,
    layout_base: Option<WorkspaceLayout>,
    layout_revision: u64,
    layout_sync_enabled: bool,
    /// Session/tab membership signature. Kept separate from the persistence signature so ordinary
    /// output generations do not republish pane metadata to the daemon.
    last_session_meta_signature: u64,
    last_draft_signature: u64,
    last_draft_save_at: Option<Instant>,
    last_pressure_level: nexus_platform_memory::MemoryPressureLevel,
    background_metrics: WorkspaceBackgroundMetrics,
    tab_scroll: ScrollHandle,
    tab_menu: Option<TabMenuState>,
    tab_drag: Option<TabDragState>,
    last_tab_gap_click: Option<Instant>,
    screen: WorkspaceScreen,
    appearance_subscription: Option<gpui::Subscription>,
    command_palette_open: bool,
    command_palette: Option<Entity<CommandState>>,
    palette_opacity: SpringValue,
    tab_opacity: HashMap<TabId, SpringValue>,
    /// Per-tab pill widths. The width target changes when the tab count changes, so the spring
    /// makes remaining tabs grow while a removed pill shrinks, instead of snapping to the new
    /// slot width on the next frame.
    tab_widths: HashMap<TabId, SpringValue>,
    tab_widths_seeded: bool,
    closing_tabs: Vec<ClosingTabGhost>,
    split_motion: HashMap<(SplitId, usize), SpringValue>,
    /// True from the split/close gesture until every split spring settles. The renderer
    /// clears it at the first settled frame so the PTY geometry flush lands with the end of
    /// the motion instead of a delayed second jump.
    split_layout_animating: bool,
    pane_opacity: HashMap<PaneId, SpringValue>,
    /// Whole-card fade for a closing pane, including its border and background. Kept separate
    /// from `pane_opacity` so the inactive dim does not leak into the close and the fade uses the
    /// snappier `close_config` rather than the slower focus spring.
    pane_close_opacity: HashMap<PaneId, SpringValue>,
    pane_bounds: Rc<RefCell<HashMap<PaneId, gpui::Bounds<Pixels>>>>,
    hovered_pane: Option<PaneId>,
    pending_pane_closes: Vec<PaneCloseTransition>,
    settings_search: Entity<InputState>,
    theme_dark_scroll: ScrollHandle,
    theme_light_scroll: ScrollHandle,
    terminal_font_search: Entity<InputState>,
    terminal_line_height_input: Entity<InputState>,
    terminal_font_picker_open: bool,
    terminal_font_picker_index: usize,
    system_font_catalog: SystemFontCatalog,
    settings_section: SettingsSection,
    settings_notice: Option<String>,
    /// Transient daemon-control feedback shown over every screen, because the palette commands
    /// execute from the terminal where `settings_notice` is not rendered.
    background_notice: Option<String>,
    /// Two-step safeguard for destructive daemon controls; `Instant` expires the confirmation.
    pending_background_command: Option<(BackgroundSessionsCommand, Instant)>,
    pending_integration_plan: Option<IntegrationPlan>,
    history_clear_pending: bool,
    history_repair_pending: bool,
    history_repair_running: bool,
    /// Anchor for the uptime reported by the diagnostics snapshot.
    opened_at: Instant,
    diagnostics_running: bool,
    close_confirmation: Option<TabId>,
    window_close_pending: bool,
    allow_window_close_once: bool,
    side_panel_open: bool,
    side_panel_section: SidePanelSection,
    hosts_manager_filter: Entity<InputState>,
    project_workspace_filter: Entity<InputState>,
    project_workspace_path: Entity<InputState>,
    project_workspace_name: Entity<InputState>,
    project_workspace_form_open: bool,
    project_workspace_editing: Option<ProjectWorkspaceId>,
    project_workspace_delete_pending: Option<ProjectWorkspaceId>,
    project_workspace_search_open: bool,
    project_workspaces: Vec<ProjectWorkspaceSummary>,
    pending_project_workspace: Option<ProjectWorkspaceDefinition>,
    project_workspace_loading: bool,
    project_workspace_notice: Option<String>,
    ai_prompt: Entity<TextareaState>,
    ai_provider_name: Entity<InputState>,
    ai_provider_kind: AiProviderProfileKind,
    ai_provider_form_open: bool,
    ai_endpoint: Entity<InputState>,
    ai_model: Entity<InputState>,
    ai_system_prompt: Entity<TextareaState>,
    ai_api_key: Entity<InputState>,
    ai_messages: Vec<AiMessage>,
    ai_mode: AiMode,
    ai_include_latest_block: bool,
    ai_notice: Option<String>,
    ai_active_turn: Option<AiTurnControl>,
    ai_stream_message_id: Option<uuid::Uuid>,
    ai_input_tokens: Option<u64>,
    ai_output_tokens: Option<u64>,
    ai_scroll: ScrollHandle,
    #[cfg(feature = "mascot")]
    mascot_tick: u64,
    #[cfg(feature = "mascot")]
    mascot_last_state: MascotState,
    #[cfg(feature = "mascot")]
    mascot_clock_running: bool,
    ssh_hosts: Vec<SshHost>,
    ssh_host_row_focus: HashMap<SshHostId, SshHostRowFocus>,
    ssh_status: HashMap<SshHostId, ConnectionStatus>,
    ssh_status_detail: HashMap<SshHostId, String>,
    /// Per-leaf status keyed by `connection_id`, so two leaves of one host do not overwrite each
    /// other. Host maps above remain the tab/side-panel summary.
    ssh_connection_status: HashMap<String, ConnectionStatus>,
    ssh_connection_detail: HashMap<String, String>,
    notifications: VecDeque<AppNotification>,
    notifications_open: bool,
    next_notification_id: u64,
    toasts: VecDeque<Toast>,
    next_toast_id: u64,
    /// Remote hosts loaded from the inventory shared with `nexus hosts`.
    remote_hosts: Vec<nexus_client::RemoteHost>,
    remote_add_open: bool,
    remote_add_label: Entity<InputState>,
    remote_add_endpoint: Entity<InputState>,
    remote_connecting: Option<String>,
    ssh_filter: Entity<InputState>,
    ssh_search_open: bool,
    ssh_form_open: bool,
    ssh_editing_host: Option<SshHostId>,
    ssh_delete_pending: Option<SshHostId>,
    ssh_label: Entity<InputState>,
    ssh_hostname: Entity<InputState>,
    ssh_port: Entity<InputState>,
    ssh_username: Entity<InputState>,
    ssh_folder: Entity<InputState>,
    ssh_tags: Entity<InputState>,
    ssh_platform: SshHostPlatform,
    ssh_favorite: bool,
    ssh_enhanced_integration: bool,
    ssh_auth_prompt: Option<AuthPrompt>,
    ssh_auth_response: Entity<InputState>,
    ssh_remember_password: bool,
    ssh_connecting: Option<SshHostId>,
    transfers: HashMap<TransferId, TransferSnapshot>,
    remote_browser_host: Option<SshHostId>,
    remote_browser_path: Option<RemotePath>,
    remote_entries: Vec<nexus_ssh::RemoteEntry>,
    remote_history: Vec<RemotePath>,
    remote_history_index: Option<usize>,
    remote_browser_loading: bool,
    remote_browser_error: Option<String>,
    remote_browser_generation: u64,
    tasks: Vec<Task<()>>,
    _keystroke_trace: Option<gpui::Subscription>,
}

impl std::fmt::Debug for WorkspaceView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceView")
            .field("tab_count", &self.tabs.len())
            .field("active_tab", &self.active_tab)
            .field("recently_closed_count", &self.recently_closed.len())
            .field("screen", &self.screen)
            .field("command_palette_open", &self.command_palette_open)
            .field(
                "integration_plan_pending",
                &self.pending_integration_plan.is_some(),
            )
            .field("history_clear_pending", &self.history_clear_pending)
            .field("history_repair_running", &self.history_repair_running)
            .field("close_confirmation", &self.close_confirmation)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BackgroundSessionsCommand {
    Status,
    Start,
    Reconnect,
    Restart,
    Stop,
}

struct BackgroundSessionsOutcome {
    notice: String,
    backend: Option<crate::services::SessionBackend>,
}

impl BackgroundSessionsCommand {
    fn run(self) -> Result<BackgroundSessionsOutcome, String> {
        match self {
            Self::Status => Ok(BackgroundSessionsOutcome {
                notice: background_sessions_status_notice(),
                backend: None,
            }),
            Self::Start => nexus_client::start_global()
                .map(|client| {
                    let pid = client.status().map_or(0, |status| status.pid);
                    BackgroundSessionsOutcome {
                        notice: format!(
                            "Background sessions started (PID {pid}). New panes attach to the daemon; existing panes keep their current backend."
                        ),
                        backend: Some(crate::services::SessionBackend::Daemon(client)),
                    }
                })
                .map_err(|error| {
                    format!(
                        "Could not start background sessions: {error}. New panes stay in-process."
                    )
                }),
            Self::Reconnect => nexus_client::reconnect_global()
                .map(|client| {
                    let pid = client.status().map_or(0, |status| status.pid);
                    BackgroundSessionsOutcome {
                        notice: format!(
                            "Reconnected to background sessions (PID {pid}). Existing disconnected panes must be reopened."
                        ),
                        backend: Some(crate::services::SessionBackend::Daemon(client)),
                    }
                })
                .map_err(|error| format!("Could not reconnect to background sessions: {error}")),
            Self::Restart => nexus_client::restart_global()
                .map(|client| {
                    let pid = client.status().map_or(0, |status| status.pid);
                    BackgroundSessionsOutcome {
                        notice: format!(
                            "Background sessions restarted (PID {pid}). The old sessions ended; new panes attach to the new daemon."
                        ),
                        backend: Some(crate::services::SessionBackend::Daemon(client)),
                    }
                })
                .map_err(|error| format!("Could not restart background sessions: {error}")),
            Self::Stop => nexus_client::stop_global(true)
                .map(|()| BackgroundSessionsOutcome {
                    notice: "Background sessions stopped. Existing panes are disconnected; new panes run in-process.".to_owned(),
                    backend: Some(crate::services::SessionBackend::InProc),
                })
                .map_err(|error| format!("Could not stop background sessions: {error}")),
        }
    }
}

fn background_sessions_status_notice() -> String {
    if let Some(client) = nexus_client::global() {
        return match client.status() {
            Ok(status) => format!(
                "Background daemon running · PID {} · {} pane(s), {} alive · {} client(s) · protocol {} · idle exit {}s · {}",
                status.pid,
                status.panes,
                status.alive_panes,
                status.clients,
                status.protocol,
                status.idle_timeout_secs,
                status.socket,
            ),
            Err(error) => {
                format!("Background daemon client is connected but status failed: {error}")
            }
        };
    }
    match nexus_client::inspect_local_daemon() {
        Ok(Some(info)) if info.is_outdated() => format!(
            "This app is using in-process sessions. An older background daemon is running (PID {}, version {}, protocol {}); this build needs protocol {}. Restart Background Sessions replaces it, which ends its {} pane(s).",
            info.pid, info.product_version, info.protocol, info.required_protocol, info.alive_panes,
        ),
        Ok(Some(info)) if info.is_newer() => format!(
            "This app is using in-process sessions. The background daemon (PID {}, protocol {}) is newer than this build; update Nexus Terminal instead of replacing it.",
            info.pid, info.protocol
        ),
        Ok(Some(info)) => format!(
            "A background daemon is running (PID {}, protocol {}) but this app is not attached. Use Start to attach new panes, or Reconnect after a crash.",
            info.pid, info.protocol
        ),
        Ok(None) => {
            "Background sessions are not running; new panes use in-process sessions.".to_owned()
        }
        Err(error) => format!(
            "Background sessions are not running and the daemon could not be inspected: {error}"
        ),
    }
}

impl WorkspaceView {
    fn session_index_of(&self, id: SessionId) -> Option<usize> {
        self.sessions.iter().position(|session| session.id == id)
    }

    fn active_session_record(&self) -> &SessionRecord {
        self.sessions
            .get(self.active_session)
            .unwrap_or_else(|| &self.sessions[0])
    }

    fn active_session_id(&self) -> SessionId {
        self.active_session_record().id
    }

    /// Global `tabs` indices owned by one session, in strip order.
    fn session_tab_indices(&self, session_id: SessionId) -> Vec<usize> {
        self.tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.session_id == session_id)
            .map(|(index, _)| index)
            .collect()
    }

    fn visible_tab_indices(&self) -> Vec<usize> {
        self.session_tab_indices(self.active_session_id())
    }

    /// Position of a global tab index inside the active session's strip.
    fn visible_tab_position(&self, global_index: usize) -> Option<usize> {
        self.visible_tab_indices()
            .iter()
            .position(|index| *index == global_index)
    }

    fn scroll_active_tab_into_view(&self) {
        if let Some(position) = self.visible_tab_position(self.active_tab) {
            self.tab_scroll.scroll_to_item(position);
        }
    }

    fn scroll_tab_into_view(&self, global_index: usize) {
        if let Some(position) = self.visible_tab_position(global_index) {
            self.tab_scroll.scroll_to_item(position);
        }
    }

    /// Rebuild the session→tab edge from the flat tab vector.
    ///
    /// `Tab::session_id` is the live source of truth; `SessionRecord::tabs` is the persisted and
    /// daemon-facing copy. Rebuilding after create, close, drag or restore keeps the two from
    /// drifting without a second mutation site for every tab operation.
    fn rebuild_session_links(&mut self) {
        for index in 0..self.sessions.len() {
            let session_id = self.sessions[index].id;
            let tabs: Vec<TabId> = self
                .tabs
                .iter()
                .filter(|tab| tab.session_id == session_id)
                .map(|tab| tab.id)
                .collect();
            let active_tab = self.sessions[index]
                .active_tab
                .filter(|tab_id| tabs.contains(tab_id))
                .or_else(|| tabs.first().copied());
            self.sessions[index].tabs = tabs;
            self.sessions[index].active_tab = active_tab;
        }
        if self.sessions.is_empty() {
            let mut session = SessionRecord::main();
            session.tabs = self.tabs.iter().map(|tab| tab.id).collect();
            session.active_tab = self.tabs.first().map(|tab| tab.id);
            self.sessions.push(session);
            self.active_session = 0;
        }
        self.active_session = self.active_session.min(self.sessions.len() - 1);
        if let Some(tab) = self.tabs.get(self.active_tab)
            && tab.session_id != self.sessions[self.active_session].id
        {
            self.active_session = self
                .session_index_of(tab.session_id)
                .unwrap_or(self.active_session);
        }
    }

    /// Persist the active tab into its session before switching away or saving.
    fn sync_active_session_tab(&mut self) {
        if let Some(tab_id) = self.tabs.get(self.active_tab).map(|tab| tab.id)
            && let Some(session) = self.sessions.get_mut(self.active_session)
        {
            session.active_tab = Some(tab_id);
            session.touch();
        }
    }

    fn session_label(session: &SessionRecord) -> String {
        let label = session.label.trim();
        if label.is_empty() {
            "Session".to_owned()
        } else {
            label.to_owned()
        }
    }

    /// Activity dot for sessions that are not active: a failed background job wins over running
    /// work, which wins over anything that would ask for close confirmation. OSC 7501 agent states
    /// will feed the same signal in 157.
    fn session_activity_level(&self, session_id: SessionId, cx: &gpui::App) -> Option<bool> {
        let mut running = false;
        let mut failed = false;
        for tab in self.tabs.iter().filter(|tab| tab.session_id == session_id) {
            for (_, pane) in tab.panes() {
                let pane = pane.read(cx);
                running |= pane.has_running_job();
                running |= pane.requires_close_confirmation();
                failed |= pane.background_completion_failed().unwrap_or(false);
            }
        }
        if failed {
            Some(false)
        } else if running {
            Some(true)
        } else {
            None
        }
    }

    fn create_session(
        &mut self,
        label: String,
        cwd: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SessionId {
        self.sync_active_session_tab();
        let mut session = SessionRecord::new_local(label);
        session.root_cwd = Some(cwd.clone());
        let session_id = session.id;
        self.sessions.push(session);
        self.active_session = self.sessions.len() - 1;
        self.insert_local_tab(self.tabs.len(), false, cwd, window, cx);
        // `insert_local_tab` assigns the active session, which is the record just pushed.
        self.rebuild_session_links();
        self.session_switcher = None;
        self.session_rename_target = None;
        self.session_context_menu = None;
        self.session_filter
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
        session_id
    }

    fn create_generated_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let taken: Vec<String> = self
            .sessions
            .iter()
            .map(|session| session.label.clone())
            .collect();
        let label = generated_session_label(taken.iter().map(String::as_str));
        let cwd = self
            .tabs
            .get(self.active_tab)
            .filter(|tab| tab.ssh_host_id.is_none())
            .map(|tab| tab.active_pane().read(cx).current_cwd())
            .or_else(|| self.config.shell.initial_cwd.clone())
            .or_else(user_home_directory)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("/"));
        self.create_session(label, cwd, window, cx);
    }

    /// Switch the visible tab strip to another session.
    ///
    /// Inactive sessions stay metadata-only: no pane is attached or laid out until it becomes
    /// active. An empty session receives a local tab on activation so the window never paints a
    /// blank workspace with no composer.
    fn switch_session(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.sessions.len() {
            return;
        }
        if index == self.active_session {
            self.session_switcher = None;
            self.session_context_menu = None;
            self.focus_active(window, cx);
            cx.notify();
            return;
        }
        self.sync_active_session_tab();
        self.active_session = index;
        let session_id = self.sessions[index].id;
        let target = self.sessions[index]
            .active_tab
            .and_then(|tab_id| self.tabs.iter().position(|tab| tab.id == tab_id))
            .filter(|tab_index| self.tabs[*tab_index].session_id == session_id)
            .or_else(|| self.session_tab_indices(session_id).first().copied());
        self.session_switcher = None;
        self.session_rename_target = None;
        self.session_context_menu = None;
        self.screen = WorkspaceScreen::Terminal;
        if let Some(target) = target {
            self.active_tab = target;
            self.scroll_active_tab_into_view();
            self.activate_persisted_tab(self.active_tab, window, cx);
        } else {
            let cwd = self.sessions[index]
                .root_cwd
                .clone()
                .or_else(user_home_directory)
                .unwrap_or_else(|| PathBuf::from("/"));
            self.insert_local_tab(self.tabs.len(), false, cwd, window, cx);
        }
        self.rebuild_session_links();
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Make `index` the active tab, following it into its owning session.
    fn activate_tab_index(&mut self, index: usize) {
        if let Some(tab) = self.tabs.get(index) {
            self.active_session = self
                .session_index_of(tab.session_id)
                .unwrap_or(self.active_session);
        }
        self.active_tab = index;
        self.sync_active_session_tab();
    }

    fn next_session(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.sessions.len() < 2 {
            return;
        }
        let Ok(len) = isize::try_from(self.sessions.len()) else {
            return;
        };
        let current = isize::try_from(self.active_session).unwrap_or(0);
        let Ok(index) = usize::try_from((current + delta).rem_euclid(len)) else {
            return;
        };
        self.switch_session(index, window, cx);
    }

    fn select_session_number(
        &mut self,
        number: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if number < self.sessions.len() {
            self.switch_session(number, window, cx);
        }
    }

    fn open_session_switcher(
        &mut self,
        anchor: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.session_context_menu = None;
        self.session_rename_target = None;
        // The CLI can add or remove a host while the app is open; refresh before showing it.
        if let Ok(hosts) = self.services.remote_hosts.load() {
            self.remote_hosts = hosts;
        }
        self.session_switcher_index = self.active_session;
        self.session_filter
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.session_switcher = Some(SessionSwitcherState { anchor });
        let focus = self
            .session_filter
            .read(cx)
            .presentation()
            .focus_handle()
            .clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    fn filtered_session_indices(&self, cx: &gpui::App) -> Vec<usize> {
        let query = self.session_filter.read(cx).value().trim().to_lowercase();
        if query.is_empty() {
            return (0..self.sessions.len()).collect();
        }
        self.sessions
            .iter()
            .enumerate()
            .filter(|(_, session)| {
                Self::session_label(session).to_lowercase().contains(&query)
                    || session.root_cwd.as_ref().is_some_and(|cwd| {
                        cwd.display().to_string().to_lowercase().contains(&query)
                    })
                    || self.tabs.iter().any(|tab| {
                        tab.session_id == session.id
                            && tab
                                .active_pane()
                                .read(cx)
                                .title()
                                .to_lowercase()
                                .contains(&query)
                    })
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn accept_session_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.session_switcher.is_none() {
            return;
        }
        if let Some(target) = self.session_rename_target.take() {
            let label = self.session_filter.read(cx).value().trim().to_owned();
            if !label.is_empty()
                && let Some(index) = self.session_index_of(target)
            {
                self.sessions[index].label = label;
                self.sessions[index].touch();
            }
            self.session_switcher = None;
            self.session_context_menu = None;
            self.focus_active(window, cx);
            cx.notify();
            return;
        }
        let filtered = self.filtered_session_indices(cx);
        if filtered.is_empty() {
            // `Filter or create…`: a query with no match becomes a named session.
            let label = self.session_filter.read(cx).value().trim().to_owned();
            if !label.is_empty() {
                let cwd = self
                    .tabs
                    .get(self.active_tab)
                    .filter(|tab| tab.ssh_host_id.is_none())
                    .map(|tab| tab.active_pane().read(cx).current_cwd())
                    .or_else(user_home_directory)
                    .unwrap_or_else(|| PathBuf::from("/"));
                self.create_session(label, cwd, window, cx);
            }
            return;
        }
        let index = self
            .session_switcher_index
            .min(filtered.len().saturating_sub(1));
        self.switch_session(filtered[index], window, cx);
    }

    fn begin_session_rename(
        &mut self,
        session_id: SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.session_index_of(session_id) else {
            return;
        };
        let label = Self::session_label(&self.sessions[index]);
        self.session_rename_target = Some(session_id);
        self.session_context_menu = None;
        let anchor = self
            .session_switcher
            .map_or_else(|| point(px(80.0), px(48.0)), |switcher| switcher.anchor);
        self.session_switcher = Some(SessionSwitcherState { anchor });
        self.session_filter
            .update(cx, |input, cx| input.set_value(&label, window, cx));
        let focus = self
            .session_filter
            .read(cx)
            .presentation()
            .focus_handle()
            .clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    fn move_session(&mut self, session_id: SessionId, delta: isize, cx: &mut Context<Self>) {
        let Some(index) = self.session_index_of(session_id) else {
            return;
        };
        let original = index;
        let Ok(index) = isize::try_from(index) else {
            return;
        };
        let Ok(len) = isize::try_from(self.sessions.len()) else {
            return;
        };
        let target = index + delta;
        if target < 0 || target >= len {
            return;
        }
        let Ok(target) = usize::try_from(target) else {
            return;
        };
        self.sync_active_session_tab();
        let active_id = self.sessions[self.active_session].id;
        self.sessions.swap(original, target);
        self.active_session = self
            .session_index_of(active_id)
            .unwrap_or(self.active_session);
        self.session_context_menu = None;
        cx.notify();
    }

    /// Ask before closing a session whose panes run a foreground job.
    fn request_close_session(&mut self, session_id: SessionId, cx: &mut Context<Self>) {
        let requires_confirmation = self
            .tabs
            .iter()
            .filter(|tab| tab.session_id == session_id)
            .any(|tab| tab.requires_close_confirmation(cx));
        self.session_context_menu = None;
        if requires_confirmation {
            self.session_close_confirmation = Some(session_id);
            cx.notify();
        } else {
            self.close_session(session_id, cx);
        }
    }

    fn close_session(&mut self, session_id: SessionId, cx: &mut Context<Self>) {
        if self.sessions.len() <= 1 {
            // The window always owns at least one session. Closing the last one is a no-op rather
            // than a state with no tab strip and no way back.
            self.session_close_confirmation = None;
            cx.notify();
            return;
        }
        let Some(index) = self.session_index_of(session_id) else {
            self.session_close_confirmation = None;
            return;
        };
        let closing_tabs: Vec<usize> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.session_id == session_id)
            .map(|(index, _)| index)
            .collect();
        // Terminate only that session's panes; leave every other session untouched.
        for tab_index in closing_tabs.into_iter().rev() {
            let tab = self.tabs.remove(tab_index);
            tab.close_all_sessions(cx);
            self.tab_widths.remove(&tab.id);
            self.tab_opacity.remove(&tab.id);
            if tab_index < self.active_tab {
                self.active_tab = self.active_tab.saturating_sub(1);
            }
        }
        self.sessions.remove(index);
        let old_active = self.active_session;
        self.active_session = if index < old_active {
            old_active - 1
        } else {
            old_active.min(self.sessions.len() - 1)
        };
        let target = self.sessions[self.active_session]
            .active_tab
            .and_then(|tab_id| self.tabs.iter().position(|tab| tab.id == tab_id))
            .or_else(|| {
                self.session_tab_indices(self.sessions[self.active_session].id)
                    .first()
                    .copied()
            });
        self.active_tab = target.unwrap_or(self.active_tab.min(self.tabs.len().saturating_sub(1)));
        self.session_close_confirmation = None;
        self.rebuild_session_links();
        self.scroll_active_tab_into_view();
        self.sync_tab_activity(cx);
        cx.notify();
    }

    fn move_tab_to_index(&mut self, source_id: TabId, target_index: usize) -> bool {
        let Some(from) = self.tabs.iter().position(|tab| tab.id == source_id) else {
            return false;
        };
        let session_id = self.tabs[from].session_id;
        let mut target_index = target_index.min(self.tabs.len().saturating_sub(1));
        // A session owns a contiguous slice of the strip; a drag cannot move a tab into a
        // different session. Clamp to the last tab of the dragged tab's own session.
        if self.tabs.get(target_index).map(|tab| tab.session_id) != Some(session_id) {
            target_index = self
                .session_tab_indices(session_id)
                .last()
                .copied()
                .unwrap_or(from);
        }
        if from == target_index {
            return false;
        }
        let active_id = self.tabs.get(self.active_tab).map(|tab| tab.id);
        let tab = self.tabs.remove(from);
        let destination = target_index.min(self.tabs.len());
        self.tabs.insert(destination, tab);
        if let Some(active_id) = active_id
            && let Some(index) = self.tabs.iter().position(|tab| tab.id == active_id)
        {
            self.activate_tab_index(index);
        }
        true
    }

    fn close_other_tabs(&mut self, keep_id: TabId, cx: &mut Context<Self>) {
        let mut skipped = 0usize;
        let session_id = self
            .tabs
            .iter()
            .find(|tab| tab.id == keep_id)
            .map(|tab| tab.session_id);
        for index in (0..self.tabs.len()).rev() {
            if self.tabs[index].id == keep_id {
                continue;
            }
            if session_id.is_some_and(|session_id| self.tabs[index].session_id != session_id) {
                continue;
            }
            // "Close other tabs" is already an explicit bulk-close intent. A connected SSH
            // client used to be skipped solely because connected remote panes ask for
            // confirmation when closed individually, which made the command appear broken.
            // Keep the safety skip for local running/interactive work, but terminate remote
            // session tabs as requested; SSH transfers/forwarding are broker-owned separately.
            if self.tabs[index].ssh_host_id.is_none()
                && self.tabs[index].requires_close_confirmation(cx)
            {
                skipped += 1;
                continue;
            }
            self.close_tab_at(index, cx);
        }
        if let Some(index) = self.tabs.iter().position(|tab| tab.id == keep_id) {
            self.activate_tab_index(index);
        }
        if skipped > 0 {
            self.settings_notice = Some(format!(
                "Kept {skipped} tab(s) with running or unsaved activity; close them individually to confirm."
            ));
        }
    }

    fn close_tabs_to_right(&mut self, anchor_id: TabId, cx: &mut Context<Self>) {
        let Some(anchor) = self.tabs.iter().position(|tab| tab.id == anchor_id) else {
            return;
        };
        let session_id = self.tabs[anchor].session_id;
        let to_right: Vec<usize> = (anchor + 1..self.tabs.len())
            .filter(|index| self.tabs[*index].session_id == session_id)
            .collect();
        let mut skipped = 0usize;
        for index in to_right.into_iter().rev() {
            if self.tabs[index].ssh_host_id.is_none()
                && self.tabs[index].requires_close_confirmation(cx)
            {
                skipped += 1;
                continue;
            }
            self.close_tab_at(index, cx);
        }
        if skipped > 0 {
            self.settings_notice = Some(format!(
                "Kept {skipped} tab(s) to the right with running or unsaved activity."
            ));
        }
    }

    fn set_tab_color(&mut self, tab_id: TabId, color: TabColor) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == tab_id) else {
            return false;
        };
        if tab.color == color {
            return false;
        }
        tab.color = color;
        true
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = AppConfig::load_or_default().unwrap_or_else(|error| {
            tracing::warn!(%error, "using default configuration");
            AppConfig::default()
        });
        Self::new_with_config(window, cx, config, &LaunchRequest::default())
    }

    /// Open the window a command line asked for (see [`LaunchRequest`]).
    ///
    /// An ephemeral request (the elevated instance) starts from an empty, detached session set: it
    /// must not restore the user's tabs twice, and it must not write its own single tab back over
    /// them.
    pub fn new_for_launch(
        window: &mut Window,
        cx: &mut Context<Self>,
        config: AppConfig,
        launch: &LaunchRequest,
    ) -> Self {
        Self::new_with_config(window, cx, config, launch)
    }

    pub fn new_with_config(
        window: &mut Window,
        cx: &mut Context<Self>,
        config: AppConfig,
        launch: &LaunchRequest,
    ) -> Self {
        window.set_rem_size(px(16.0 * config.appearance.zoom));
        let installed_font_names =
            normalized_font_family_names(window.text_system().all_font_names());
        let system_font_catalog = SystemFontCatalog::new(installed_font_names);
        let install_mode = std::env::current_exe()
            .ok()
            .as_deref()
            .map_or(InstallMode::Unknown, detect_install_mode);
        let mut services = AppServices::new(&config);
        if launch.ephemeral {
            // The elevated window is a second process over the same profile: restoring the saved
            // tabs would duplicate every session in it, and saving would overwrite the tab set the
            // (non-elevated) window owns. Both directions are switched off together.
            services.session_topology = SessionTopologyStore::detached();
            tracing::info!(
                "ephemeral launch: session restore and topology persistence are disabled for this window"
            );
        }
        let services = Arc::new(services);
        // The archive still supplies snapshots, drafts and shell lineage, but it is no longer the
        // source of layout truth. The daemon layout wins whenever a local daemon is available.
        let archive_topology = services.session_topology.load().unwrap_or_else(|error| {
            tracing::warn!(%error, "open-session archive could not be restored");
            PersistedWorkspaceState::default()
        });
        let layout_result = if launch.ephemeral {
            None
        } else {
            services.daemon_client().and_then(|client| match client.layout() {
                Ok(result) => Some(result),
                Err(error) => {
                    tracing::warn!(%error, "daemon layout could not be read; using the archive");
                    None
                }
            })
        };
        let layout_events = layout_result
            .as_ref()
            .and_then(|_| services.daemon_client())
            .map(|client| client.subscribe_layout_events());
        let persisted_topology = match &layout_result {
            Some(result) => {
                nexus_activity::persisted_from_layout(&result.layout, &archive_topology)
            }
            None => archive_topology,
        };
        // Session records arrive already migrated to schema 4 by the topology store. Parsing an
        // id can still fail for a hand-edited file; that tab falls back to the first session.
        let mut restored_sessions: Vec<SessionRecord> = persisted_topology
            .sessions
            .iter()
            .map(|session| SessionRecord {
                id: uuid::Uuid::parse_str(&session.id).map_or_else(|_| SessionId::new(), SessionId),
                label: session.label.clone(),
                endpoint: match &session.endpoint {
                    nexus_activity::PersistedSessionEndpoint::Local => SessionEndpoint::Local,
                    nexus_activity::PersistedSessionEndpoint::RemoteDaemon { host_id } => {
                        SessionEndpoint::RemoteDaemon {
                            host_id: host_id.clone(),
                        }
                    }
                },
                root_cwd: session.root_cwd.clone(),
                project_workspace_id: session.project_workspace_id.clone(),
                tabs: session.tabs.clone(),
                active_tab: session.active_tab,
                created_at_ms: session.created_at_ms,
                updated_at_ms: session.updated_at_ms,
            })
            .collect();
        if restored_sessions.is_empty() {
            restored_sessions.push(SessionRecord::main());
        }
        let default_session_id = restored_sessions[0].id;
        let mut restored_tabs = Vec::new();
        for mut state in persisted_topology.tabs.iter().cloned() {
            // Move the old JSON payload into SQLite for dormant tabs too, not only the tab the
            // window activates. Otherwise a restart would keep the 26 MB archive alive until every
            // tab is visited at least once.
            migrate_snapshot_output_to_store(&mut state.snapshot);
            let previous_cwd = state.snapshot.cwd.clone();
            let command_count = state.snapshot.blocks.len();
            let restored_context = RestoredSessionContext {
                title: state.title.clone(),
                previous_cwd,
                command_count,
            };
            let pane = cx.new(|cx| {
                PaneView::new_archived(
                    window,
                    cx,
                    config.clone(),
                    Arc::clone(&services),
                    state.snapshot.clone(),
                    state.draft.clone(),
                    state.tab_lineage_id,
                    restored_context,
                )
            });
            let ssh_host_id = match &state.pane_kind {
                PersistedPaneKind::Ssh { host_id } => {
                    uuid::Uuid::parse_str(host_id).ok().map(SshHostId)
                }
                PersistedPaneKind::Local { .. } | PersistedPaneKind::Project { .. } => None,
            };
            let session_id = state
                .session_id
                .as_deref()
                .and_then(|id| uuid::Uuid::parse_str(id).ok())
                .map(SessionId)
                .filter(|id| restored_sessions.iter().any(|session| session.id == *id))
                .unwrap_or(default_session_id);
            restored_tabs.push(Tab {
                id: state.tab_id,
                session_id,
                group: SplitTree::new(pane),
                maximized: None,
                pinned: state.pinned,
                ssh_host_id,
                ssh_title: ssh_host_id.map(|_| state.title.clone()),
                project_workspace_id: None,
                color: TabColor::from_storage(&state.color),
                dormant: Some(state),
            });
        }
        // A window with nothing to restore consumes the launch request as its first tab (it is the
        // only tab it will have); a window with restored tabs appends one instead.
        let restored_from_launch_in_place = restored_tabs.is_empty() && launch.directory.is_some();
        if restored_tabs.is_empty() {
            // A launch that named a directory opens *that* tab as the window's first one instead of
            // a default tab in the process directory.
            let pane = match launch.directory.clone() {
                Some(directory) => cx.new(|cx| {
                    PaneView::new_local_at_cwd(
                        window,
                        cx,
                        config.clone(),
                        Arc::clone(&services),
                        directory,
                    )
                }),
                None => {
                    cx.new(|cx| PaneView::new(window, cx, config.clone(), Arc::clone(&services)))
                }
            };
            restored_tabs.push(Tab {
                id: TabId::new(),
                session_id: default_session_id,
                group: SplitTree::new(pane),
                maximized: None,
                pinned: false,
                ssh_host_id: None,
                ssh_title: None,
                project_workspace_id: None,
                color: TabColor::Standard,
                dormant: None,
            });
        }
        let restored_active_session = persisted_topology
            .active_session
            .as_deref()
            .and_then(|id| uuid::Uuid::parse_str(id).ok())
            .map(SessionId)
            .and_then(|id| {
                restored_sessions
                    .iter()
                    .position(|session| session.id == id)
            })
            .unwrap_or(0);
        let restored_active_tab = persisted_topology
            .active_index
            .min(restored_tabs.len().saturating_sub(1));
        let restored_active_tab = restored_tabs
            .get(restored_active_tab)
            .filter(|tab| tab.session_id == restored_sessions[restored_active_session].id)
            .map_or_else(
                || {
                    restored_tabs
                        .iter()
                        .position(|tab| {
                            tab.session_id == restored_sessions[restored_active_session].id
                        })
                        .unwrap_or(0)
                },
                |_| restored_active_tab,
            );
        let settings_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search settings")
                .clean_on_escape()
        });
        let terminal_font_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search installed monospace fonts")
                .clean_on_escape()
        });
        cx.subscribe_in(&terminal_font_search, window, |this, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.terminal_font_picker_index = 0;
                cx.notify();
            }
        })
        .detach();
        let terminal_line_height_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("1.20"));
        set_input_value(
            &terminal_line_height_input,
            format!("{:.2}", config.terminal.line_height),
            window,
            cx,
        );
        cx.subscribe_in(
            &terminal_line_height_input,
            window,
            |this, _, event, window, cx| match event {
                InputEvent::PressEnter {
                    secondary: false,
                    shift: _,
                }
                | InputEvent::Blur => {
                    this.commit_terminal_line_height_input(window, cx);
                }
                InputEvent::Change
                | InputEvent::Focus
                | InputEvent::PressEnter {
                    secondary: true, ..
                } => {}
            },
        )
        .detach();
        let project_workspace_filter = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search workspaces")
                .clean_on_escape()
        });
        let project_workspace_path = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("/path/to/project")
                .clean_on_escape()
        });
        let project_workspace_name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Optional display name")
                .clean_on_escape()
        });
        let ssh_filter = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search hosts")
                .clean_on_escape()
        });
        let hosts_manager_filter = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search by name, address, user or tag")
                .clean_on_escape()
        });
        let ssh_label = cx.new(|cx| InputState::new(window, cx).placeholder("Production API"));
        let ssh_hostname =
            cx.new(|cx| InputState::new(window, cx).placeholder("server.example.com"));
        let ssh_port = cx.new(|cx| InputState::new(window, cx).placeholder("22"));
        let ssh_username = cx.new(|cx| InputState::new(window, cx).placeholder("deploy"));
        let ssh_folder = cx.new(|cx| InputState::new(window, cx).placeholder("production/web"));
        let ssh_tags = cx.new(|cx| InputState::new(window, cx).placeholder("prod, api, eu-west"));
        let ssh_auth_response = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Authentication response")
                .masked(true)
                .clean_on_escape()
        });
        let ai_prompt = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(4)
                .soft_wrap(true)
                .placeholder("Ask about the active terminal context…")
        });
        let ai_provider_name =
            cx.new(|cx| InputState::new(window, cx).placeholder("Provider name"));
        let ai_endpoint = cx.new(|cx| InputState::new(window, cx).placeholder("Provider endpoint"));
        let ai_model = cx.new(|cx| InputState::new(window, cx).placeholder("Model ID"));
        let ai_system_prompt = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(5)
                .soft_wrap(true)
                .placeholder("Optional system prompt for this agent preset")
        });
        let ai_api_key = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("API key (encrypted local store)")
                .masked(true)
                .clean_on_escape()
        });
        set_input_value(
            &ai_system_prompt,
            config.ai.system_prompt.clone(),
            window,
            cx,
        );
        let session_filter = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Filter or create…")
                .clean_on_escape()
        });
        cx.subscribe_in(
            &session_filter,
            window,
            |this, _, event, window, cx| match event {
                InputEvent::Change => {
                    this.session_switcher_index = 0;
                    cx.notify();
                }
                InputEvent::PressEnter {
                    secondary: false,
                    shift: _,
                } => {
                    this.accept_session_switcher(window, cx);
                }
                InputEvent::Focus
                | InputEvent::Blur
                | InputEvent::PressEnter {
                    secondary: true, ..
                } => {}
            },
        )
        .detach();
        let remote_add_label = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Label (optional)")
                .clean_on_escape()
        });
        let remote_add_endpoint = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("ssh://me@host, user@host, or /sock")
                .clean_on_escape()
        });
        for input in [&remote_add_label, &remote_add_endpoint] {
            cx.subscribe_in(input, window, |this, _, event, window, cx| {
                if let InputEvent::PressEnter {
                    secondary: false, ..
                } = event
                {
                    this.accept_remote_add(window, cx);
                }
            })
            .detach();
        }
        let archive_capacity = config.session_archive.max_archives;
        let initial_dark = matches!(
            window.appearance(),
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
        );
        let mut view = Self {
            config,
            services: Arc::clone(&services),
            install_mode,
            tabs: restored_tabs,
            active_tab: restored_active_tab,
            sessions: restored_sessions,
            active_session: restored_active_session,
            session_switcher: None,
            session_filter,
            session_switcher_index: 0,
            session_rename_target: None,
            session_context_menu: None,
            session_close_confirmation: None,
            recently_closed: VecDeque::with_capacity(archive_capacity),
            pending_reopen: None,
            pending_persisted_activation: None,
            topology_clock_running: false,
            last_topology_signature: 0,
            layout_events,
            layout_base: layout_result.as_ref().map(|result| result.layout.clone()),
            layout_revision: layout_result.as_ref().map_or(0, |result| result.revision),
            layout_sync_enabled: layout_result.is_some() && !launch.ephemeral,
            last_session_meta_signature: 0,
            last_draft_signature: 0,
            last_draft_save_at: None,
            last_pressure_level: nexus_platform_memory::MemoryPressureLevel::Normal,
            background_metrics: WorkspaceBackgroundMetrics::default(),
            tab_scroll: ScrollHandle::new(),
            tab_menu: None,
            tab_drag: None,
            last_tab_gap_click: None,
            screen: WorkspaceScreen::Terminal,
            appearance_subscription: None,
            command_palette_open: false,
            command_palette: None,
            palette_opacity: SpringValue::new(0.0, overlay_config()),
            tab_opacity: HashMap::new(),
            tab_widths: HashMap::new(),
            tab_widths_seeded: false,
            closing_tabs: Vec::new(),
            split_motion: HashMap::new(),
            split_layout_animating: false,
            pane_opacity: HashMap::new(),
            pane_close_opacity: HashMap::new(),
            pane_bounds: Rc::new(RefCell::new(HashMap::new())),
            hovered_pane: None,
            pending_pane_closes: Vec::new(),
            settings_search,
            theme_dark_scroll: ScrollHandle::new(),
            theme_light_scroll: ScrollHandle::new(),
            terminal_font_search,
            terminal_line_height_input,
            terminal_font_picker_open: false,
            terminal_font_picker_index: 0,
            system_font_catalog,
            settings_section: SettingsSection::General,
            settings_notice: None,
            background_notice: None,
            pending_background_command: None,
            pending_integration_plan: None,
            history_clear_pending: false,
            history_repair_pending: false,
            history_repair_running: false,
            opened_at: Instant::now(),
            diagnostics_running: false,
            close_confirmation: None,
            window_close_pending: false,
            allow_window_close_once: false,
            side_panel_open: false,
            side_panel_section: SidePanelSection::Ssh,
            hosts_manager_filter,
            project_workspace_filter,
            project_workspace_path,
            project_workspace_name,
            project_workspace_form_open: false,
            project_workspace_editing: None,
            project_workspace_delete_pending: None,
            project_workspace_search_open: false,
            project_workspaces: Vec::new(),
            pending_project_workspace: None,
            project_workspace_loading: false,
            project_workspace_notice: None,
            ai_prompt,
            ai_provider_name,
            ai_provider_kind: AiProviderProfileKind::OpenRouter,
            ai_provider_form_open: false,
            ai_endpoint,
            ai_model,
            ai_system_prompt,
            ai_api_key,
            ai_messages: Vec::new(),
            ai_mode: AiMode::Analyze,
            ai_include_latest_block: false,
            ai_notice: None,
            ai_active_turn: None,
            ai_stream_message_id: None,
            ai_input_tokens: None,
            ai_output_tokens: None,
            ai_scroll: ScrollHandle::new(),
            #[cfg(feature = "mascot")]
            mascot_tick: 0,
            #[cfg(feature = "mascot")]
            mascot_last_state: MascotState::Idle,
            #[cfg(feature = "mascot")]
            mascot_clock_running: false,
            ssh_hosts: Vec::new(),
            ssh_host_row_focus: HashMap::new(),
            ssh_status: HashMap::new(),
            ssh_status_detail: HashMap::new(),
            ssh_connection_status: HashMap::new(),
            ssh_connection_detail: HashMap::new(),
            notifications: VecDeque::new(),
            notifications_open: false,
            next_notification_id: 1,
            toasts: VecDeque::new(),
            next_toast_id: 1,
            remote_hosts: Vec::new(),
            remote_add_open: false,
            remote_add_label,
            remote_add_endpoint,
            remote_connecting: None,
            ssh_filter,
            ssh_search_open: false,
            ssh_form_open: false,
            ssh_editing_host: None,
            ssh_delete_pending: None,
            ssh_label,
            ssh_hostname,
            ssh_port,
            ssh_username,
            ssh_folder,
            ssh_tags,
            ssh_platform: SshHostPlatform::Auto,
            ssh_favorite: false,
            ssh_enhanced_integration: false,
            ssh_auth_prompt: None,
            ssh_auth_response,
            ssh_remember_password: false,
            ssh_connecting: None,
            transfers: HashMap::new(),
            remote_browser_host: None,
            remote_browser_path: None,
            remote_entries: Vec::new(),
            remote_history: Vec::new(),
            remote_history_index: None,
            remote_browser_loading: false,
            remote_browser_error: None,
            remote_browser_generation: 0,
            tasks: Vec::new(),
            _keystroke_trace: std::env::var_os("NEXUS_KEY_TRACE").is_some().then(|| {
                // Delivery diagnostics (`NEXUS_KEY_TRACE=1`): logs every resolved
                // keystroke with the active pane's focus/ownership state. An entry
                // without a matching pane handler log means the dispatch path
                // excluded the pane; a missing entry means the event was consumed
                // upstream or never dispatched.
                cx.observe_keystrokes(|this, event, window, cx| {
                    let focused = window.focused(cx);
                    let pane_state = this.tabs.get(this.active_tab).map_or_else(
                        || "no-active-pane".to_owned(),
                        |tab| {
                            tab.active_pane()
                                .read(cx)
                                .foreground_key_delivery_state(focused.as_ref())
                        },
                    );
                    tracing::info!(
                        target: "nexus::key_trace",
                        keystroke = %event.keystroke,
                        action_dispatched = event.action.is_some(),
                        state = %pane_state
                    );
                })
            }),
        };

        view.rebuild_session_links();

        // Panes own reconnect state; the window owns where an alert appears. A small channel keeps
        // that direction explicit without reaching from a pane into a workspace entity.
        let (toast_tx, toast_rx) = flume::bounded(32);
        services.install_toast_sender(toast_tx);
        let toast_task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(toast) = toast_rx.recv_async().await {
                if this
                    .update_in(cx, |this, _window, cx| {
                        this.handle_app_toast(toast, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        view.tasks.push(toast_task);

        // Follow the OS without polling: gpui calls this immediately and again on every
        // appearance change. The shared cell lets the immediate call return without
        // re-entering the entity while it is still being constructed.
        let last_dark = Rc::new(Cell::new(initial_dark));
        let weak = cx.entity().downgrade();
        let last_dark_for_observer = Rc::clone(&last_dark);
        view.appearance_subscription = Some(window.observe_window_appearance(move |window, cx| {
            let dark = matches!(
                window.appearance(),
                gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
            );
            if last_dark_for_observer.replace(dark) == dark {
                return;
            }
            if let Some(workspace) = weak.upgrade() {
                workspace.update(cx, |workspace, cx| {
                    workspace.apply_system_appearance(dark, window, cx);
                });
            }
        }));

        let events = services.ssh.events();
        let event_task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv_async().await {
                if this
                    .update_in(cx, |this, window, cx| {
                        this.handle_ssh_event(event, window, cx);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        view.tasks.push(event_task);
        view.refresh_project_workspaces(window, cx);
        match view.services.remote_hosts.load() {
            Ok(hosts) => view.remote_hosts = hosts,
            Err(error) => tracing::warn!(%error, "remote host inventory could not be loaded"),
        }

        if let Ok(hosts) = services.ssh.list_hosts() {
            let host_task = cx.spawn_in(window, async move |this, cx| {
                if let Ok(result) = hosts.recv_async().await {
                    let _ = this.update_in(cx, |this, _, cx| {
                        match result {
                            Ok(mut hosts) => {
                                sort_ssh_hosts_for_manager(&mut hosts);
                                this.ssh_hosts = hosts;
                            }
                            Err(error) => this.settings_notice = Some(error.to_string()),
                        }
                        cx.notify();
                    });
                }
            });
            view.tasks.push(host_task);
        }
        view.sync_tab_activity(cx);
        view.ensure_font_catalog_scan(window, cx);
        #[cfg(feature = "mascot")]
        view.ensure_mascot_clock(window, cx);
        view.ensure_topology_clock(window, cx);

        // A directory request *adds* its tab to the restored set. Explorer opening a folder (or a
        // shortcut doing the same) must never cost the user the sessions they had open; the tab is
        // appended and activated, and the restored tabs keep their history. The only case already
        // handled above is a window that had nothing to restore, where the request *is* the first
        // tab.
        if let Some(directory) = launch.directory.clone()
            && !restored_from_launch_in_place
        {
            view.insert_local_tab(view.tabs.len(), false, directory.clone(), window, cx);
            tracing::info!(
                cwd = %directory.display(),
                "opened the directory this launch asked for"
            );
        }

        // Restored local and project tabs are historical context plus a new process,
        // not click-to-activate archives. Start the selected local tab immediately;
        // inactive restored tabs remain lightweight until the user selects them.
        let active_restore_is_local = view
            .tabs
            .get(view.active_tab)
            .and_then(|tab| tab.dormant.as_ref())
            .is_some_and(|state| {
                matches!(
                    &state.pane_kind,
                    PersistedPaneKind::Local { .. } | PersistedPaneKind::Project { .. }
                )
            });
        if active_restore_is_local {
            let active_index = view.active_tab;
            view.activate_persisted_tab(active_index, window, cx);
        } else {
            view.focus_active(window, cx);
        }
        view
    }

    fn commit_terminal_line_height_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.terminal_line_height_input.read(cx).value();
        let normalized = parse_terminal_line_height(&raw);
        if let Some(value) = normalized {
            self.config.terminal.line_height = value;
            set_input_value(
                &self.terminal_line_height_input,
                format!("{value:.2}"),
                window,
                cx,
            );
            self.settings_notice = None;
            self.save_config(window, cx);
        } else {
            set_input_value(
                &self.terminal_line_height_input,
                format!("{:.2}", self.config.terminal.line_height),
                window,
                cx,
            );
            self.settings_notice =
                Some("Line height must be a finite number from 0.90 to 2.50.".to_owned());
            cx.notify();
        }
    }

    fn ensure_font_catalog_scan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.system_font_catalog.begin_scan() {
            return;
        }
        if !self.system_font_catalog.loading {
            cx.notify();
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(8))
                    .await;
                let keep_running = this
                    .update_in(cx, |this, window, cx| {
                        let started = Instant::now();
                        for _ in 0..16 {
                            let Some(family) =
                                this.system_font_catalog.pending_families.pop_front()
                            else {
                                this.system_font_catalog.finish_scan();
                                cx.notify();
                                break;
                            };
                            if font_family_is_terminal_monospace(window, &family) {
                                this.system_font_catalog.record_monospace(family);
                            }
                        }
                        tracing::trace!(
                            elapsed_ms = started.elapsed().as_secs_f64() * 1_000.0,
                            remaining = this.system_font_catalog.pending_families.len(),
                            staged_monospace_families =
                                this.system_font_catalog.staged_monospace_families.len(),
                            "system terminal font catalog batch classified privately"
                        );
                        this.system_font_catalog.loading
                    })
                    .unwrap_or(false);
                if !keep_running {
                    break;
                }
            }
        });
        self.tasks.push(task);
    }

    fn render_terminal_font_picker(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self
            .terminal_font_search
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let current = self.config.terminal.resolved_font_family().to_owned();
        let families = self
            .system_font_catalog
            .monospace_families
            .iter()
            .filter(|family| query.is_empty() || family.to_lowercase().contains(&query))
            .take(160)
            .cloned()
            .collect::<Vec<_>>();
        let loading = self.system_font_catalog.loading;
        if self.terminal_font_picker_index >= families.len() {
            self.terminal_font_picker_index = families.len().saturating_sub(1);
        }
        let keyboard_families = families.clone();
        let keyboard_index = self.terminal_font_picker_index;
        let current_available =
            font_family_available(&self.system_font_catalog.installed_families, &current);
        let runtime_family = resolve_runtime_terminal_font_family(
            &current,
            &self.system_font_catalog.installed_families,
        );

        let panel = div()
            .id("terminal-font-picker-panel")
            .absolute()
            .top(px(136.0))
            .right(px(54.0))
            .w(px(360.0))
            .h(px(352.0))
            .occlude()
            .rounded_lg()
            .border_1()
            .border_color(Palette::border())
            .bg(Palette::surface_raised())
            .p_2()
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(Input::new(&self.terminal_font_search))
            .child(
                div()
                    .mt_2()
                    .h(px(276.0))
                    .overflow_y_scrollbar()
                    .when(loading, |this| {
                        this.child(
                            div()
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.0))
                                .text_color(Palette::faint())
                                .child("Loading fonts…"),
                        )
                    })
                    .when(!loading, |this| {
                        this.children(families.into_iter().enumerate().map(|(index, family)| {
                            let chosen = family.eq_ignore_ascii_case(&current);
                            let keyboard_selected = index == keyboard_index;
                            let selected_family = family.clone();
                            div()
                                .id(SharedString::from(format!("terminal-font-{family}")))
                                .cursor_pointer()
                                .rounded_md()
                                .px_3()
                                .py_2()
                                .text_size(px(10.5))
                                .text_color(if chosen {
                                    Palette::accent()
                                } else {
                                    Palette::foreground()
                                })
                                .bg(if chosen || keyboard_selected {
                                    Palette::accent_soft()
                                } else {
                                    Palette::surface()
                                })
                                .hover(|this| this.bg(Palette::surface_muted()))
                                .child(family)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.config
                                        .terminal
                                        .font_family
                                        .clone_from(&selected_family);
                                    this.config.terminal.font_family_customized = true;
                                    this.config.appearance.typography_customized = true;
                                    this.terminal_font_picker_open = false;
                                    this.save_config(window, cx);
                                }))
                        }))
                    }),
            )
            .when(!current_available, |this| {
                this.child(
                    div()
                        .mt_1()
                        .px_2()
                        .text_size(px(9.0))
                        .text_color(Palette::warning())
                        .child(format!("{current} unavailable · runtime {runtime_family}")),
                )
            })
            .when(
                !loading && self.system_font_catalog.monospace_families.is_empty(),
                |this| {
                    this.child(
                        div()
                            .mt_1()
                            .px_2()
                            .text_size(px(9.0))
                            .text_color(Palette::faint())
                            .child("No terminal-capable monospace families were discovered."),
                    )
                },
            );

        div()
            .id("terminal-font-picker-overlay")
            .absolute()
            .inset_0()
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.to_ascii_lowercase();
                match key.as_str() {
                    "escape" => {
                        this.terminal_font_picker_open = false;
                        cx.stop_propagation();
                        cx.notify();
                    }
                    "up" => {
                        this.terminal_font_picker_index =
                            this.terminal_font_picker_index.saturating_sub(1);
                        cx.stop_propagation();
                        cx.notify();
                    }
                    "down" => {
                        if !keyboard_families.is_empty() {
                            this.terminal_font_picker_index = (this.terminal_font_picker_index + 1)
                                .min(keyboard_families.len().saturating_sub(1));
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }
                    "enter" => {
                        if let Some(family) = keyboard_families
                            .get(this.terminal_font_picker_index)
                            .cloned()
                        {
                            this.config.terminal.font_family = family;
                            this.config.terminal.font_family_customized = true;
                            this.config.appearance.typography_customized = true;
                            this.terminal_font_picker_open = false;
                            this.save_config(window, cx);
                        }
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .child(div().absolute().inset_0().on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.terminal_font_picker_open = false;
                    cx.notify();
                }),
            ))
            .child(panel)
    }

    #[cfg(feature = "mascot")]
    fn ensure_mascot_clock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let terminal_busy = self
            .tabs
            .get(self.active_tab)
            .is_some_and(|tab| tab.has_running_job(cx));
        if terminal_busy {
            // Terminal animation owns the presentation budget while a command is producing
            // output. Mascot state remains event-driven and resumes after the job completes.
            self.mascot_clock_running = false;
            return;
        }
        if self.mascot_clock_running
            || !self.config.mascot.enabled
            || !self.config.mascot.animation
            || self.config.appearance.reduced_motion
            || !window.is_window_active()
        {
            return;
        }
        let state = project_mascot_state(self.mascot_summary(cx));
        if !mascot_state_needs_animation(state) {
            self.mascot_last_state = state;
            self.mascot_tick = 0;
            return;
        }

        self.mascot_clock_running = true;
        // Only genuinely animated mascot states own a clock. Idle/success/error/offline faces are
        // event-driven and therefore cannot wake/repaint the terminal viewport periodically.
        let frame_delay = mascot_frame_delay(self.config.mascot.max_fps);
        let mascot_task = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(frame_delay).await;
                let keep_running = this.update_in(cx, |this, window, cx| {
                    let started = Instant::now();
                    let terminal_busy = this
                        .tabs
                        .get(this.active_tab)
                        .is_some_and(|tab| tab.has_running_job(cx));
                    if terminal_busy
                        || !this.config.mascot.enabled
                        || !this.config.mascot.animation
                        || this.config.appearance.reduced_motion
                        || !window.is_window_active()
                    {
                        this.mascot_clock_running = false;
                        this.background_metrics
                            .record_mascot(started.elapsed(), false);
                        return false;
                    }
                    let state = project_mascot_state(this.mascot_summary(cx));
                    if !mascot_state_needs_animation(state) {
                        let notified = state != this.mascot_last_state;
                        this.mascot_last_state = state;
                        this.mascot_tick = 0;
                        this.mascot_clock_running = false;
                        if notified {
                            cx.notify();
                        }
                        this.background_metrics
                            .record_mascot(started.elapsed(), notified);
                        return false;
                    }

                    let notified = if state == this.mascot_last_state {
                        let current = frame_for(state, this.mascot_tick, false);
                        this.mascot_tick = this.mascot_tick.wrapping_add(1);
                        let next = frame_for(state, this.mascot_tick, false);
                        if current.face == next.face {
                            false
                        } else {
                            cx.notify();
                            true
                        }
                    } else {
                        this.mascot_last_state = state;
                        this.mascot_tick = 0;
                        cx.notify();
                        true
                    };
                    this.background_metrics
                        .record_mascot(started.elapsed(), notified);
                    true
                });
                if !matches!(keep_running, Ok(true)) {
                    break;
                }
            }
        });
        self.tasks.push(mascot_task);
    }

    #[cfg(not(feature = "mascot"))]
    #[allow(clippy::unused_self)]
    fn ensure_mascot_clock(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn ensure_topology_clock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.topology_clock_running {
            return;
        }
        self.topology_clock_running = true;
        let task = cx.spawn_in(window, async move |this, cx| {
            let mut poll_interval = WORKSPACE_TOPOLOGY_POLL_INTERVAL;
            loop {
                cx.background_executor().timer(poll_interval).await;
                let next_interval = this.update_in(cx, |this, window, cx| {
                    let started = Instant::now();
                    let signature = this.topology_signature(cx);
                    let session_meta_signature = this.session_meta_signature(cx);
                    let draft_signature = this.draft_signature(cx);
                    let topology_changed = signature != this.last_topology_signature;
                    if session_meta_signature != this.last_session_meta_signature {
                        this.last_session_meta_signature = session_meta_signature;
                        this.publish_session_metadata(cx);
                    }
                    // Draft-only changes are saved on a slow debounce: the draft belongs in the
                    // archive, but not at the 500 ms topology cadence.
                    let draft_due = draft_signature != this.last_draft_signature
                        && this
                            .last_draft_save_at
                            .is_none_or(|at| at.elapsed() >= WORKSPACE_DRAFT_SAVE_DEBOUNCE);
                    let changed = topology_changed || draft_due;
                    let pressure = nexus_platform_memory::current_level();
                    if pressure != this.last_pressure_level {
                        this.last_pressure_level = pressure;
                        for tab in &this.tabs {
                            for (_, pane) in tab.panes() {
                                pane.update(cx, |pane, cx| {
                                    pane.handle_memory_pressure(pressure, cx);
                                });
                            }
                        }
                        if pressure.is_critical() {
                            nexus_platform_memory::relieve_allocator_pressure_in_background();
                        }
                    }
                    // Durable output chunks load on a reader thread. Repaint exactly once when a
                    // batch lands instead of polling each pane's timeline on a timer.
                    if nexus_output_store::global().is_some_and(|store| store.take_updates() > 0) {
                        for tab in &this.tabs {
                            for (_, pane) in tab.panes() {
                                pane.update(cx, |_, cx| cx.notify());
                            }
                        }
                    }
                    // Mirror the local layout into the daemon (or adopt an external change). This
                    // runs every tick, not only when the archive signature changes: a CLI split
                    // arrives as a layout event, and a divider drag changes flexes without
                    // changing pane identity.
                    let layout_active = this.layout_sync_tick(window, cx);
                    if changed {
                        this.last_topology_signature = signature;
                        this.last_draft_signature = draft_signature;
                        this.last_draft_save_at = Some(Instant::now());
                        // Child status remains visible through normal entity notifications. This
                        // clock is a persistence safety net, so unchanged topology backs off to a
                        // low idle cadence instead of waking the UI thread twice per second forever.
                        cx.notify();
                        let state = this.persisted_workspace_state(cx);
                        // The store owns one coalescing writer thread, so a burst of topology
                        // changes can no longer accumulate detached threads that each pin a full
                        // snapshot (and its multi-megabyte output) while waiting for the save lock.
                        this.services.session_topology.save_async(state);
                        this.write_visual_test_topology(cx);
                    }
                    this.background_metrics
                        .record_topology(started.elapsed(), changed);
                    if changed || layout_active {
                        WORKSPACE_TOPOLOGY_POLL_INTERVAL
                    } else {
                        WORKSPACE_TOPOLOGY_IDLE_POLL_INTERVAL
                    }
                });
                let Ok(next_interval) = next_interval else {
                    break;
                };
                poll_interval = next_interval;
            }
        });
        self.tasks.push(task);
    }

    /// One pass of the GUI ⇄ daemon layout mirror.
    ///
    /// The daemon is the layout writer; this window keeps an entity graph for rendering. A local
    /// topology change is translated into one explicit command batch and sent with the last
    /// observed revision as a guard. A CLI change arrives as `LayoutChanged`; when this window has
    /// no unsynced local change it is adopted, so both clients converge without duplicate panes.
    ///
    /// Returns `true` when the pass did work, so the topology clock can poll at its fast cadence
    /// until the mirror is quiet again.
    fn layout_sync_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.layout_sync_enabled {
            return false;
        }
        let Some(client) = self.services.daemon_client() else {
            return false;
        };

        let mut latest_event: Option<u64> = None;
        if let Some(receiver) = &self.layout_events {
            while let Ok(revision) = receiver.try_recv() {
                latest_event = Some(latest_event.map_or(revision, |current| current.max(revision)));
            }
        }

        let Some(base) = self.layout_base.clone() else {
            return self.fetch_and_adopt_layout(window, cx);
        };
        let current = self.workspace_layout_snapshot(cx);
        let commands = diff_layouts(&base, &current);
        let external = latest_event.is_some_and(|revision| revision > base.revision);

        if commands.is_empty() {
            if external {
                return self.fetch_and_adopt_layout(window, cx);
            }
            return false;
        }

        if external {
            // A CLI or another window changed the layout before this local change reached the
            // daemon. The daemon stays authoritative: adopt its revision and discard the local
            // topology change rather than issuing commands against a base that no longer exists.
            let adopted = self.fetch_and_adopt_layout(window, cx);
            if adopted {
                self.settings_notice = Some(
                    "The layout was changed elsewhere; this window adopted the daemon layout."
                        .to_owned(),
                );
            }
            return adopted;
        }

        let key = layout_batch_key(base.revision, &commands);
        match client.mutate_layout_batch(Some(base.revision), Some(&key), commands) {
            Ok(result) => {
                self.layout_revision = result.revision;
                self.layout_base = Some(result.layout);
                true
            }
            Err(nexus_client::DaemonError::Remote {
                code: nexus_ipc::ErrorCode::Conflict,
                ..
            }) => {
                // Another writer landed between our read and write. Re-read and let the next
                // tick diff against the authoritative layout.
                tracing::warn!("layout mirror conflicted; re-reading the daemon layout");
                self.fetch_and_adopt_layout(window, cx)
            }
            Err(error) => {
                // A rejected command is a mirror bug, not a race. Re-read once so the next diff
                // starts from reality, then drop back to the idle cadence instead of retrying the
                // same invalid batch at the fast poll rate.
                tracing::warn!(%error, "layout mirror rejected; re-reading the daemon layout");
                let _ = self.fetch_and_adopt_layout(window, cx);
                false
            }
        }
    }

    fn fetch_and_adopt_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(client) = self.services.daemon_client() else {
            return false;
        };
        match client.layout() {
            Ok(result) => self.adopt_daemon_layout(result, window, cx),
            Err(error) => {
                tracing::warn!(%error, "daemon layout could not be re-read");
                false
            }
        }
    }

    /// Replace the rendering graph with a daemon layout while reusing every pane entity whose
    /// `pane_key` survives. Reuse is what keeps a CLI split from reattaching (and flickering) the
    /// panes this window already shows.
    fn adopt_daemon_layout(
        &mut self,
        result: LayoutResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let layout = result.layout;
        if layout
            .sessions
            .iter()
            .all(|session| session.tabs.is_empty())
        {
            // Never strand the window with no surface to render. Accept the empty revision so
            // the next mirror pass re-creates the local tabs on the daemon instead of leaving
            // this window permanently divergent from an empty store.
            self.layout_revision = result.revision;
            self.layout_base = Some(layout);
            return false;
        }
        let config = self.config.clone();
        let services = Arc::clone(&self.services);
        let mut existing: HashMap<String, Entity<PaneView>> = HashMap::new();
        for tab in &self.tabs {
            for (_, pane) in tab.panes() {
                existing.insert(pane.read(cx).pane_key().to_owned(), pane.clone());
            }
        }

        let mut sessions = Vec::new();
        let mut tabs = Vec::new();
        for session_layout in &layout.sessions {
            let mut record = self
                .sessions
                .iter()
                .find(|session| session.id == session_layout.id)
                .cloned()
                .unwrap_or_else(|| SessionRecord::new_local(session_layout.label.clone()));
            record.id = session_layout.id;
            record.label.clone_from(&session_layout.label);
            record.endpoint.clone_from(&session_layout.endpoint);
            record.root_cwd = session_layout.root_cwd.as_ref().map(PathBuf::from);
            record
                .project_workspace_id
                .clone_from(&session_layout.project_workspace_id);
            record.tabs.clear();
            record.active_tab = session_layout.active_tab;
            sessions.push(record);

            for tab_layout in &session_layout.tabs {
                if let Some(tab) = Self::build_adopted_tab(
                    session_layout,
                    tab_layout,
                    &existing,
                    &config,
                    &services,
                    window,
                    cx,
                ) {
                    tabs.push(tab);
                }
            }
        }

        if tabs.is_empty() {
            return false;
        }

        let placed: std::collections::HashSet<String> = tabs
            .iter()
            .flat_map(Tab::panes)
            .filter_map(|(_, pane)| {
                (!pane.read(cx).is_dormant()).then(|| pane.read(cx).pane_key().to_owned())
            })
            .collect();
        for tab in &self.tabs {
            for (_, pane) in tab.panes() {
                let key = pane.read(cx).pane_key().to_owned();
                if !placed.contains(&key) {
                    pane.update(cx, |pane, _| pane.close_session());
                }
            }
        }

        let previous_active_id = self.tabs.get(self.active_tab).map(|tab| tab.id);
        let previous_focus = self
            .tabs
            .get(self.active_tab)
            .map(|tab| tab.active_pane().read(cx).pane_key().to_owned());
        self.sessions = sessions;
        self.tabs = tabs;
        self.active_session = layout
            .active_session
            .and_then(|id| self.sessions.iter().position(|session| session.id == id))
            .unwrap_or(0);
        let active_session_id = self
            .sessions
            .get(self.active_session)
            .map(|session| session.id);
        let active_tab = self
            .sessions
            .get(self.active_session)
            .and_then(|session| session.active_tab)
            .and_then(|tab_id| self.tabs.iter().position(|tab| tab.id == tab_id))
            .or_else(|| {
                active_session_id.and_then(|session_id| {
                    self.tabs
                        .iter()
                        .position(|tab| tab.session_id == session_id)
                })
            })
            .unwrap_or(0);
        self.active_tab = active_tab.min(self.tabs.len().saturating_sub(1));

        // Adopting an external layout can move or remove indices that an in-flight close ghost
        // still points at; drop the animation state rather than animate the wrong slot.
        self.closing_tabs.clear();
        let live_tabs: std::collections::HashSet<TabId> =
            self.tabs.iter().map(|tab| tab.id).collect();
        self.tab_opacity.retain(|id, _| live_tabs.contains(id));
        self.tab_widths.retain(|id, _| live_tabs.contains(id));
        for tab in &self.tabs {
            self.tab_opacity
                .entry(tab.id)
                .or_insert_with(|| SpringValue::new(0.0, focus_config()));
            self.tab_widths
                .entry(tab.id)
                .or_insert_with(|| SpringValue::new(0.0, split_config()));
        }

        self.rebuild_session_links();
        self.layout_revision = result.revision;
        self.layout_base = Some(layout);
        self.last_topology_signature = 0;
        self.last_session_meta_signature = 0;
        // A CLI change never moves the app-wide active tab, so adoption must not yank keyboard
        // focus away from whatever input the user is editing. Only a genuinely different active
        // tab is focused.
        let active_id_changed =
            self.tabs.get(self.active_tab).map(|tab| tab.id) != previous_active_id;
        let focus_changed = self
            .tabs
            .get(self.active_tab)
            .map(|tab| tab.active_pane().read(cx).pane_key().to_owned())
            != previous_focus;
        if active_id_changed || focus_changed {
            self.focus_active(window, cx);
        }
        cx.notify();
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn build_adopted_tab(
        session: &LayoutSession,
        tab_layout: &LayoutTab,
        existing: &HashMap<String, Entity<PaneView>>,
        config: &AppConfig,
        services: &Arc<AppServices>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Tab> {
        let missing = tab_layout
            .panes
            .iter()
            .any(|pane| !existing.contains_key(&pane.pane_key));
        let all_shell = session.project_workspace_id.is_none()
            && tab_layout
                .panes
                .iter()
                .all(|pane| matches!(pane.kind, LayoutPaneKind::Shell));
        if missing && !all_shell {
            // Remote and project leaves need the normal connect path, so keep the tab dormant
            // until the user activates it. 156C-2 only mirrors external local-shell changes.
            return Some(Self::dormant_tab_from_layout(
                session, tab_layout, config, services, window, cx,
            ));
        }

        let mut ids: HashMap<String, PaneId> = HashMap::new();
        let mut entities: HashMap<String, Entity<PaneView>> = HashMap::new();
        for (index, pane_layout) in tab_layout.panes.iter().enumerate() {
            ids.insert(pane_layout.pane_key.clone(), PaneId((index + 1) as u64));
            if let Some(entity) = existing.get(&pane_layout.pane_key) {
                entities.insert(pane_layout.pane_key.clone(), entity.clone());
                continue;
            }
            let cwd = pane_layout
                .cwd
                .as_ref()
                .map(PathBuf::from)
                .or_else(|| session.root_cwd.as_ref().map(PathBuf::from))
                .or_else(user_home_directory)
                .unwrap_or_else(|| PathBuf::from("/"));
            let context = RestoredSessionContext {
                title: pane_layout.title.clone(),
                previous_cwd: Some(cwd.clone()),
                command_count: 0,
            };
            let lineage = tab_layout.tab_lineage_id.unwrap_or_default();
            let entity = cx.new(|cx| {
                PaneView::new_restored_local(
                    window,
                    cx,
                    config.clone(),
                    Arc::clone(services),
                    cwd,
                    lineage,
                    context,
                    Some(pane_layout.pane_key.clone()),
                )
            });
            entities.insert(pane_layout.pane_key.clone(), entity);
        }

        let mut next_split = 0;
        let root = tab_layout
            .split
            .as_ref()
            .and_then(|split| layout_split_to_tree(split, &entities, &ids, &mut next_split, 0))
            .or_else(|| {
                tab_layout.panes.first().and_then(|pane_layout| {
                    let pane_id = *ids.get(&pane_layout.pane_key)?;
                    entities
                        .get(&pane_layout.pane_key)
                        .map(|entity| SplitNode::Leaf {
                            pane_id,
                            pane: entity.clone(),
                        })
                })
            })?;
        let mut leaf_ids = Vec::new();
        split_collect_leaf_ids(&root, &mut leaf_ids);
        let focused = tab_layout
            .focused_pane
            .as_ref()
            .and_then(|key| ids.get(key))
            .copied()
            .filter(|id| leaf_ids.contains(id))
            .or_else(|| leaf_ids.first().copied())?;
        let (ssh_host_id, project_workspace_id) = adopted_tab_identity(tab_layout);

        Some(Tab {
            id: tab_layout.id,
            session_id: session.id,
            group: SplitTree::from_parts(root, focused),
            maximized: None,
            pinned: tab_layout.pinned,
            ssh_host_id,
            ssh_title: ssh_host_id.map(|_| tab_layout.title.clone()),
            project_workspace_id,
            color: TabColor::from_storage(&tab_layout.color),
            dormant: None,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn dormant_tab_from_layout(
        session: &LayoutSession,
        tab_layout: &LayoutTab,
        config: &AppConfig,
        services: &Arc<AppServices>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Tab {
        let state = persisted_tab_from_layout(session, tab_layout);
        let context = RestoredSessionContext {
            title: state.title.clone(),
            previous_cwd: None,
            command_count: 0,
        };
        let pane = cx.new(|cx| {
            PaneView::new_archived(
                window,
                cx,
                config.clone(),
                Arc::clone(services),
                state.snapshot.clone(),
                state.draft.clone(),
                state.tab_lineage_id,
                context,
            )
        });
        let (ssh_host_id, project_workspace_id) = adopted_tab_identity(tab_layout);
        Tab {
            id: tab_layout.id,
            session_id: session.id,
            group: SplitTree::new(pane),
            maximized: None,
            pinned: tab_layout.pinned,
            ssh_host_id,
            ssh_title: ssh_host_id.map(|_| tab_layout.title.clone()),
            project_workspace_id,
            color: TabColor::from_storage(&tab_layout.color),
            dormant: Some(state),
        }
    }

    /// Project the live entity graph into the daemon layout model. Dormant tabs have no live split
    /// tree, so their last daemon entry is preserved verbatim (pinning/color still come from the
    /// visible tab). Pane titles are inherited from the base entry: the tab strip derives its
    /// title from cwd, and mirroring that into the layout on every `cd` would rewrite the file for
    /// no layout change.
    fn workspace_layout_snapshot(&self, cx: &gpui::App) -> WorkspaceLayout {
        let base_tab = |session_id: SessionId, tab_id: TabId| -> Option<LayoutTab> {
            self.layout_base
                .as_ref()?
                .sessions
                .iter()
                .find(|session| session.id == session_id)?
                .tabs
                .iter()
                .find(|tab| tab.id == tab_id)
                .cloned()
        };
        let mut layout = WorkspaceLayout {
            schema_version: nexus_domain::LAYOUT_SCHEMA_VERSION,
            revision: self.layout_revision,
            active_session: self
                .sessions
                .get(self.active_session)
                .map(|session| session.id),
            sessions: Vec::new(),
        };
        for session in &self.sessions {
            let mut layout_session = LayoutSession {
                id: session.id,
                label: Self::session_label(session),
                endpoint: session.endpoint.clone(),
                root_cwd: session
                    .root_cwd
                    .as_ref()
                    .map(|path| path.display().to_string()),
                project_workspace_id: session.project_workspace_id.clone(),
                active_tab: session.active_tab,
                tabs: Vec::new(),
            };
            for tab in self.tabs.iter().filter(|tab| tab.session_id == session.id) {
                let previous = base_tab(session.id, tab.id);
                if tab.dormant.is_some()
                    && let Some(mut preserved) = previous
                {
                    preserved.pinned = tab.pinned;
                    tab.color.storage_name().clone_into(&mut preserved.color);
                    layout_session.tabs.push(preserved);
                    continue;
                }

                let mut keys = HashMap::new();
                let mut panes = Vec::new();
                for (pane_id, entity) in tab.panes() {
                    let pane = entity.read(cx);
                    let key = pane.pane_key().to_owned();
                    let title = previous
                        .as_ref()
                        .and_then(|previous| {
                            previous.panes.iter().find(|pane| pane.pane_key == key)
                        })
                        .map_or_else(
                            || tab.ssh_title.clone().unwrap_or_else(|| pane.title()),
                            |previous| previous.title.clone(),
                        );
                    panes.push(LayoutPane {
                        pane_key: key.clone(),
                        title,
                        kind: layout_pane_kind(pane),
                        cwd: Some(pane.current_cwd().display().to_string()),
                    });
                    keys.insert(pane_id, key);
                }
                let focused_pane = keys.get(&tab.group.focused()).cloned();
                let split = layout_split_from_tree(tab.group.root(), &keys);
                let title = previous.as_ref().map_or_else(
                    || {
                        tab.ssh_title
                            .clone()
                            .unwrap_or_else(|| tab.active_pane().read(cx).title())
                    },
                    |previous| previous.title.clone(),
                );
                let tab_lineage_id = previous
                    .as_ref()
                    .and_then(|previous| previous.tab_lineage_id)
                    .or_else(|| Some(tab.active_pane().read(cx).tab_lineage_id()));
                layout_session.tabs.push(LayoutTab {
                    id: tab.id,
                    title,
                    pinned: tab.pinned,
                    color: tab.color.storage_name().to_owned(),
                    tab_lineage_id,
                    focused_pane,
                    panes,
                    split,
                });
            }
            layout.sessions.push(layout_session);
        }
        layout
    }

    /// Hash only the workspace-session → tab → pane identity. Unlike `topology_signature` this is
    /// stable while commands produce output, so the daemon metadata is not rewritten every tick.
    fn session_meta_signature(&self, cx: &gpui::App) -> u64 {
        let mut hasher = DefaultHasher::new();
        for session in &self.sessions {
            session.id.to_string().hash(&mut hasher);
            session.label.hash(&mut hasher);
        }
        for tab in &self.tabs {
            tab.id.to_string().hash(&mut hasher);
            tab.session_id.to_string().hash(&mut hasher);
            for (_, pane) in tab.panes() {
                pane.read(cx).pane_key().hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    /// Publish the owning workspace session to every pane's daemon record. The GUI keeps layout
    /// ownership; this only mirrors the identity the CLI needs for `ls`, `whoami` and `-s`.
    fn publish_session_metadata(&mut self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            let Some(session) = self
                .sessions
                .iter()
                .find(|session| session.id == tab.session_id)
            else {
                continue;
            };
            let label = Self::session_label(session);
            for (_, pane) in tab.panes() {
                pane.update(cx, |pane, _| {
                    pane.set_workspace_session(tab.session_id, &label);
                });
            }
        }
    }

    fn topology_signature(&self, cx: &gpui::App) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.active_tab.hash(&mut hasher);
        self.active_session.hash(&mut hasher);
        self.tabs.len().hash(&mut hasher);
        for session in &self.sessions {
            session.id.to_string().hash(&mut hasher);
            session.label.hash(&mut hasher);
            session.endpoint.group_label().hash(&mut hasher);
            session
                .active_tab
                .map(|id| id.to_string())
                .hash(&mut hasher);
        }
        for tab in &self.tabs {
            tab.id.to_string().hash(&mut hasher);
            tab.session_id.to_string().hash(&mut hasher);
            tab.pinned.hash(&mut hasher);
            tab.color.storage_name().hash(&mut hasher);
            tab.ssh_host_id.map(|id| id.to_string()).hash(&mut hasher);
            if let Some(dormant) = &tab.dormant {
                dormant.snapshot.generation.hash(&mut hasher);
                true.hash(&mut hasher);
            } else {
                for (_, pane) in tab.panes() {
                    pane.read(cx).persistence_generation().hash(&mut hasher);
                }
                false.hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    /// Write the live tab/leaf topology for the relaunch harness.
    ///
    /// The app owns tab and pane truth; a screenshot alone cannot prove that focus, titles and
    /// leaf kinds survived a restart. `scripts/visual-test.py --relaunch` points this at a file
    /// in the run directory and compares the second run against the first.
    fn write_visual_test_topology(&self, cx: &gpui::App) {
        let Some(path) = std::env::var_os("NEXUS_VISUAL_TEST_TOPOLOGY_PATH").map(PathBuf::from)
        else {
            return;
        };
        let tabs = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let focused_id = tab.group.focused();
                // A dormant tab keeps one archived placeholder entity for rendering, but the real
                // daemon layout lives in the persisted state. Report those panes so a visual test
                // can assert that a CLI-created split survived a GUI close/relaunch instead of
                // seeing a single placeholder.
                let dormant_panes = tab.dormant.as_ref().filter(|state| !state.panes.is_empty());
                let panes = match dormant_panes {
                    Some(state) => state
                        .panes
                        .iter()
                        .enumerate()
                        .map(|(pane_index, pane)| {
                            serde_json::json!({
                                "id": pane_index,
                                "pane_key": pane.pane_key,
                                "kind": "dormant",
                                "project": matches!(
                                    pane.pane_kind,
                                    nexus_activity::PersistedPaneKind::Project { .. }
                                ),
                                "title": pane.title,
                                "cwd": null,
                                "draft": pane.draft,
                                "focused": pane_index == state.focused_pane,
                                "archived": true,
                            })
                        })
                        .collect::<Vec<_>>(),
                    None => tab
                        .panes()
                        .into_iter()
                        .map(|(pane_id, pane)| {
                            let pane = pane.read(cx);
                            serde_json::json!({
                                "id": pane_id.0,
                                "pane_key": pane.pane_key(),
                                "kind": pane.pane_kind(),
                                "project": pane.workspace_context().is_some(),
                                "title": pane.title(),
                                "cwd": pane.current_cwd(),
                                "draft": pane.draft_text(cx),
                                "focused": pane_id == focused_id,
                                "archived": pane.is_dormant(),
                            })
                        })
                        .collect::<Vec<_>>(),
                };
                let title = tab
                    .ssh_title
                    .clone()
                    .unwrap_or_else(|| tab.active_pane().read(cx).title());
                serde_json::json!({
                    "index": index,
                    "active": index == self.active_tab,
                    "session_id": tab.session_id.to_string(),
                    "title": title,
                    "pinned": tab.pinned,
                    "ssh_host_id": tab.ssh_host_id.map(|id| id.to_string()),
                    "project_workspace_id": tab.project_workspace_id.map(|id| id.to_string()),
                    "focused_pane": focused_id.0,
                    "dormant": dormant_panes.is_some(),
                    "panes": panes,
                })
            })
            .collect::<Vec<_>>();
        let sessions = self
            .sessions
            .iter()
            .enumerate()
            .map(|(index, session)| {
                serde_json::json!({
                    "index": index,
                    "id": session.id.to_string(),
                    "label": session.label,
                    "endpoint": session.endpoint.group_label(),
                    "active": index == self.active_session,
                    "tab_count": self.tabs.iter().filter(|tab| tab.session_id == session.id).count(),
                    "active_tab": session.active_tab.map(|id| id.to_string()),
                })
            })
            .collect::<Vec<_>>();
        let payload = serde_json::json!({
            "schema": "nexus-terminal.topology/1",
            "active_tab": self.active_tab,
            "active_session": self
                .sessions
                .get(self.active_session)
                .map(|session| session.id.to_string()),
            "sessions": sessions,
            "tabs": tabs,
        });
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(
            &path,
            serde_json::to_vec_pretty(&payload).unwrap_or_default(),
        );
    }

    /// Cheap hash of editable drafts only. A change here persists the archive on a multi-second
    /// debounce instead of rebuilding it on every keystroke.
    fn draft_signature(&self, cx: &gpui::App) -> u64 {
        let mut hasher = DefaultHasher::new();
        for tab in &self.tabs {
            if tab.dormant.is_none() {
                for (_, pane) in tab.panes() {
                    pane.read(cx).draft_text(cx).hash(&mut hasher);
                }
            }
        }
        hasher.finish()
    }

    fn persisted_workspace_state(&self, cx: &gpui::App) -> PersistedWorkspaceState {
        const MAX_PERSISTED_TABS: usize = 500;
        const GLOBAL_OUTPUT_BUDGET: usize = 32 * 1024 * 1024;
        const MIN_OUTPUT_PER_TAB: usize = 256 * 1024;

        let persisted_tab_count = self.tabs.len().clamp(1, MAX_PERSISTED_TABS);
        let output_budget = (GLOBAL_OUTPUT_BUDGET / persisted_tab_count)
            .clamp(MIN_OUTPUT_PER_TAB, MAX_PERSISTED_OUTPUT_PER_TAB);
        let tabs = self
            .tabs
            .iter()
            .take(MAX_PERSISTED_TABS)
            .map(|tab| {
                if let Some(dormant) = &tab.dormant {
                    let mut state = dormant.clone();
                    state.tab_id = tab.id;
                    state.pinned = tab.pinned;
                    tab.active_pane()
                        .read(cx)
                        .pane_key()
                        .clone_into(&mut state.pane_key);
                    tab.color.storage_name().clone_into(&mut state.color);
                    let pane = tab.active_pane().read(cx);
                    state.snapshot = pane.persisted_snapshot(
                        MAX_PERSISTED_BLOCKS_PER_TAB,
                        output_budget,
                        MAX_PERSISTED_OUTPUT_LINES_PER_BLOCK,
                    );
                    state.panes.clear();
                    state.split = None;
                    state.focused_pane = 0;
                    return state;
                }
                let leaves = tab.panes();
                let pane_budget = (output_budget / leaves.len().max(1))
                    .clamp(MIN_OUTPUT_PER_TAB / 2, MAX_PERSISTED_OUTPUT_PER_TAB);
                let mut index_of = HashMap::new();
                let panes: Vec<PersistedPaneState> = leaves
                    .iter()
                    .enumerate()
                    .map(|(index, (pane_id, entity))| {
                        index_of.insert(*pane_id, index);
                        let pane = entity.read(cx);
                        let pane_kind = if let Some(host_id) = tab.ssh_host_id {
                            PersistedPaneKind::Ssh {
                                host_id: host_id.to_string(),
                            }
                        } else if tab.project_workspace_id.is_some() {
                            PersistedPaneKind::Project {
                                root: pane
                                    .project_workspace_root()
                                    .map_or_else(|| pane.current_cwd(), ToOwned::to_owned),
                            }
                        } else {
                            PersistedPaneKind::Local {
                                cwd: pane.current_cwd(),
                            }
                        };
                        PersistedPaneState {
                            pane_kind,
                            pane_key: pane.pane_key().to_owned(),
                            title: tab.ssh_title.clone().unwrap_or_else(|| pane.title()),
                            tab_lineage_id: pane.tab_lineage_id(),
                            draft: pane.draft_text(cx),
                            snapshot: pane.persisted_snapshot(
                                MAX_PERSISTED_BLOCKS_PER_TAB,
                                pane_budget,
                                MAX_PERSISTED_OUTPUT_LINES_PER_BLOCK,
                            ),
                        }
                    })
                    .collect();
                let focused_pane = index_of.get(&tab.group.focused()).copied().unwrap_or(0);
                let split = (!tab.group.is_single())
                    .then(|| persisted_split_node(tab.group.root(), &index_of))
                    .flatten();
                let focused = tab.active_pane().read(cx);
                let primary = panes.get(focused_pane);
                PersistedTabState {
                    tab_id: tab.id,
                    pane_key: primary.map_or_else(
                        || focused.pane_key().to_owned(),
                        |pane| pane.pane_key.clone(),
                    ),
                    tab_lineage_id: primary
                        .map_or_else(|| focused.tab_lineage_id(), |pane| pane.tab_lineage_id),
                    title: primary.map_or_else(
                        || tab.ssh_title.clone().unwrap_or_else(|| focused.title()),
                        |pane| pane.title.clone(),
                    ),
                    pinned: tab.pinned,
                    color: tab.color.storage_name().to_owned(),
                    pane_kind: primary.map_or_else(
                        || PersistedPaneKind::Local {
                            cwd: focused.current_cwd(),
                        },
                        |pane| pane.pane_kind.clone(),
                    ),
                    draft: primary
                        .map_or_else(|| focused.draft_text(cx), |pane| pane.draft.clone()),
                    snapshot: primary.map_or_else(
                        || {
                            focused.persisted_snapshot(
                                MAX_PERSISTED_BLOCKS_PER_TAB,
                                output_budget,
                                MAX_PERSISTED_OUTPUT_LINES_PER_BLOCK,
                            )
                        },
                        |pane| pane.snapshot.clone(),
                    ),
                    panes,
                    split,
                    focused_pane,
                    session_id: Some(tab.session_id.to_string()),
                }
            })
            .collect();
        let active_session_id = self
            .sessions
            .get(self.active_session)
            .map(|session| session.id);
        let sessions = self
            .sessions
            .iter()
            .map(|session| {
                // The active session's tab focus lives in `active_tab`; every other session keeps
                // the tab it had when it was last visible.
                let active_tab = if Some(session.id) == active_session_id {
                    self.tabs.get(self.active_tab).map(|tab| tab.id)
                } else {
                    session.active_tab
                };
                nexus_activity::PersistedSessionState {
                    id: session.id.to_string(),
                    label: session.label.clone(),
                    endpoint: match &session.endpoint {
                        SessionEndpoint::Local => nexus_activity::PersistedSessionEndpoint::Local,
                        SessionEndpoint::RemoteDaemon { host_id } => {
                            nexus_activity::PersistedSessionEndpoint::RemoteDaemon {
                                host_id: host_id.clone(),
                            }
                        }
                    },
                    root_cwd: session.root_cwd.clone(),
                    project_workspace_id: session.project_workspace_id.clone(),
                    tabs: self
                        .tabs
                        .iter()
                        .filter(|tab| tab.session_id == session.id)
                        .map(|tab| tab.id)
                        .collect(),
                    active_tab,
                    created_at_ms: session.created_at_ms,
                    updated_at_ms: session.updated_at_ms,
                }
            })
            .collect();
        PersistedWorkspaceState {
            // Taken from the store rather than hardcoded: a literal here silently claims to
            // be a schema version that no longer matches what the serializer writes.
            schema_version: nexus_activity::TOPOLOGY_SCHEMA_VERSION,
            active_index: self.active_tab,
            tabs,
            sessions,
            active_session: active_session_id.map(|id| id.to_string()),
        }
    }

    fn activate_persisted_tab(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.tabs.get(index).and_then(|tab| tab.dormant.clone()) else {
            return;
        };
        if self
            .pending_persisted_activation
            .as_ref()
            .is_some_and(|pending| pending.index == index)
        {
            return;
        }
        if let Some(host_id) = self.session_remote_host(state.session_id.as_deref()) {
            self.activate_remote_persisted_tab(index, &host_id, state, window, cx);
            return;
        }
        match state.pane_kind.clone() {
            PersistedPaneKind::Local { cwd } => {
                if state.split.is_some() && state.panes.len() > 1 {
                    let mut entities: Vec<(PaneId, Entity<PaneView>)> = Vec::new();
                    for (pane_index, pane_state) in state.panes.iter().enumerate() {
                        let pane_cwd = match &pane_state.pane_kind {
                            PersistedPaneKind::Local { cwd } => cwd.clone(),
                            _ => cwd.clone(),
                        };
                        let restored_context = RestoredSessionContext {
                            title: pane_state.title.clone(),
                            previous_cwd: Some(pane_cwd.clone()),
                            command_count: pane_state.snapshot.blocks.len(),
                        };
                        let pane = cx.new(|cx| {
                            PaneView::new_restored_local(
                                window,
                                cx,
                                self.config.clone(),
                                Arc::clone(&self.services),
                                pane_cwd,
                                pane_state.tab_lineage_id,
                                restored_context,
                                (!pane_state.pane_key.is_empty())
                                    .then(|| pane_state.pane_key.clone()),
                            )
                        });
                        pane.update(cx, |pane, cx| {
                            pane.seed_restored_snapshot(
                                pane_state.snapshot.clone(),
                                pane_state.draft.clone(),
                                window,
                                cx,
                            );
                        });
                        entities.push((PaneId((pane_index + 1) as u64), pane));
                    }
                    let mut next_split = 0;
                    let root = state
                        .split
                        .as_ref()
                        .and_then(|node| build_restored_split(node, &entities, &mut next_split, 0));
                    if let Some(root) = root {
                        let focused_index = state.focused_pane.min(entities.len() - 1);
                        let focused = entities[focused_index].0;
                        if let Some(tab) = self.tabs.get_mut(index) {
                            tab.group = SplitTree::from_parts(root, focused);
                            tab.maximized = None;
                            tab.dormant = None;
                        }
                    }
                } else {
                    let restored_context = RestoredSessionContext {
                        title: state.title.clone(),
                        previous_cwd: Some(cwd.clone()),
                        command_count: state.snapshot.blocks.len(),
                    };
                    let pane = cx.new(|cx| {
                        PaneView::new_restored_local(
                            window,
                            cx,
                            self.config.clone(),
                            Arc::clone(&self.services),
                            cwd,
                            state.tab_lineage_id,
                            restored_context,
                            (!state.pane_key.is_empty()).then(|| state.pane_key.clone()),
                        )
                    });
                    pane.update(cx, |pane, cx| {
                        pane.seed_restored_snapshot(
                            state.snapshot.clone(),
                            state.draft.clone(),
                            window,
                            cx,
                        );
                    });
                    if let Some(tab) = self.tabs.get_mut(index) {
                        tab.group = SplitTree::new(pane);
                        tab.maximized = None;
                        tab.dormant = None;
                    }
                }
                self.settings_notice = Some(
                    "Started a new local process and retained the archived tab history.".to_owned(),
                );
                self.focus_active(window, cx);
            }
            PersistedPaneKind::Project { root } => {
                self.pending_persisted_activation =
                    Some(PendingPersistedActivation { index, state });
                self.request_project_workspace(root, false, None, window, cx);
            }
            PersistedPaneKind::Ssh { host_id } => {
                let Ok(host_uuid) = uuid::Uuid::parse_str(&host_id) else {
                    self.settings_notice =
                        Some("The archived SSH host identifier is invalid.".to_owned());
                    return;
                };
                self.pending_persisted_activation =
                    Some(PendingPersistedActivation { index, state });
                self.connect_ssh_host(SshHostId(host_uuid), window, cx);
            }
        }
        cx.notify();
    }

    fn create_tab(
        &mut self,
        index: usize,
        pinned: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A local tab keeps the cwd the user is already looking at. When the active tab is an
        // SSH session its (remote) cwd is deliberately not inherited, so the chain must land on
        // the *local user's* home directory: the application process cwd is `/` for a
        // Finder-launched `.app`, which used to strand new tabs at the filesystem root.
        let inherited_cwd = self
            .tabs
            .get(self.active_tab)
            .filter(|tab| tab.ssh_host_id.is_none())
            .map(|tab| tab.active_pane().read(cx).current_cwd())
            .or_else(|| self.config.shell.initial_cwd.clone())
            .or_else(user_home_directory)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("/"));
        self.insert_local_tab(index, pinned, inherited_cwd, window, cx);
    }

    /// Insert (or append) a local tab that starts in `cwd` and activate it.
    ///
    /// The single place a local tab is created, so `New session tab` and a directory handed to the
    /// process by the operating system end up with the same tab shape and the same activation
    /// behaviour.
    fn insert_local_tab(
        &mut self,
        index: usize,
        pinned: bool,
        cwd: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = cx.new(|cx| {
            PaneView::new_local_at_cwd(
                window,
                cx,
                self.config.clone(),
                Arc::clone(&self.services),
                cwd,
            )
        });
        let index = index.min(self.tabs.len());
        self.tabs.insert(
            index,
            Tab {
                id: TabId::new(),
                session_id: self.active_session_id(),
                group: SplitTree::new(pane),
                maximized: None,
                pinned,
                ssh_host_id: None,
                ssh_title: None,
                project_workspace_id: None,
                color: TabColor::Standard,
                dormant: None,
            },
        );
        self.activate_tab_index(index);
        let tab_id = self.tabs[index].id;
        self.tab_opacity
            .insert(tab_id, SpringValue::new(0.0, focus_config()));
        self.tab_widths
            .insert(tab_id, SpringValue::new(0.0, split_config()));
        self.rebuild_session_links();
        self.scroll_active_tab_into_view();
        self.screen = WorkspaceScreen::Terminal;
        self.command_palette_open = false;
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Serve later launches of the same build for as long as this window lives.
    ///
    /// Windows starts a new process for every Explorer launch and that process forwards its request
    /// over the launch channel instead of opening a second window (see
    /// `nexus_process::launch_channel`). A directory becomes one extra tab appended exactly like a
    /// launch request's own tab, so the user's other tabs — and their history — stay untouched. A
    /// launch that named nothing only brings this window forward: starting a second Nexus for it
    /// would restore the same tab set twice.
    pub fn install_launch_feed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        feed: flume::Receiver<nexus_process::launch_channel::LaunchMessage>,
    ) {
        use nexus_process::launch_channel::LaunchMessage;

        let task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(message) = feed.recv_async().await {
                let alive = this.update_in(cx, |this, window, cx| {
                    let directory = match message {
                        LaunchMessage::OpenDirectory(directory) => directory,
                        LaunchMessage::Activate => {
                            tracing::info!(
                                "brought the running Nexus window forward for a launch with no directory"
                            );
                            window.activate_window();
                            return;
                        }
                    };
                    // The path arrives from another process over the launch channel; re-validate it
                    // here (the only place outside `LaunchRequest` that trusts one) so a malformed
                    // request becomes a log line instead of a tab whose shell cannot start.
                    let Some(directory) = crate::launch::validated_directory(&directory) else {
                        tracing::warn!(
                            "ignoring a forwarded launch directory that is not an existing folder"
                        );
                        return;
                    };
                    tracing::info!(
                        cwd = %directory.display(),
                        "opened a tab for a directory another Nexus launch forwarded"
                    );
                    this.insert_local_tab(this.tabs.len(), false, directory, window, cx);
                    // Without this the new tab appears behind the Explorer window that asked for it,
                    // which reads as "nothing happened".
                    window.activate_window();
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
        });
        self.tasks.push(task);
    }

    fn refresh_project_workspaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let service = self.services.project_workspaces.clone();
        let (sender, receiver) = flume::bounded(1);
        let spawn = std::thread::Builder::new()
            .name("nexus-project-workspace-list".to_owned())
            .spawn(move || {
                let _ = sender.send(service.list_known().map_err(|error| error.to_string()));
            });
        if let Err(error) = spawn {
            self.project_workspace_notice = Some(format!(
                "Could not start project workspace registry reader: {error}"
            ));
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, _, cx| {
                match result {
                    Ok(Ok(workspaces)) => this.project_workspaces = workspaces,
                    Ok(Err(error)) => this.project_workspace_notice = Some(error),
                    Err(_) => {
                        this.project_workspace_notice = Some(
                            "Project workspace registry reader stopped unexpectedly".to_owned(),
                        );
                    }
                }
                cx.notify();
            });
        });
        self.tasks.push(task);
    }

    fn refresh_ssh_hosts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(hosts) = self.services.ssh.list_hosts() {
            let host_task = cx.spawn_in(window, async move |this, cx| {
                if let Ok(result) = hosts.recv_async().await {
                    let _ = this.update_in(cx, |this, _, cx| {
                        match result {
                            Ok(mut hosts) => {
                                sort_ssh_hosts_for_manager(&mut hosts);
                                this.ssh_hosts = hosts;
                            }
                            Err(error) => this.settings_notice = Some(error.to_string()),
                        }
                        cx.notify();
                    });
                }
            });
            self.tasks.push(host_task);
        }
    }

    fn open_hosts_manager(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = WorkspaceScreen::Hosts;
        self.command_palette_open = false;
        self.tab_menu = None;
        self.notifications_open = false;
        self.settings_notice = None;
        self.sync_tab_activity(cx);
        self.refresh_ssh_hosts(window, cx);
        cx.notify();
    }

    fn open_hosts_manager_action(
        &mut self,
        _: &OpenHostsManager,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_hosts_manager(window, cx);
    }

    fn open_history_action(
        &mut self,
        _: &OpenHistory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen != WorkspaceScreen::Terminal {
            return;
        }
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let pane = tab.active_pane().clone();
        if pane.read(cx).has_overlay() {
            return;
        }
        pane.update(cx, |pane, cx| pane.open_history_overlay(window, cx));
        self.sync_tab_activity(cx);
        cx.notify();
    }

    fn open_quick_open_action(
        &mut self,
        _: &OpenQuickOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen != WorkspaceScreen::Terminal {
            return;
        }
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let pane = tab.active_pane().clone();
        if pane.read(cx).has_overlay() {
            return;
        }
        pane.update(cx, |pane, cx| pane.open_quick_open_overlay(window, cx));
        self.sync_tab_activity(cx);
        cx.notify();
    }

    fn open_session_launcher_action(
        &mut self,
        _: &OpenSessionLauncher,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(feature = "side-panel")]
        {
            self.side_panel_open = true;
            self.side_panel_section = SidePanelSection::Workspaces;
            self.command_palette_open = false;
            self.tab_menu = None;
            self.project_workspace_notice = None;
            self.project_workspace_search_open = false;
            self.refresh_project_workspaces(window, cx);
            cx.notify();
        }
        #[cfg(not(feature = "side-panel"))]
        {
            let _ = (window, cx);
            self.side_panel_open = false;
        }
    }

    fn open_ai_panel_action(
        &mut self,
        _: &OpenAiPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(feature = "side-panel")]
        {
            self.side_panel_open = true;
            self.side_panel_section = SidePanelSection::Ai;
            self.screen = WorkspaceScreen::Terminal;
            self.command_palette_open = false;
            self.tab_menu = None;
            self.ai_prompt
                .update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
        }
        #[cfg(not(feature = "side-panel"))]
        {
            let _ = (window, cx);
            self.side_panel_open = false;
        }
    }

    fn cycle_ai_provider_form_kind(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ai_provider_kind = match self.ai_provider_kind {
            AiProviderProfileKind::OpenRouter => AiProviderProfileKind::OpenAiCompatible,
            AiProviderProfileKind::OpenAiCompatible => AiProviderProfileKind::OpenRouter,
        };
        if self.ai_provider_kind == AiProviderProfileKind::OpenRouter {
            clear_input(&self.ai_endpoint, window, cx);
        }
        cx.notify();
    }

    fn open_ai_provider_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ai_provider_form_open = !self.ai_provider_form_open;
        self.ai_provider_kind = AiProviderProfileKind::OpenRouter;
        clear_input(&self.ai_provider_name, window, cx);
        clear_input(&self.ai_endpoint, window, cx);
        clear_input(&self.ai_model, window, cx);
        clear_input(&self.ai_api_key, window, cx);
        cx.notify();
    }

    fn save_ai_provider(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.ai_provider_name.read(cx).value().trim().to_owned();
        let endpoint = self.ai_endpoint.read(cx).value().trim().to_owned();
        let model = self.ai_model.read(cx).value().trim().to_owned();
        let key = self.ai_api_key.read(cx).value().trim().to_owned();
        if name.is_empty() || model.is_empty() {
            self.ai_notice = Some("Provider name and model ID are required".to_owned());
            cx.notify();
            return;
        }
        if self.ai_provider_kind == AiProviderProfileKind::OpenAiCompatible && endpoint.is_empty() {
            self.ai_notice = Some("OpenAI-compatible providers require a base endpoint".to_owned());
            cx.notify();
            return;
        }
        let id = format!("provider-{}", uuid::Uuid::new_v4());
        let profile = AiProviderProfile {
            id: id.clone(),
            name: name.clone(),
            kind: self.ai_provider_kind,
            endpoint,
            model,
            require_api_key: true,
        };
        let mut candidate = self.config.ai.clone();
        candidate.providers.push(profile);
        let Some(mut runtime) = candidate.runtime_for_profile(&id) else {
            self.ai_notice = Some("Provider profile is incomplete".to_owned());
            cx.notify();
            return;
        };
        runtime.enabled = true;
        if let Err(error) = self.services.ai.validate_profile(&runtime) {
            self.ai_notice = Some(error.to_string());
            cx.notify();
            return;
        }
        if key.is_empty() && runtime.require_api_key {
            self.ai_notice = Some("Enter an API key for this provider".to_owned());
            cx.notify();
            return;
        }
        if !key.is_empty()
            && let Err(error) = self.services.ai.store_api_key(&runtime, &key)
        {
            self.ai_notice = Some(error.to_string());
            cx.notify();
            return;
        }
        self.config.ai = candidate;
        self.ai_provider_form_open = false;
        clear_input(&self.ai_provider_name, window, cx);
        clear_input(&self.ai_endpoint, window, cx);
        clear_input(&self.ai_model, window, cx);
        clear_input(&self.ai_api_key, window, cx);
        self.save_config(window, cx);
        self.ai_notice = Some(format!(
            "Provider '{name}' saved. API key is encrypted in the local credential store."
        ));
        cx.notify();
    }

    fn remove_ai_provider(
        &mut self,
        provider_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(mut runtime) = self.config.ai.runtime_for_profile(provider_id) {
            runtime.enabled = true;
            if let Err(error) = self.services.ai.delete_api_key(&runtime) {
                tracing::debug!(
                    %error,
                    provider_id,
                    "AI provider credential was not removed from the local credential store"
                );
            }
        }
        self.config
            .ai
            .providers
            .retain(|profile| profile.id != provider_id);
        if self.config.ai.chat_provider_id.as_deref() == Some(provider_id) {
            self.config.ai.chat_provider_id = None;
        }
        if self.config.ai.cactus_fallback_provider_id.as_deref() == Some(provider_id) {
            self.config.ai.cactus_fallback_provider_id = None;
        }
        self.save_config(window, cx);
        self.ai_notice = Some("Provider removed".to_owned());
        cx.notify();
    }

    fn set_chat_provider(
        &mut self,
        provider_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.ai.chat_provider_id = provider_id.filter(|id| {
            self.config
                .ai
                .providers
                .iter()
                .any(|profile| profile.id == *id)
        });
        self.save_config(window, cx);
        self.ai_notice = Some(format!(
            "Main chat provider: {}",
            ai_provider_selection_label(
                self.config.ai.chat_provider_id.as_deref(),
                &self.config.ai.providers,
            )
        ));
        cx.notify();
    }

    fn set_cactus_provider(
        &mut self,
        provider_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.ai.cactus_fallback_provider_id = provider_id.filter(|id| {
            self.config
                .ai
                .providers
                .iter()
                .any(|profile| profile.id == *id)
        });
        self.save_config(window, cx);
        self.ai_notice = Some(format!(
            "Cactus fallback provider: {}",
            ai_provider_selection_label(
                self.config.ai.cactus_fallback_provider_id.as_deref(),
                &self.config.ai.providers,
            )
        ));
        cx.notify();
    }

    fn save_ai_system_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ai_system_prompt
            .read(cx)
            .value()
            .trim()
            .clone_into(&mut self.config.ai.system_prompt);
        self.save_config(window, cx);
        self.ai_notice = Some("AI system prompt saved".to_owned());
        cx.notify();
    }

    fn cycle_ai_mode(&mut self, cx: &mut Context<Self>) {
        self.ai_mode = match self.ai_mode {
            AiMode::Ask => AiMode::Analyze,
            AiMode::Analyze | AiMode::Edit | AiMode::Agent => AiMode::Ask,
        };
        self.ai_notice = Some(
            match self.ai_mode {
                AiMode::Ask => {
                    "Ask mode: only the explicit message and explicitly included context are sent."
                }
                AiMode::Analyze => {
                    "Analyze mode: active CWD and Git summary are included; latest block is opt-in."
                }
                AiMode::Edit | AiMode::Agent => unreachable!("MVP UI exposes Ask and Analyze only"),
            }
            .to_owned(),
        );
        cx.notify();
    }

    fn current_ai_context(&self, cx: &Context<Self>) -> nexus_ai::AiContextSnapshot {
        if self.ai_mode == AiMode::Ask && !self.ai_include_latest_block {
            return nexus_ai::AiContextSnapshot::default();
        }
        let mut context = self.tabs.get(self.active_tab).map_or_default(|tab| {
            tab.active_pane()
                .read(cx)
                .ai_context_snapshot(self.ai_include_latest_block)
        });
        if self.ai_mode == AiMode::Ask {
            context.workspace_root = None;
            context.current_directory = None;
            context.git_branch = None;
            context.git_summary = None;
        }
        context
    }

    fn start_ai_turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ai_active_turn.is_some() {
            self.ai_notice = Some("Stop the active AI turn before starting another".to_owned());
            cx.notify();
            return;
        }
        let Some(runtime_config) = self.config.ai.selected_chat_runtime() else {
            self.settings_section = SettingsSection::Ai;
            self.screen = WorkspaceScreen::Settings;
            self.side_panel_open = false;
            self.ai_notice = Some("Select an AI provider before sending a message".to_owned());
            cx.notify();
            return;
        };
        if !self.config.ai.enabled {
            self.settings_section = SettingsSection::Ai;
            self.screen = WorkspaceScreen::Settings;
            self.side_panel_open = false;
            self.ai_notice = Some("Enable AI assistance before sending a message".to_owned());
            cx.notify();
            return;
        }
        let prompt = self.ai_prompt.read(cx).value().trim().to_owned();
        if prompt.is_empty() {
            self.ai_notice = Some("Enter a question first".to_owned());
            cx.notify();
            return;
        }
        let context = self.current_ai_context(cx);
        self.ai_messages.push(AiMessage::user(prompt));
        let assistant = AiMessage::assistant(String::new());
        let assistant_id = assistant.id;
        self.ai_messages.push(assistant);
        if self.ai_messages.len() > MAX_AI_MESSAGES {
            let excess = self.ai_messages.len() - MAX_AI_MESSAGES;
            self.ai_messages.drain(..excess);
        }
        self.ai_stream_message_id = Some(assistant_id);
        self.ai_input_tokens = None;
        self.ai_output_tokens = None;
        self.ai_notice = Some("Sending selected context to the configured provider…".to_owned());
        clear_input(&self.ai_prompt, window, cx);
        let request = AiTurnRequest::new(
            self.ai_mode,
            runtime_config,
            self.ai_messages
                .iter()
                .filter(|message| message.id != assistant_id)
                .cloned()
                .collect(),
            context,
        );
        let handle = match self.services.ai.start_turn(request) {
            Ok(handle) => handle,
            Err(error) => {
                if let Some(message) = self
                    .ai_messages
                    .iter_mut()
                    .find(|message| message.id == assistant_id)
                {
                    message.content = format!("AI request could not start: {error}");
                }
                self.ai_stream_message_id = None;
                self.ai_notice = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        self.ai_active_turn = Some(handle.control.clone());
        let events = handle.events;
        let task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv_async().await {
                let terminal = matches!(
                    &event,
                    AiEvent::Completed { .. } | AiEvent::Canceled { .. } | AiEvent::Failed { .. }
                );
                let result = this.update_in(cx, |this, _, cx| {
                    this.handle_ai_event(event);
                    cx.notify();
                });
                if result.is_err() || terminal {
                    break;
                }
            }
        });
        self.tasks.push(task);
        cx.notify();
    }

    fn handle_ai_event(&mut self, event: AiEvent) {
        match event {
            AiEvent::Started { .. } => {
                self.ai_notice = Some("AI turn started".to_owned());
            }
            AiEvent::TextDelta { delta, .. } => {
                if let Some(message_id) = self.ai_stream_message_id
                    && let Some(message) = self
                        .ai_messages
                        .iter_mut()
                        .find(|message| message.id == message_id)
                {
                    message.content.push_str(&delta);
                }
                self.ai_notice = Some("Streaming response…".to_owned());
            }
            AiEvent::Usage {
                input_tokens,
                output_tokens,
                ..
            } => {
                self.ai_input_tokens = input_tokens.or(self.ai_input_tokens);
                self.ai_output_tokens = output_tokens.or(self.ai_output_tokens);
            }
            AiEvent::Completed { .. } => {
                self.ai_active_turn = None;
                self.ai_stream_message_id = None;
                self.ai_notice = Some("AI turn completed".to_owned());
            }
            AiEvent::Canceled { .. } => {
                self.ai_active_turn = None;
                self.ai_stream_message_id = None;
                self.ai_notice = Some("AI turn canceled".to_owned());
            }
            AiEvent::Failed { message, .. } => {
                if let Some(message_id) = self.ai_stream_message_id
                    && let Some(response) = self
                        .ai_messages
                        .iter_mut()
                        .find(|response| response.id == message_id)
                    && response.content.is_empty()
                {
                    response.content = format!("Provider error: {message}");
                }
                self.ai_active_turn = None;
                self.ai_stream_message_id = None;
                self.ai_notice = Some(message);
            }
        }
    }

    fn cancel_ai_turn(&mut self, cx: &mut Context<Self>) {
        if let Some(control) = self.ai_active_turn.as_ref() {
            control.cancel();
            self.ai_notice = Some("Cancellation requested…".to_owned());
            cx.notify();
        }
    }

    fn request_project_workspace(
        &mut self,
        path: PathBuf,
        create_if_missing: bool,
        create_name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.project_workspace_loading {
            return;
        }
        self.project_workspace_loading = true;
        self.project_workspace_notice = Some("Loading project workspace…".to_owned());
        let service = self.services.project_workspaces.clone();
        let app_config = self.config.clone();
        let (sender, receiver) = flume::bounded(1);
        let spawn = std::thread::Builder::new()
            .name("nexus-project-workspace-open".to_owned())
            .spawn(move || {
                let result = (|| {
                    let definition = match service.open_folder(&path) {
                        Ok(definition) => definition,
                        Err(error) if create_if_missing => service
                            .create_minimal(&path, create_name.as_deref())
                            .map_err(|create_error| {
                                anyhow::anyhow!(
                                    "open failed ({error}); create failed ({create_error})"
                                )
                            })?,
                        Err(error) => return Err(error),
                    };
                    if definition.requires_execution_trust() && !definition.trust.allows_execution()
                    {
                        Ok(ProjectWorkspaceOpenOutcome::Review(definition))
                    } else {
                        let plan = service.build_entry_session(&app_config, &definition)?;
                        Ok(ProjectWorkspaceOpenOutcome::Ready { definition, plan })
                    }
                })()
                .map_err(|error: anyhow::Error| error.to_string());
                let _ = sender.send(result);
            });
        if let Err(error) = spawn {
            self.project_workspace_loading = false;
            self.pending_persisted_activation = None;
            self.project_workspace_notice =
                Some(format!("Could not start project workspace loader: {error}"));
            cx.notify();
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.project_workspace_loading = false;
                match result {
                    Ok(Ok(ProjectWorkspaceOpenOutcome::Review(definition))) => {
                        this.project_workspace_notice = Some(
                            "Review executable workspace configuration before opening".to_owned(),
                        );
                        this.pending_project_workspace = Some(definition);
                    }
                    Ok(Ok(ProjectWorkspaceOpenOutcome::Ready { definition, plan })) => {
                        this.create_project_workspace_tab(definition, plan, window, cx);
                    }
                    Ok(Err(error)) => {
                        this.pending_persisted_activation = None;
                        this.project_workspace_notice = Some(error);
                    }
                    Err(_) => {
                        this.pending_persisted_activation = None;
                        this.project_workspace_notice =
                            Some("Project workspace loader stopped unexpectedly".to_owned());
                    }
                }
                cx.notify();
            });
        });
        self.tasks.push(task);
        cx.notify();
    }

    fn request_workspace_path(
        &mut self,
        create_if_missing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = self
            .project_workspace_path
            .read(cx)
            .value()
            .trim()
            .to_owned();
        if value.is_empty() {
            self.project_workspace_notice = Some("Enter a project folder path".to_owned());
            cx.notify();
            return;
        }
        let expanded = if let Some(rest) = value.strip_prefix("~/") {
            std::env::var_os("HOME")
                .map_or_else(|| PathBuf::from("/"), PathBuf::from)
                .join(rest)
        } else {
            PathBuf::from(value)
        };
        let create_name = create_if_missing
            .then(|| {
                self.project_workspace_name
                    .read(cx)
                    .value()
                    .trim()
                    .to_owned()
            })
            .filter(|name| !name.is_empty());
        self.request_project_workspace(expanded, create_if_missing, create_name, window, cx);
    }

    #[allow(clippy::needless_pass_by_value)]
    fn open_project_workspace_config(&mut self, config_path: PathBuf, cx: &mut Context<Self>) {
        match open_local_target(&config_path, TargetLocation::default()) {
            Ok(()) => {
                self.project_workspace_notice = Some(format!(
                    "Opened {} in the system editor.",
                    config_path.display()
                ));
            }
            Err(error) => self.project_workspace_notice = Some(error),
        }
        cx.notify();
    }

    fn resolve_pending_project_workspace(
        &mut self,
        trusted: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut definition) = self.pending_project_workspace.take() else {
            return;
        };
        if self.project_workspace_loading {
            self.pending_project_workspace = Some(definition);
            return;
        }
        self.project_workspace_loading = true;
        let service = self.services.project_workspaces.clone();
        let app_config = self.config.clone();
        let (sender, receiver) = flume::bounded(1);
        let spawn = std::thread::Builder::new()
            .name("nexus-project-workspace-trust".to_owned())
            .spawn(move || {
                let result = (|| {
                    let plan = if trusted {
                        service.trust(&mut definition)?;
                        service.build_entry_session(&app_config, &definition)?
                    } else {
                        service.restrict(&mut definition)?;
                        service.build_restricted_entry_session(&app_config, &definition)?
                    };
                    Ok(ProjectWorkspaceOpenOutcome::Ready { definition, plan })
                })()
                .map_err(|error: anyhow::Error| error.to_string());
                let _ = sender.send(result);
            });
        if let Err(error) = spawn {
            self.project_workspace_loading = false;
            self.project_workspace_notice = Some(format!(
                "Could not start workspace trust operation: {error}"
            ));
            cx.notify();
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.project_workspace_loading = false;
                match result {
                    Ok(Ok(ProjectWorkspaceOpenOutcome::Ready { definition, plan })) => {
                        this.create_project_workspace_tab(definition, plan, window, cx);
                    }
                    Ok(Ok(ProjectWorkspaceOpenOutcome::Review(definition))) => {
                        this.pending_project_workspace = Some(definition);
                    }
                    Ok(Err(error)) => this.project_workspace_notice = Some(error),
                    Err(_) => {
                        this.project_workspace_notice =
                            Some("Workspace trust operation stopped unexpectedly".to_owned());
                    }
                }
                cx.notify();
            });
        });
        self.tasks.push(task);
        cx.notify();
    }

    #[allow(clippy::needless_pass_by_value)]
    fn create_project_workspace_tab(
        &mut self,
        definition: ProjectWorkspaceDefinition,
        plan: nexus_project_workspace::WorkspaceSessionPlan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Project Workspace activation is session activation. A workspace owns one named session;
        // opening it again focuses that session instead of scattering its tabs through `Main`.
        let project_key = definition.id.to_string();
        if let Some(index) = self
            .sessions
            .iter()
            .position(|session| session.project_workspace_id.as_deref() == Some(&project_key))
        {
            let has_tabs = !self.session_tab_indices(self.sessions[index].id).is_empty();
            if has_tabs {
                self.switch_session(index, window, cx);
                self.pending_project_workspace = None;
                self.project_workspace_notice =
                    Some(format!("Focused project workspace {}", definition.name));
                clear_input(&self.project_workspace_path, window, cx);
                clear_input(&self.project_workspace_name, window, cx);
                self.focus_active(window, cx);
                return;
            }
            self.sync_active_session_tab();
            self.active_session = index;
        } else {
            self.sync_active_session_tab();
            let mut session = SessionRecord::new_local(definition.name.clone());
            session.root_cwd = Some(definition.root.clone());
            session.project_workspace_id = Some(project_key);
            self.sessions.push(session);
            self.active_session = self.sessions.len() - 1;
        }
        let project_session_id = self.active_session_id();
        // A tab restored from an earlier build has no session edge yet; adopt it instead of
        // opening a duplicate.
        for tab in &mut self.tabs {
            let same_project = tab.project_workspace_id == Some(definition.id)
                || tab.dormant.as_ref().is_some_and(|state| {
                    matches!(
                        &state.pane_kind,
                        PersistedPaneKind::Project { root } if *root == definition.root
                    )
                });
            if same_project {
                tab.session_id = project_session_id;
            }
        }
        self.rebuild_session_links();
        if let Some(index) = self
            .session_tab_indices(project_session_id)
            .first()
            .copied()
        {
            self.activate_tab_index(index);
            self.activate_persisted_tab(index, window, cx);
            self.scroll_active_tab_into_view();
            self.screen = WorkspaceScreen::Terminal;
            self.pending_project_workspace = None;
            self.project_workspace_notice =
                Some(format!("Focused project workspace {}", definition.name));
            clear_input(&self.project_workspace_path, window, cx);
            clear_input(&self.project_workspace_name, window, cx);
            self.focus_active(window, cx);
            cx.notify();
            return;
        }

        if self.pending_persisted_activation.is_none()
            && let Some((index, state)) = self.tabs.iter().enumerate().find_map(|(index, tab)| {
                let state = tab.dormant.as_ref()?;
                matches!(
                    &state.pane_kind,
                    PersistedPaneKind::Project { root } if *root == definition.root
                )
                .then(|| (index, state.clone()))
            })
        {
            self.pending_persisted_activation = Some(PendingPersistedActivation { index, state });
        }
        let persisted = self
            .pending_persisted_activation
            .as_ref()
            .is_some_and(|pending| {
                matches!(&pending.state.pane_kind, PersistedPaneKind::Project { root } if *root == definition.root)
            })
            .then(|| self.pending_persisted_activation.take())
            .flatten();
        if let Some(pending) = persisted.as_ref()
            && pending.state.split.is_some()
            && pending.state.panes.len() > 1
        {
            if let Some(conflict) = persisted_split_kind_conflict(&pending.state) {
                // One project tab owns a single (workspace_id, generation) plan. A mixed archive
                // cannot be cloned into that plan without running foreign panes, so report the
                // conflict and restore only the focused leaf below instead of merging it silently.
                tracing::warn!(
                    tab = %pending.state.title,
                    %conflict,
                    "archived project split mixes pane kinds; restoring the focused leaf only"
                );
                self.push_notification(
                    "Restore · project workspace",
                    conflict.clone(),
                    NotificationLevel::Warning,
                );
                self.project_workspace_notice = Some(conflict);
            } else if self.restore_project_split_tab(pending, &definition, &plan, window, cx) {
                self.activate_tab_index(pending.index);
                self.scroll_active_tab_into_view();
                self.screen = WorkspaceScreen::Terminal;
                self.pending_project_workspace = None;
                self.project_workspace_form_open = false;
                self.project_workspace_editing = None;
                self.project_workspace_delete_pending = None;
                clear_input(&self.project_workspace_path, window, cx);
                clear_input(&self.project_workspace_name, window, cx);
                self.project_workspace_notice =
                    Some(format!("Restored project workspace {}", definition.name));
                self.refresh_project_workspaces(window, cx);
                self.focus_active(window, cx);
                cx.notify();
                return;
            }
        }
        let has_matching_restore = self.pending_reopen.as_ref().is_some_and(|closed| {
            matches!(&closed.kind, ClosedTabKind::Project { root } if *root == definition.root)
        });
        let restored = has_matching_restore
            .then(|| self.pending_reopen.take())
            .flatten();
        if restored.is_none()
            && persisted.is_none()
            && let Some(index) = self
                .tabs
                .iter()
                .position(|tab| tab.project_workspace_id == Some(definition.id))
        {
            self.activate_tab_index(index);
            self.scroll_active_tab_into_view();
            self.pending_project_workspace = None;
            self.project_workspace_form_open = false;
            self.project_workspace_editing = None;
            self.project_workspace_delete_pending = None;
            clear_input(&self.project_workspace_path, window, cx);
            clear_input(&self.project_workspace_name, window, cx);
            self.focus_active(window, cx);
            return;
        }
        let pane = if let Some(pending) = persisted.as_ref() {
            let restored_context = RestoredSessionContext {
                title: pending.state.title.clone(),
                previous_cwd: Some(definition.root.clone()),
                command_count: pending.state.snapshot.blocks.len(),
            };
            let pane = cx.new(|cx| {
                PaneView::new_restored_workspace(
                    window,
                    cx,
                    self.config.clone(),
                    Arc::clone(&self.services),
                    plan,
                    pending.state.tab_lineage_id,
                    restored_context,
                    (!pending.state.pane_key.is_empty()).then(|| pending.state.pane_key.clone()),
                )
            });
            pane.update(cx, |pane, cx| {
                pane.seed_restored_snapshot(
                    pending.state.snapshot.clone(),
                    pending.state.draft.clone(),
                    window,
                    cx,
                );
            });
            pane
        } else if let Some(closed) = restored.as_ref() {
            let restored_context = RestoredSessionContext {
                title: closed.title.clone(),
                previous_cwd: Some(definition.root.clone()),
                command_count: closed.command_count,
            };
            let lineage = closed.tab_lineage_id;
            cx.new(|cx| {
                PaneView::new_restored_workspace(
                    window,
                    cx,
                    self.config.clone(),
                    Arc::clone(&self.services),
                    plan,
                    lineage,
                    restored_context,
                    None,
                )
            })
        } else {
            cx.new(|cx| {
                PaneView::new_workspace(
                    window,
                    cx,
                    self.config.clone(),
                    Arc::clone(&self.services),
                    plan,
                )
            })
        };
        if let Some(pending) = persisted.as_ref() {
            let tab_id = self
                .tabs
                .get(pending.index)
                .map_or(pending.state.tab_id, |tab| tab.id);
            self.tabs[pending.index] = Tab {
                id: tab_id,
                session_id: self.active_session_id(),
                group: SplitTree::new(pane),
                maximized: None,
                pinned: pending.state.pinned,
                ssh_host_id: None,
                ssh_title: None,
                project_workspace_id: Some(definition.id),
                color: TabColor::from_storage(&pending.state.color),
                dormant: None,
            };
            self.activate_tab_index(pending.index);
        } else {
            self.tabs.push(Tab {
                id: TabId::new(),
                session_id: self.active_session_id(),
                group: SplitTree::new(pane),
                maximized: None,
                pinned: restored.as_ref().is_some_and(|closed| closed.pinned),
                ssh_host_id: None,
                ssh_title: None,
                project_workspace_id: Some(definition.id),
                color: restored
                    .as_ref()
                    .map_or(TabColor::Standard, |closed| closed.color),
                dormant: None,
            });
            self.activate_tab_index(self.tabs.len().saturating_sub(1));
        }
        self.scroll_active_tab_into_view();
        self.screen = WorkspaceScreen::Terminal;
        self.pending_project_workspace = None;
        self.project_workspace_form_open = false;
        self.project_workspace_editing = None;
        self.project_workspace_delete_pending = None;
        clear_input(&self.project_workspace_path, window, cx);
        clear_input(&self.project_workspace_name, window, cx);
        self.project_workspace_notice =
            Some(format!("Opened project workspace {}", definition.name));
        self.refresh_project_workspaces(window, cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Rebuild the persisted split tree for a dormant SSH or project tab.
    ///
    /// Returns the focused pane when the archived node and the materialized leaves agree. The
    /// caller owns the tab-level fields (host id, project id, color) and only installs the group.
    fn install_restored_split(
        &mut self,
        pending: &PendingPersistedActivation,
        entities: &[(PaneId, Entity<PaneView>)],
    ) -> Option<PaneId> {
        if entities.is_empty() {
            return None;
        }
        let mut next_split = 0;
        let root = pending
            .state
            .split
            .as_ref()
            .and_then(|node| build_restored_split(node, entities, &mut next_split, 0))?;
        let focused_index = pending.state.focused_pane.min(entities.len() - 1);
        let focused = entities[focused_index].0;
        let tab = self.tabs.get_mut(pending.index)?;
        tab.group = SplitTree::from_parts(root, focused);
        tab.maximized = None;
        tab.dormant = None;
        Some(focused)
    }

    /// Restore an archived SSH tab that had more than one leaf.
    ///
    /// Every leaf gets its own `PaneView` over the archived terminal command; OpenSSH multiplexes
    /// the channels over the control master that the reconnect flow already established. This
    /// keeps the archived topology instead of silently merging it into one pane.
    fn restore_ssh_split_tab(
        &mut self,
        pending: &PendingPersistedActivation,
        command: &nexus_session::SessionCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut entities = Vec::new();
        for (pane_index, pane_state) in pending.state.panes.iter().enumerate() {
            let restored_context = RestoredSessionContext {
                title: pane_state.title.clone(),
                previous_cwd: pane_state.snapshot.cwd.clone(),
                command_count: pane_state.snapshot.blocks.len(),
            };
            let pane = cx.new(|cx| {
                PaneView::new_restored_ssh(
                    window,
                    cx,
                    self.config.clone(),
                    Arc::clone(&self.services),
                    command.clone(),
                    pane_state.tab_lineage_id,
                    restored_context,
                    (!pane_state.pane_key.is_empty()).then(|| pane_state.pane_key.clone()),
                )
            });
            pane.update(cx, |pane, cx| {
                pane.seed_restored_snapshot(
                    pane_state.snapshot.clone(),
                    pane_state.draft.clone(),
                    window,
                    cx,
                );
            });
            entities.push((PaneId((pane_index + 1) as u64), pane));
        }
        self.install_restored_split(pending, &entities).is_some()
    }

    /// Restore an archived project-workspace tab that had more than one leaf.
    fn restore_project_split_tab(
        &mut self,
        pending: &PendingPersistedActivation,
        definition: &ProjectWorkspaceDefinition,
        plan: &nexus_project_workspace::WorkspaceSessionPlan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut entities = Vec::new();
        for (pane_index, pane_state) in pending.state.panes.iter().enumerate() {
            let restored_context = RestoredSessionContext {
                title: pane_state.title.clone(),
                previous_cwd: Some(definition.root.clone()),
                command_count: pane_state.snapshot.blocks.len(),
            };
            let pane = cx.new(|cx| {
                PaneView::new_restored_workspace(
                    window,
                    cx,
                    self.config.clone(),
                    Arc::clone(&self.services),
                    plan.clone(),
                    pane_state.tab_lineage_id,
                    restored_context,
                    (!pane_state.pane_key.is_empty()).then(|| pane_state.pane_key.clone()),
                )
            });
            pane.update(cx, |pane, cx| {
                pane.seed_restored_snapshot(
                    pane_state.snapshot.clone(),
                    pane_state.draft.clone(),
                    window,
                    cx,
                );
            });
            entities.push((PaneId((pane_index + 1) as u64), pane));
        }
        self.install_restored_split(pending, &entities).is_some()
    }

    #[allow(clippy::needless_pass_by_value)]
    fn create_ssh_tab(
        &mut self,
        host_id: SshHostId,
        spec: nexus_ssh::SshTerminalSpec,
        intent: SshSessionOpenIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ssh_title = ssh_host_tab_title(&spec.host);
        let command = session_command(&spec);
        let connection_key = spec.connection_id.to_string();
        self.ssh_connection_status
            .insert(connection_key.clone(), ConnectionStatus::Connected);
        self.ssh_connection_detail.remove(&connection_key);
        if intent == SshSessionOpenIntent::ReuseArchived
            && self.pending_persisted_activation.is_none()
            && let Some((index, state)) = self.tabs.iter().enumerate().find_map(|(index, tab)| {
                let state = tab.dormant.as_ref()?;
                matches!(
                    &state.pane_kind,
                    PersistedPaneKind::Ssh { host_id: archived }
                        if archived == &host_id.to_string()
                )
                .then(|| (index, state.clone()))
            })
        {
            self.pending_persisted_activation = Some(PendingPersistedActivation { index, state });
        }
        let pending_matches_host = intent == SshSessionOpenIntent::ReuseArchived
            && self
                .pending_persisted_activation
                .as_ref()
                .is_some_and(|pending| {
                    matches!(
                        &pending.state.pane_kind,
                        PersistedPaneKind::Ssh { host_id: archived }
                            if archived == &host_id.to_string()
                    )
                });
        let persisted = pending_matches_host
            .then(|| self.pending_persisted_activation.take())
            .flatten();
        if let Some(pending) = persisted.as_ref()
            && pending.state.split.is_some()
            && pending.state.panes.len() > 1
        {
            if let Some(conflict) = persisted_split_kind_conflict(&pending.state) {
                tracing::warn!(
                    tab = %pending.state.title,
                    %conflict,
                    "archived SSH split mixes pane kinds; restoring the focused leaf only"
                );
                self.push_ssh_log(host_id, format!("Warning: {conflict}"));
            } else if self.restore_ssh_split_tab(pending, &command, window, cx) {
                self.active_tab = pending.index;
                self.scroll_active_tab_into_view();
                self.screen = WorkspaceScreen::Terminal;
                self.ssh_connecting = None;
                self.ssh_status.insert(host_id, ConnectionStatus::Connected);
                self.ssh_status_detail.remove(&host_id);
                self.push_ssh_log(host_id, spec.integration_detail.clone());
                self.push_ssh_log(host_id, "Interactive terminal channel is ready");
                self.focus_active(window, cx);
                cx.notify();
                return;
            }
        }
        let has_matching_restore = intent == SshSessionOpenIntent::ReuseArchived
            && self.pending_reopen.as_ref().is_some_and(|closed| {
                matches!(&closed.kind, ClosedTabKind::Ssh { host_id: archived } if *archived == host_id)
            });
        let restored = has_matching_restore
            .then(|| self.pending_reopen.take())
            .flatten();
        let pane = if let Some(pending) = persisted.as_ref() {
            let restored_context = RestoredSessionContext {
                title: pending.state.title.clone(),
                previous_cwd: pending.state.snapshot.cwd.clone(),
                command_count: pending.state.snapshot.blocks.len(),
            };
            let pane = cx.new(|cx| {
                PaneView::new_restored_ssh(
                    window,
                    cx,
                    self.config.clone(),
                    Arc::clone(&self.services),
                    command,
                    pending.state.tab_lineage_id,
                    restored_context,
                    (!pending.state.pane_key.is_empty()).then(|| pending.state.pane_key.clone()),
                )
            });
            pane.update(cx, |pane, cx| {
                pane.seed_restored_snapshot(
                    pending.state.snapshot.clone(),
                    pending.state.draft.clone(),
                    window,
                    cx,
                );
            });
            pane
        } else if let Some(closed) = restored.as_ref() {
            let restored_context = RestoredSessionContext {
                title: closed.title.clone(),
                previous_cwd: None,
                command_count: closed.command_count,
            };
            let lineage = closed.tab_lineage_id;
            cx.new(|cx| {
                PaneView::new_restored_ssh(
                    window,
                    cx,
                    self.config.clone(),
                    Arc::clone(&self.services),
                    command,
                    lineage,
                    restored_context,
                    None,
                )
            })
        } else {
            cx.new(|cx| {
                PaneView::new_ssh(
                    window,
                    cx,
                    self.config.clone(),
                    Arc::clone(&self.services),
                    command,
                )
            })
        };
        if let Some(pending) = persisted.as_ref() {
            let tab_id = self
                .tabs
                .get(pending.index)
                .map_or(pending.state.tab_id, |tab| tab.id);
            self.tabs[pending.index] = Tab {
                id: tab_id,
                session_id: self.active_session_id(),
                group: SplitTree::new(pane),
                maximized: None,
                pinned: pending.state.pinned,
                ssh_host_id: Some(host_id),
                ssh_title: Some(ssh_title),
                project_workspace_id: None,
                color: TabColor::from_storage(&pending.state.color),
                dormant: None,
            };
            self.active_tab = pending.index;
        } else {
            self.tabs.push(Tab {
                id: TabId::new(),
                session_id: self.active_session_id(),
                group: SplitTree::new(pane),
                maximized: None,
                pinned: restored.as_ref().is_some_and(|closed| closed.pinned),
                ssh_host_id: Some(host_id),
                ssh_title: Some(ssh_title),
                project_workspace_id: None,
                color: restored
                    .as_ref()
                    .map_or(TabColor::Standard, |closed| closed.color),
                dormant: None,
            });
            self.active_tab = self.tabs.len().saturating_sub(1);
        }
        self.scroll_active_tab_into_view();
        self.screen = WorkspaceScreen::Terminal;
        self.ssh_connecting = None;
        self.ssh_status.insert(host_id, ConnectionStatus::Connected);
        self.ssh_status_detail.remove(&host_id);
        self.push_ssh_log(host_id, spec.integration_detail.clone());
        self.push_ssh_log(host_id, "Interactive terminal channel is ready");
        self.focus_active(window, cx);
        cx.notify();
    }

    fn reload_remote_hosts(&mut self, cx: &mut Context<Self>) {
        match self.services.remote_hosts.load() {
            Ok(hosts) => self.remote_hosts = hosts,
            Err(error) => self.push_notification(
                "Remote hosts",
                format!("The host inventory could not be read: {error}"),
                NotificationLevel::Warning,
            ),
        }
        cx.notify();
    }

    fn open_remote_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remote_add_open = true;
        for input in [&self.remote_add_label, &self.remote_add_endpoint] {
            input.update(cx, |input, cx| {
                input.set_value("", window, cx);
            });
        }
        self.remote_add_endpoint
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn close_remote_add(&mut self, cx: &mut Context<Self>) {
        self.remote_add_open = false;
        cx.notify();
    }

    /// Normalise the add-dialog address. Bare `user@host` is ssh; `https://` is a deliberate
    /// "not in 157" error rather than a silent fallback to ssh.
    fn normalize_remote_endpoint(value: &str) -> Result<String, String> {
        let value = value.trim();
        if value.is_empty() {
            return Err("Enter an ssh:// address, user@host, or a socket path".to_owned());
        }
        if value.starts_with("https://") || value.starts_with("http://") {
            return Err(
                "TLS listeners are not available in iteration 157; use ssh://user@host or a \
                 socket path"
                    .to_owned(),
            );
        }
        if value.starts_with("ssh://") || value.starts_with("unix://") || value.starts_with('/') {
            return Ok(value.to_owned());
        }
        if value.contains('@') && !value.contains(char::is_whitespace) {
            return Ok(format!("ssh://{value}"));
        }
        Err("Use ssh://user@host, user@host, or an absolute socket path".to_owned())
    }

    fn accept_remote_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.remote_add_open {
            return;
        }
        let label = self.remote_add_label.read(cx).value().trim().to_owned();
        let endpoint = self.remote_add_endpoint.read(cx).value().trim().to_owned();
        let endpoint = match Self::normalize_remote_endpoint(&endpoint) {
            Ok(endpoint) => endpoint,
            Err(message) => {
                self.push_toast("Add remote host", message, NotificationLevel::Error, None);
                return;
            }
        };
        let label = if label.is_empty() {
            endpoint
                .trim_start_matches("ssh://")
                .trim_start_matches("unix://")
                .to_owned()
        } else {
            label
        };
        match self
            .services
            .remote_hosts
            .add(&label, vec![endpoint.clone()])
        {
            Ok(host) => {
                self.remote_add_open = false;
                self.reload_remote_hosts(cx);
                tracing::info!(host = %host.label, %endpoint, "added remote host");
                self.open_remote_session(&host.id, window, cx);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                self.push_toast(
                    "Add remote host",
                    format!("A host labelled {label:?} already exists"),
                    NotificationLevel::Warning,
                    None,
                );
            }
            Err(error) => {
                self.push_toast(
                    "Add remote host",
                    format!("The inventory could not be updated: {error}"),
                    NotificationLevel::Error,
                    None,
                );
            }
        }
    }

    /// Connect to a remote host off the UI thread, then create (or reuse) its session and tab.
    fn open_remote_session(&mut self, host_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.remote_connecting.as_deref() == Some(host_id) {
            return;
        }
        self.session_switcher = None;
        let Some(host) = self
            .remote_hosts
            .iter()
            .find(|host| host.id == host_id)
            .cloned()
        else {
            self.push_toast(
                "Remote host",
                format!("Host {host_id} is no longer in the inventory"),
                NotificationLevel::Error,
                None,
            );
            return;
        };
        self.remote_connecting = Some(host.id.clone());
        cx.notify();
        let services = Arc::clone(&self.services);
        let (sender, receiver) = flume::bounded(1);
        let host_for_thread = host.clone();
        let spawn = std::thread::Builder::new()
            .name("nexus-remote-connect".to_owned())
            .spawn(move || {
                let _ = sender.send(services.remote_client(&host_for_thread));
            });
        if let Err(error) = spawn {
            self.remote_connecting = None;
            self.push_toast(
                "Remote host",
                format!("Could not start the connection worker: {error}"),
                NotificationLevel::Error,
                Some(ToastAction::RetryRemote {
                    host_id: host.id.clone(),
                }),
            );
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.remote_connecting = None;
                match outcome {
                    Ok(Ok(client)) => this.finish_remote_session(host, client, window, cx),
                    Ok(Err(error)) => {
                        this.services.invalidate_remote(&host.id);
                        let detail = error.to_string();
                        this.push_toast(
                            format!("Couldn't connect to {}", host.label),
                            format!("{} · {}", host.endpoint().unwrap_or("-"), detail),
                            NotificationLevel::Error,
                            Some(ToastAction::RetryRemote {
                                host_id: host.id.clone(),
                            }),
                        );
                    }
                    Err(_) => {
                        this.push_toast(
                            format!("Couldn't connect to {}", host.label),
                            "The connection worker stopped unexpectedly".to_owned(),
                            NotificationLevel::Error,
                            Some(ToastAction::RetryRemote {
                                host_id: host.id.clone(),
                            }),
                        );
                    }
                }
                cx.notify();
            });
        });
        self.tasks.push(task);
    }

    #[allow(clippy::needless_pass_by_value)] // The async closure owns the host for its lifetime.
    fn finish_remote_session(
        &mut self,
        host: nexus_client::RemoteHost,
        client: nexus_client::DaemonClient,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session_index = self
            .sessions
            .iter()
            .position(|session| {
                matches!(
                    &session.endpoint,
                    SessionEndpoint::RemoteDaemon { host_id } if host_id == &host.id
                )
            })
            .unwrap_or_else(|| {
                let mut record = SessionRecord::new_local(host.label.clone());
                record.endpoint = SessionEndpoint::RemoteDaemon {
                    host_id: host.id.clone(),
                };
                self.sessions.push(record);
                self.sessions.len() - 1
            });
        self.active_session = session_index;
        let session_id = self.sessions[session_index].id;
        let backend = crate::services::SessionBackend::Remote {
            host_id: host.id.clone(),
            client,
        };
        let config = self.config.clone();
        let services = Arc::clone(&self.services);
        let pane = cx.new(|cx| {
            PaneView::new_remote_at_cwd(window, cx, config, services, backend, PathBuf::new())
        });
        let index = self.active_tab.saturating_add(1).min(self.tabs.len());
        self.tabs.insert(
            index,
            Tab {
                id: TabId::new(),
                session_id,
                group: SplitTree::new(pane),
                maximized: None,
                pinned: false,
                ssh_host_id: None,
                ssh_title: Some(host.label.clone()),
                project_workspace_id: None,
                color: TabColor::Standard,
                dormant: None,
            },
        );
        self.activate_tab_index(index);
        self.rebuild_session_links();
        self.screen = WorkspaceScreen::Terminal;
        self.session_switcher = None;
        self.focus_active(window, cx);
        cx.notify();
    }

    fn session_remote_host(&self, session_id: Option<&str>) -> Option<String> {
        let id = session_id.and_then(|value| uuid::Uuid::parse_str(value).ok())?;
        self.sessions
            .iter()
            .find(|session| session.id == SessionId(id))
            .and_then(|session| match &session.endpoint {
                SessionEndpoint::RemoteDaemon { host_id } => Some(host_id.clone()),
                SessionEndpoint::Local => None,
            })
    }

    /// Restore a dormant tab whose owning session lives on a remote daemon. The archived screen
    /// is seeded as soon as the tunnel is up; the daemon owns the live PTY.
    fn activate_remote_persisted_tab(
        &mut self,
        index: usize,
        host_id: &str,
        state: nexus_activity::PersistedTabState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.remote_connecting.as_deref() == Some(host_id) {
            return;
        }
        let Some(host) = self
            .remote_hosts
            .iter()
            .find(|host| host.id == host_id)
            .cloned()
        else {
            self.settings_notice = Some(format!(
                "The remote host for this tab is no longer in the inventory ({host_id})."
            ));
            cx.notify();
            return;
        };
        self.pending_persisted_activation = Some(PendingPersistedActivation {
            index,
            state: state.clone(),
        });
        self.remote_connecting = Some(host.id.clone());
        cx.notify();
        let services = Arc::clone(&self.services);
        let host_for_thread = host.clone();
        let (sender, receiver) = flume::bounded(1);
        if let Err(error) = std::thread::Builder::new()
            .name("nexus-remote-restore".to_owned())
            .spawn(move || {
                let _ = sender.send(services.remote_client(&host_for_thread));
            })
        {
            self.remote_connecting = None;
            self.pending_persisted_activation = None;
            self.settings_notice = Some(format!(
                "Could not start the remote restore worker: {error}"
            ));
            cx.notify();
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.remote_connecting = None;
                match outcome {
                    Ok(Ok(client)) => {
                        let cwd = match &state.pane_kind {
                            nexus_activity::PersistedPaneKind::Local { cwd } => cwd.clone(),
                            _ => PathBuf::new(),
                        };
                        let restored_context = RestoredSessionContext {
                            title: state.title.clone(),
                            previous_cwd: Some(cwd.clone()),
                            command_count: state.snapshot.blocks.len(),
                        };
                        let backend = crate::services::SessionBackend::Remote {
                            host_id: host.id.clone(),
                            client,
                        };
                        let config = this.config.clone();
                        let services = Arc::clone(&this.services);
                        let pane_key = (!state.pane_key.is_empty()).then(|| state.pane_key.clone());
                        let lineage = state.tab_lineage_id;
                        let pane = cx.new(|cx| {
                            PaneView::new_restored_remote(
                                window,
                                cx,
                                config,
                                services,
                                backend,
                                cwd,
                                lineage,
                                restored_context,
                                pane_key,
                            )
                        });
                        pane.update(cx, |pane, cx| {
                            pane.seed_restored_snapshot(
                                state.snapshot.clone(),
                                state.draft.clone(),
                                window,
                                cx,
                            );
                        });
                        if let Some(tab) = this.tabs.get_mut(index) {
                            tab.group = SplitTree::new(pane);
                            tab.maximized = None;
                            tab.dormant = None;
                        }
                        this.pending_persisted_activation = None;
                        this.activate_tab_index(index);
                        this.focus_active(window, cx);
                    }
                    Ok(Err(error)) => {
                        this.services.invalidate_remote(&host.id);
                        this.pending_persisted_activation = None;
                        this.push_toast(
                            format!("Couldn't restore {}", host.label),
                            format!("{} · {error}", host.endpoint().unwrap_or("-")),
                            NotificationLevel::Error,
                            Some(ToastAction::RetryRemote {
                                host_id: host.id.clone(),
                            }),
                        );
                    }
                    Err(_) => {
                        this.pending_persisted_activation = None;
                        this.push_toast(
                            format!("Couldn't restore {}", host.label),
                            "The restore worker stopped unexpectedly".to_owned(),
                            NotificationLevel::Error,
                            Some(ToastAction::RetryRemote {
                                host_id: host.id.clone(),
                            }),
                        );
                    }
                }
                cx.notify();
            });
        });
        self.tasks.push(task);
    }

    #[allow(clippy::needless_pass_by_value)] // The async closure owns the closed-tab record.
    fn reopen_remote_tab(
        &mut self,
        closed: ClosedTab,
        host_id: String,
        cwd: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self
            .remote_hosts
            .iter()
            .find(|host| host.id == host_id)
            .cloned()
        else {
            self.settings_notice = Some(format!(
                "The remote host for this tab is no longer in the inventory ({host_id})."
            ));
            cx.notify();
            return;
        };
        if self.remote_connecting.as_deref() == Some(host.id.as_str()) {
            self.pending_reopen = Some(closed);
            return;
        }
        self.remote_connecting = Some(host.id.clone());
        let services = Arc::clone(&self.services);
        let host_for_thread = host.clone();
        let (sender, receiver) = flume::bounded(1);
        if let Err(error) = std::thread::Builder::new()
            .name("nexus-remote-reopen".to_owned())
            .spawn(move || {
                let _ = sender.send(services.remote_client(&host_for_thread));
            })
        {
            self.remote_connecting = None;
            self.pending_reopen = Some(closed);
            self.settings_notice =
                Some(format!("Could not start the remote reopen worker: {error}"));
            cx.notify();
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.remote_connecting = None;
                match outcome {
                    Ok(Ok(client)) => {
                        let session_id = if this
                            .sessions
                            .iter()
                            .any(|session| session.id == closed.session_id)
                        {
                            closed.session_id
                        } else {
                            let mut record = SessionRecord::new_local(host.label.clone());
                            record.id = closed.session_id;
                            record.endpoint = SessionEndpoint::RemoteDaemon {
                                host_id: host.id.clone(),
                            };
                            this.sessions.push(record);
                            closed.session_id
                        };
                        let restored_context = RestoredSessionContext {
                            title: closed.title.clone(),
                            previous_cwd: Some(cwd.clone()),
                            command_count: closed.command_count,
                        };
                        let backend = crate::services::SessionBackend::Remote {
                            host_id: host.id.clone(),
                            client,
                        };
                        let config = this.config.clone();
                        let services = Arc::clone(&this.services);
                        let pane_key =
                            (!closed.pane_key.is_empty()).then(|| closed.pane_key.clone());
                        let lineage = closed.tab_lineage_id;
                        let restore_cwd = cwd.clone();
                        let pane = cx.new(|cx| {
                            PaneView::new_restored_remote(
                                window,
                                cx,
                                config,
                                services,
                                backend,
                                restore_cwd,
                                lineage,
                                restored_context,
                                pane_key,
                            )
                        });
                        this.tabs.push(Tab {
                            id: TabId::new(),
                            session_id,
                            group: SplitTree::new(pane),
                            maximized: None,
                            pinned: closed.pinned,
                            ssh_host_id: None,
                            ssh_title: Some(host.label.clone()),
                            project_workspace_id: None,
                            color: closed.color,
                            dormant: None,
                        });
                        this.active_tab = this.tabs.len().saturating_sub(1);
                        this.rebuild_session_links();
                        this.scroll_active_tab_into_view();
                        this.focus_active(window, cx);
                        this.settings_notice = Some(format!(
                            "Reopened “{}”; attached to the remote background session.",
                            closed.title
                        ));
                    }
                    Ok(Err(error)) => {
                        this.services.invalidate_remote(&host.id);
                        this.pending_reopen = Some(closed);
                        this.push_toast(
                            format!("Couldn't reopen {}", host.label),
                            format!("{} · {error}", host.endpoint().unwrap_or("-")),
                            NotificationLevel::Error,
                            Some(ToastAction::RetryRemote {
                                host_id: host.id.clone(),
                            }),
                        );
                    }
                    Err(_) => {
                        this.pending_reopen = Some(closed);
                        this.push_toast(
                            format!("Couldn't reopen {}", host.label),
                            "The reopen worker stopped unexpectedly".to_owned(),
                            NotificationLevel::Error,
                            Some(ToastAction::RetryRemote {
                                host_id: host.id.clone(),
                            }),
                        );
                    }
                }
                cx.notify();
            });
        });
        self.tasks.push(task);
    }

    fn push_toast(
        &mut self,
        title: impl Into<String>,
        detail: impl Into<String>,
        level: NotificationLevel,
        action: Option<ToastAction>,
    ) {
        let id = self.next_toast_id;
        self.next_toast_id = self.next_toast_id.wrapping_add(1).max(1);
        self.toasts.push_front(Toast {
            id,
            key: None,
            title: title.into(),
            detail: detail.into(),
            level,
            action,
        });
        self.toasts.truncate(4);
    }

    /// Show or update one alert identified by `key`, so reconnect attempts do not stack.
    fn upsert_toast(
        &mut self,
        key: String,
        title: impl Into<String>,
        detail: impl Into<String>,
        level: NotificationLevel,
        action: Option<ToastAction>,
    ) {
        let title = title.into();
        let detail = detail.into();
        if let Some(toast) = self
            .toasts
            .iter_mut()
            .find(|toast| toast.key.as_deref() == Some(key.as_str()))
        {
            toast.title = title;
            toast.detail = detail;
            toast.level = level;
            toast.action = action;
            return;
        }
        let id = self.next_toast_id;
        self.next_toast_id = self.next_toast_id.wrapping_add(1).max(1);
        self.toasts.push_front(Toast {
            id,
            key: Some(key),
            title,
            detail,
            level,
            action,
        });
        self.toasts.truncate(4);
    }

    fn dismiss_toast_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let before = self.toasts.len();
        self.toasts
            .retain(|toast| toast.key.as_deref() != Some(key));
        if self.toasts.len() != before {
            cx.notify();
        }
    }

    fn dismiss_toast(&mut self, id: u64, cx: &mut Context<Self>) {
        self.toasts.retain(|toast| toast.id != id);
        cx.notify();
    }

    fn run_toast_action(
        &mut self,
        action: ToastAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            ToastAction::RetryRemote { host_id } => {
                self.services.invalidate_remote(&host_id);
                self.open_remote_session(&host_id, window, cx);
            }
            ToastAction::RetryRemotePane { host_id, pane_key } => {
                self.services.invalidate_remote(&host_id);
                let pane = self
                    .tabs
                    .iter()
                    .flat_map(|tab| tab.group.panes())
                    .find_map(|(_, pane)| (pane.read(cx).pane_key() == pane_key).then_some(pane));
                if let Some(pane) = pane {
                    pane.update(cx, |pane, cx| pane.retry_remote_reconnect(window, cx));
                } else {
                    // The tab closed while the alert was up; fall back to opening the host.
                    self.open_remote_session(&host_id, window, cx);
                }
            }
        }
    }

    fn handle_app_toast(&mut self, toast: AppToast, cx: &mut Context<Self>) {
        match toast {
            AppToast::Reconnecting {
                host_id,
                host_label,
                attempt,
                attempts,
            } => {
                self.upsert_toast(
                    format!("remote-reconnect:{host_id}"),
                    format!("Reconnecting to {host_label}"),
                    format!(
                        "Attempt {attempt} of {attempts} · sessions stay open while the SSH \
                         tunnel reconnects"
                    ),
                    NotificationLevel::Progress,
                    None,
                );
            }
            AppToast::GaveUp {
                host_id,
                host_label,
                pane_key,
                detail,
            } => {
                self.upsert_toast(
                    format!("remote-reconnect:{host_id}"),
                    format!("Couldn't reconnect to {host_label}"),
                    detail,
                    NotificationLevel::Error,
                    Some(ToastAction::RetryRemotePane { host_id, pane_key }),
                );
            }
            AppToast::Restored { host_id } => {
                self.dismiss_toast_key(&format!("remote-reconnect:{host_id}"), cx);
                return;
            }
        }
        cx.notify();
    }

    fn push_notification(
        &mut self,
        title: impl Into<String>,
        detail: impl Into<String>,
        level: NotificationLevel,
    ) {
        let title = title.into();
        let detail = detail.into();
        if self
            .notifications
            .front()
            .is_some_and(|item| item.title == title && item.detail == detail)
        {
            return;
        }
        let id = self.next_notification_id;
        self.next_notification_id = self.next_notification_id.wrapping_add(1).max(1);
        self.notifications.push_front(AppNotification {
            id,
            title,
            detail,
            level,
            unread: !self.notifications_open,
        });
        self.notifications.truncate(100);
    }

    fn ssh_notification_title(&self, host_id: SshHostId) -> String {
        self.ssh_hosts
            .iter()
            .find(|host| host.id == host_id)
            .map_or_else(|| "SSH".to_owned(), |host| format!("SSH · {}", host.label))
    }

    fn push_ssh_log(&mut self, host_id: SshHostId, message: impl Into<String>) {
        let message = message.into();
        let level = if message.to_ascii_lowercase().contains("failed")
            || message.to_ascii_lowercase().contains("error")
            || message.to_ascii_lowercase().contains("changed")
        {
            NotificationLevel::Error
        } else if message.to_ascii_lowercase().contains("cancel")
            || message.to_ascii_lowercase().contains("warning")
        {
            NotificationLevel::Warning
        } else if message.to_ascii_lowercase().contains("ready")
            || message.to_ascii_lowercase().contains("connected")
        {
            NotificationLevel::Success
        } else {
            NotificationLevel::Info
        };
        self.push_notification(self.ssh_notification_title(host_id), message, level);
    }

    fn reset_ssh_log(&mut self, host_id: SshHostId, message: impl Into<String>) {
        self.push_ssh_log(host_id, message);
    }

    #[allow(clippy::needless_pass_by_value)]
    fn replace_ssh_tab(
        &mut self,
        index: usize,
        host_id: SshHostId,
        spec: nexus_ssh::SshTerminalSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(existing_tab) = self.tabs.get(index) else {
            return;
        };
        let (restored_snapshot, restored_draft, tab_lineage_id, previous_title) = {
            let existing_pane = existing_tab.active_pane().read(cx);
            (
                existing_pane.persisted_snapshot(
                    MAX_PERSISTED_BLOCKS_PER_TAB,
                    MAX_PERSISTED_OUTPUT_PER_TAB,
                    MAX_PERSISTED_OUTPUT_LINES_PER_BLOCK,
                ),
                existing_pane.draft_text(cx),
                existing_pane.tab_lineage_id(),
                existing_tab
                    .ssh_title
                    .clone()
                    .unwrap_or_else(|| existing_pane.title()),
            )
        };
        let restored_context = RestoredSessionContext {
            title: previous_title,
            previous_cwd: restored_snapshot.cwd.clone(),
            command_count: restored_snapshot.blocks.len(),
        };
        let ssh_title = ssh_host_tab_title(&spec.host);
        let command = session_command(&spec);
        let connection_key = spec.connection_id.to_string();
        self.ssh_connection_status
            .insert(connection_key.clone(), ConnectionStatus::Connected);
        self.ssh_connection_detail.remove(&connection_key);
        let pane = cx.new(|cx| {
            PaneView::new_restored_ssh(
                window,
                cx,
                self.config.clone(),
                Arc::clone(&self.services),
                command,
                tab_lineage_id,
                restored_context,
                None,
            )
        });
        pane.update(cx, |pane, cx| {
            pane.seed_restored_snapshot(restored_snapshot, restored_draft, window, cx);
        });
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        tab.group = SplitTree::new(pane);
        tab.maximized = None;
        tab.ssh_host_id = Some(host_id);
        tab.ssh_title = Some(ssh_title);
        tab.project_workspace_id = None;
        self.activate_tab_index(index);
        self.screen = WorkspaceScreen::Terminal;
        self.ssh_connecting = None;
        self.ssh_status.insert(host_id, ConnectionStatus::Connected);
        self.ssh_status_detail.remove(&host_id);
        self.push_ssh_log(
            host_id,
            "New interactive terminal channel is ready; prior tab history was retained",
        );
        self.focus_active(window, cx);
        cx.notify();
    }

    fn reconnect_ssh_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(host_id) = self.tabs.get(index).and_then(|tab| tab.ssh_host_id) else {
            return;
        };
        if self.ssh_connecting.is_some() {
            return;
        }
        self.ssh_connecting = Some(host_id);
        self.ssh_status
            .insert(host_id, ConnectionStatus::Reconnecting);
        self.ssh_status_detail.insert(
            host_id,
            "Re-establishing the managed SSH connection".to_owned(),
        );
        self.reset_ssh_log(host_id, "Reconnect requested");
        self.push_ssh_log(host_id, "Checking reusable ControlMaster connection");
        let receiver = match self.services.ssh.open_terminal(host_id) {
            Ok(receiver) => receiver,
            Err(error) => {
                let detail = error.to_string();
                self.ssh_connecting = None;
                self.pending_persisted_activation = None;
                self.ssh_status.insert(host_id, ConnectionStatus::Failed);
                self.ssh_status_detail.insert(host_id, detail.clone());
                self.push_ssh_log(host_id, format!("Reconnect failed: {detail}"));
                cx.notify();
                return;
            }
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(Ok(spec)) => this.replace_ssh_tab(index, host_id, spec, window, cx),
                Ok(Err(error)) => {
                    let detail = error.to_string();
                    this.ssh_connecting = None;
                    this.ssh_status.insert(host_id, ConnectionStatus::Failed);
                    this.ssh_status_detail.insert(host_id, detail.clone());
                    this.push_ssh_log(host_id, format!("Reconnect failed: {detail}"));
                    cx.notify();
                }
                Err(_) => {
                    let detail = "SSH service stopped before reconnect completed".to_owned();
                    this.ssh_connecting = None;
                    this.ssh_status.insert(host_id, ConnectionStatus::Failed);
                    this.ssh_status_detail.insert(host_id, detail.clone());
                    this.push_ssh_log(host_id, detail);
                    cx.notify();
                }
            });
        });
        self.tasks.push(task);
        cx.notify();
    }

    fn reconnect_active_ssh_if_needed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        if tab.ssh_host_id.is_none()
            || self.ssh_connecting.is_some()
            || tab.active_pane().read(cx).is_dormant()
        {
            return;
        }
        if matches!(
            tab.active_pane().read(cx).status(),
            SessionStatus::Exited | SessionStatus::Disconnected | SessionStatus::Failed
        ) {
            self.reconnect_ssh_tab(self.active_tab, window, cx);
        }
    }

    fn set_theme_horizon_action(
        &mut self,
        _: &SetThemeHorizon,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_product_theme(nexus_domain::theme::ThemeId::Horizon, window, cx);
    }

    fn set_theme_horizon_bright_action(
        &mut self,
        _: &SetThemeHorizonBright,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_product_theme(nexus_domain::theme::ThemeId::HorizonBright, window, cx);
    }

    fn set_theme_legacy_action(
        &mut self,
        _: &SetThemeLegacy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_product_theme(nexus_domain::theme::ThemeId::Legacy, window, cx);
    }

    fn apply_product_theme(
        &mut self,
        theme: nexus_domain::theme::ThemeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = theme.key();
        match nexus_domain::theme::theme(theme).appearance {
            nexus_domain::theme::ThemeAppearance::Dark => {
                key.clone_into(&mut self.config.appearance.dark_theme);
                self.config.appearance.appearance_mode = nexus_domain::config::AppearanceMode::Dark;
            }
            nexus_domain::theme::ThemeAppearance::Light => {
                key.clone_into(&mut self.config.appearance.light_theme);
                self.config.appearance.appearance_mode =
                    nexus_domain::config::AppearanceMode::Light;
            }
        }
        let _ = nexus_domain::theme::set_active_theme_key(key);
        crate::theme::apply_component_theme(cx);
        self.save_config(window, cx);
        cx.notify();
    }

    fn apply_system_appearance(
        &mut self,
        dark: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.config.appearance.appearance_mode != nexus_domain::config::AppearanceMode::System {
            return;
        }
        let key = self.config.appearance.theme_key_for(dark).to_owned();
        if nexus_domain::theme::active_theme_key() == key {
            return;
        }
        if nexus_domain::theme::set_active_theme_key(&key) {
            crate::theme::apply_component_theme(cx);
            cx.notify();
        }
    }

    /// Select a theme into its Dark/Light slot and apply it when it is the resolved one.
    fn select_theme_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(theme) = nexus_domain::theme::theme_by_key(key) else {
            return;
        };
        match theme.appearance {
            nexus_domain::theme::ThemeAppearance::Dark => {
                key.clone_into(&mut self.config.appearance.dark_theme);
            }
            nexus_domain::theme::ThemeAppearance::Light => {
                key.clone_into(&mut self.config.appearance.light_theme);
            }
        }
        let os_dark = matches!(
            window.appearance(),
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
        );
        if self.config.appearance.resolved_theme_key(os_dark) == key {
            let _ = nexus_domain::theme::set_active_theme_key(key);
            crate::theme::apply_component_theme(cx);
        }
        self.save_config(window, cx);
        cx.notify();
    }

    fn set_appearance_mode(
        &mut self,
        mode: nexus_domain::config::AppearanceMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.appearance.appearance_mode = mode;
        let os_dark = matches!(
            window.appearance(),
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
        );
        let key = self
            .config
            .appearance
            .resolved_theme_key(os_dark)
            .to_owned();
        let _ = nexus_domain::theme::set_active_theme_key(&key);
        crate::theme::apply_component_theme(cx);
        self.save_config(window, cx);
        cx.notify();
    }

    fn toggle_vertical_tabs_action(
        &mut self,
        _: &ToggleVerticalTabs,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.appearance.vertical_tabs = !self.config.appearance.vertical_tabs;
        self.screen = WorkspaceScreen::Terminal;
        self.command_palette_open = false;
        self.save_config_async(cx);
    }

    fn toggle_notifications_action(
        &mut self,
        _: &ToggleNotifications,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.notifications_open = !self.notifications_open;
        if self.notifications_open {
            for item in &mut self.notifications {
                item.unread = false;
            }
        }
        self.command_palette_open = false;
        self.tab_menu = None;
        cx.notify();
    }

    fn toggle_private_mode_action(
        &mut self,
        _: &TogglePrivateMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = self.tabs[self.active_tab].active_pane().clone();
        pane.update(cx, PaneView::toggle_private_mode);
    }

    fn toggle_classic_terminal_action(
        &mut self,
        _: &ToggleClassicTerminal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = self.tabs[self.active_tab].active_pane().clone();
        pane.update(cx, |pane, cx| pane.toggle_classic_terminal(window, cx));
    }

    fn reset_composer_height_action(
        &mut self,
        _: &ResetComposerHeight,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = self.tabs[self.active_tab].active_pane().clone();
        pane.update(cx, PaneView::reset_composer_height);
    }

    fn toggle_side_panel_action(
        &mut self,
        _: &ToggleSidePanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(feature = "side-panel")]
        {
            self.side_panel_open = !self.side_panel_open;
            self.screen = WorkspaceScreen::Terminal;
            self.command_palette_open = false;
            self.tab_menu = None;
            if self.side_panel_open && self.side_panel_section == SidePanelSection::Workspaces {
                self.refresh_project_workspaces(window, cx);
            }
            cx.notify();
        }
        #[cfg(not(feature = "side-panel"))]
        {
            let _ = (window, cx);
            self.side_panel_open = false;
        }
    }

    fn toggle_full_screen(
        &mut self,
        _: &ToggleFullScreen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entering_fullscreen = !window.is_fullscreen();
        tracing::info!(
            entering_fullscreen,
            "requesting native fullscreen transition; AppKit owns menu-bar and titlebar reveal"
        );
        window.toggle_fullscreen();
        self.command_palette_open = false;
        cx.notify();
    }

    fn connect_ssh_host(
        &mut self,
        host_id: SshHostId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.connect_ssh_host_with_intent(host_id, SshSessionOpenIntent::ReuseArchived, window, cx);
    }

    /// Human label of the leaf that owns a connection, for the auth sheet.
    fn ssh_pane_label_for_connection(&self, connection_id: &str, cx: &gpui::App) -> Option<String> {
        for tab in &self.tabs {
            for (_, pane) in tab.panes() {
                let pane = pane.read(cx);
                if let PaneKind::Ssh {
                    connection_id: id, ..
                } = pane.pane_kind()
                    && id == connection_id
                {
                    return Some(pane.title());
                }
            }
        }
        None
    }

    fn ssh_runtime_platform(&self, host_id: SshHostId, cx: &gpui::App) -> Option<SshHostPlatform> {
        self.tabs
            .iter()
            .filter(|tab| tab.ssh_host_id == Some(host_id))
            .find_map(|tab| {
                let pane = tab.active_pane().read(cx);
                if pane.is_dormant() {
                    return None;
                }
                pane.remote_platform()
                    .and_then(ssh_host_platform_from_remote)
            })
    }

    fn ssh_tab_presence(&self, host_id: SshHostId, cx: &gpui::App) -> SshTabPresence {
        let mut presence = SshTabPresence::default();
        let mut first_any = None;
        let mut first_live = None;
        let mut active_match = None;
        for (index, tab) in self.tabs.iter().enumerate() {
            if tab.ssh_host_id != Some(host_id) {
                continue;
            }
            first_any.get_or_insert(index);
            if index == self.active_tab {
                active_match = Some(index);
            }
            let pane = tab.active_pane().read(cx);
            if pane.is_dormant() {
                presence.dormant_count += 1;
                continue;
            }
            match pane.status() {
                SessionStatus::Starting | SessionStatus::Ready => {
                    presence.live_count += 1;
                    first_live.get_or_insert(index);
                }
                SessionStatus::Exited | SessionStatus::Disconnected | SessionStatus::Failed => {
                    presence.ended_count += 1;
                }
            }
        }
        presence.preferred_index = first_live.or(active_match).or(first_any);
        presence
    }

    fn open_existing_ssh_tab(
        &mut self,
        host_id: SshHostId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let desired_mode = self
            .ssh_hosts
            .iter()
            .find(|host| host.id == host_id)
            .map_or(RemoteMode::Classic, |host| host.remote_mode);
        let preferred = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.ssh_host_id == Some(host_id))
            .filter(|(_, tab)| {
                matches!(
                    (tab.active_pane().read(cx).pane_kind(), desired_mode),
                    (
                        PaneKind::Ssh {
                            remote_mode: nexus_domain::RemoteInteractionMode::Enhanced,
                            ..
                        },
                        RemoteMode::Enhanced
                    ) | (
                        PaneKind::Ssh {
                            remote_mode: nexus_domain::RemoteInteractionMode::Classic,
                            ..
                        },
                        RemoteMode::Classic
                    )
                )
            })
            .map(|(index, tab)| (index, tab.active_pane().read(cx).status()))
            .min_by_key(|(index, status)| {
                let priority = match status {
                    SessionStatus::Ready | SessionStatus::Starting => 0usize,
                    SessionStatus::Exited | SessionStatus::Disconnected | SessionStatus::Failed => {
                        1
                    }
                };
                (priority, usize::from(*index != self.active_tab), *index)
            })
            .map(|(index, _)| index);
        let Some(index) = preferred else {
            return false;
        };
        self.activate_tab_index(index);
        self.screen = WorkspaceScreen::Terminal;
        self.command_palette_open = false;
        self.tab_menu = None;
        self.scroll_active_tab_into_view();
        if self
            .tabs
            .get(index)
            .is_some_and(|tab| tab.active_pane().read(cx).is_dormant())
        {
            self.activate_persisted_tab(index, window, cx);
        } else {
            self.focus_active(window, cx);
            self.reconnect_active_ssh_if_needed(window, cx);
        }
        cx.notify();
        true
    }

    fn connect_new_ssh_session(
        &mut self,
        host_id: SshHostId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.connect_ssh_host_with_intent(host_id, SshSessionOpenIntent::New, window, cx);
    }

    fn connect_ssh_host_with_intent(
        &mut self,
        host_id: SshHostId,
        intent: SshSessionOpenIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ssh_connecting.is_some() {
            return;
        }
        self.ssh_connecting = Some(host_id);
        self.ssh_status.insert(host_id, ConnectionStatus::Resolving);
        self.ssh_status_detail.insert(
            host_id,
            "Resolving SSH profile and OpenSSH capabilities".to_owned(),
        );
        self.reset_ssh_log(host_id, "Connection requested");
        let receiver = match self.services.ssh.open_terminal(host_id) {
            Ok(receiver) => receiver,
            Err(error) => {
                self.ssh_connecting = None;
                self.ssh_status.insert(host_id, ConnectionStatus::Failed);
                let detail = error.to_string();
                self.ssh_status_detail.insert(host_id, detail.clone());
                self.push_ssh_log(host_id, detail);
                cx.notify();
                return;
            }
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(Ok(spec)) => this.create_ssh_tab(host_id, spec, intent, window, cx),
                Ok(Err(error)) => {
                    let detail = error.to_string();
                    this.ssh_connecting = None;
                    this.pending_persisted_activation = None;
                    this.ssh_status.insert(host_id, ConnectionStatus::Failed);
                    this.ssh_status_detail.insert(host_id, detail.clone());
                    this.push_ssh_log(host_id, detail);
                    cx.notify();
                }
                Err(_) => {
                    let detail = "SSH service stopped before returning a connection".to_owned();
                    this.ssh_connecting = None;
                    this.pending_persisted_activation = None;
                    this.ssh_status.insert(host_id, ConnectionStatus::Failed);
                    this.ssh_status_detail.insert(host_id, detail.clone());
                    this.push_ssh_log(host_id, detail);
                    cx.notify();
                }
            });
        });
        self.tasks.push(task);
    }

    fn cancel_ssh_host_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ssh_form_open = false;
        self.ssh_editing_host = None;
        self.ssh_delete_pending = None;
        clear_input(&self.ssh_label, window, cx);
        clear_input(&self.ssh_hostname, window, cx);
        clear_input(&self.ssh_port, window, cx);
        clear_input(&self.ssh_username, window, cx);
        clear_input(&self.ssh_folder, window, cx);
        clear_input(&self.ssh_tags, window, cx);
        self.ssh_platform = SshHostPlatform::Auto;
        self.ssh_favorite = false;
        cx.notify();
    }

    fn begin_new_ssh_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ssh_editing_host = None;
        self.ssh_delete_pending = None;
        self.ssh_form_open = true;
        clear_input(&self.ssh_label, window, cx);
        clear_input(&self.ssh_hostname, window, cx);
        set_input_value(&self.ssh_port, "22", window, cx);
        set_input_value(
            &self.ssh_username,
            std::env::var("USER").unwrap_or_default(),
            window,
            cx,
        );
        clear_input(&self.ssh_folder, window, cx);
        clear_input(&self.ssh_tags, window, cx);
        self.ssh_platform = SshHostPlatform::Auto;
        self.ssh_favorite = false;
        self.ssh_enhanced_integration = self
            .config
            .ssh
            .default_remote_mode
            .eq_ignore_ascii_case("enhanced");
        self.ssh_label
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn begin_edit_ssh_host(&mut self, host: SshHost, window: &mut Window, cx: &mut Context<Self>) {
        self.ssh_editing_host = Some(host.id);
        self.ssh_delete_pending = None;
        self.ssh_form_open = true;
        set_input_value(&self.ssh_label, host.label, window, cx);
        set_input_value(&self.ssh_hostname, host.hostname, window, cx);
        set_input_value(&self.ssh_port, host.port.to_string(), window, cx);
        set_input_value(&self.ssh_username, host.username, window, cx);
        set_input_value(
            &self.ssh_folder,
            host.folder.clone().unwrap_or_default(),
            window,
            cx,
        );
        set_input_value(&self.ssh_tags, host.tags.join(", "), window, cx);
        self.ssh_platform = host.platform;
        self.ssh_favorite = host.favorite;
        self.ssh_enhanced_integration = host.remote_mode == RemoteMode::Enhanced;
        self.ssh_label
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn save_ssh_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let label = self.ssh_label.read(cx).value().trim().to_owned();
        let hostname = self.ssh_hostname.read(cx).value().trim().to_owned();
        let username = self.ssh_username.read(cx).value().trim().to_owned();
        let folder = self.ssh_folder.read(cx).value().trim().to_owned();
        let tags = parse_ssh_tags(&self.ssh_tags.read(cx).value());
        let port_text = self.ssh_port.read(cx).value().trim().to_owned();
        let port = if port_text.is_empty() {
            22
        } else {
            match port_text.parse::<u16>() {
                Ok(port) if port != 0 => port,
                _ => {
                    self.settings_notice =
                        Some("SSH port must be an integer from 1 to 65535.".to_owned());
                    cx.notify();
                    return;
                }
            }
        };
        let mut draft = self
            .ssh_editing_host
            .and_then(|host_id| self.ssh_hosts.iter().find(|host| host.id == host_id))
            .map_or_default(ssh_host_draft_from_existing);
        draft.id = self.ssh_editing_host;
        draft.label = label;
        draft.hostname = hostname;
        draft.username = username;
        draft.port = port;
        draft.folder = (!folder.is_empty()).then_some(folder);
        draft.tags = tags;
        draft.platform = self.ssh_platform;
        draft.favorite = self.ssh_favorite;
        draft.remote_mode = if self.ssh_enhanced_integration {
            RemoteMode::Enhanced
        } else {
            RemoteMode::Classic
        };
        draft.remote_shell = None;
        let receiver = match self.services.ssh.save_host(draft) {
            Ok(receiver) => receiver,
            Err(error) => {
                self.settings_notice = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            if let Ok(result) = receiver.recv_async().await {
                let _ = this.update_in(cx, |this, window, cx| match result {
                    Ok(host) => {
                        this.ssh_form_open = false;
                        this.ssh_editing_host = None;
                        this.ssh_delete_pending = None;
                        this.ssh_hosts.retain(|item| item.id != host.id);
                        this.ssh_hosts.push(host.clone());
                        sort_ssh_hosts_for_manager(&mut this.ssh_hosts);
                        clear_input(&this.ssh_label, window, cx);
                        clear_input(&this.ssh_hostname, window, cx);
                        clear_input(&this.ssh_port, window, cx);
                        clear_input(&this.ssh_username, window, cx);
                        clear_input(&this.ssh_folder, window, cx);
                        clear_input(&this.ssh_tags, window, cx);
                        this.ssh_platform = SshHostPlatform::Auto;
                        this.ssh_favorite = false;
                        this.settings_notice = Some("SSH host saved locally.".to_owned());
                        cx.notify();
                    }
                    Err(error) => {
                        this.settings_notice = Some(error.to_string());
                        cx.notify();
                    }
                });
            }
        });
        self.tasks.push(task);
    }

    fn toggle_ssh_host_favorite(
        &mut self,
        host_id: SshHostId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self
            .ssh_hosts
            .iter()
            .find(|host| host.id == host_id)
            .cloned()
        else {
            return;
        };
        let mut draft = ssh_host_draft_from_existing(&host);
        draft.favorite = !host.favorite;
        let receiver = match self.services.ssh.save_host(draft) {
            Ok(receiver) => receiver,
            Err(error) => {
                self.settings_notice = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, _, cx| {
                match result {
                    Ok(Ok(saved)) => {
                        this.ssh_hosts.retain(|host| host.id != saved.id);
                        this.ssh_hosts.push(saved);
                        sort_ssh_hosts_for_manager(&mut this.ssh_hosts);
                    }
                    Ok(Err(error)) => this.settings_notice = Some(error.to_string()),
                    Err(_) => {
                        this.settings_notice = Some(
                            "SSH service stopped before favorite update completed.".to_owned(),
                        );
                    }
                }
                cx.notify();
            });
        });
        self.tasks.push(task);
    }

    fn delete_ssh_host(&mut self, host_id: SshHostId, window: &mut Window, cx: &mut Context<Self>) {
        if self.ssh_editing_host != Some(host_id) {
            return;
        }
        if self.ssh_tab_presence(host_id, cx).has_tab() {
            self.settings_notice = Some(
                "Close all tabs for this host before deleting its saved configuration.".to_owned(),
            );
            cx.notify();
            return;
        }
        if self.ssh_delete_pending != Some(host_id) {
            self.ssh_delete_pending = Some(host_id);
            self.settings_notice = Some(
                "Press Delete host again to remove the saved host and its local records."
                    .to_owned(),
            );
            cx.notify();
            return;
        }
        self.ssh_delete_pending = None;
        let receiver = match self.services.ssh.delete_host(host_id) {
            Ok(receiver) => receiver,
            Err(error) => {
                self.settings_notice = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(Ok(true)) => {
                        this.ssh_hosts.retain(|host| host.id != host_id);
                        this.ssh_status.remove(&host_id);
                        this.ssh_status_detail.remove(&host_id);
                        this.ssh_form_open = false;
                        this.ssh_editing_host = None;
                        clear_input(&this.ssh_label, window, cx);
                        clear_input(&this.ssh_hostname, window, cx);
                        clear_input(&this.ssh_port, window, cx);
                        clear_input(&this.ssh_username, window, cx);
                        clear_input(&this.ssh_folder, window, cx);
                        clear_input(&this.ssh_tags, window, cx);
                        this.ssh_platform = SshHostPlatform::Auto;
                        this.ssh_favorite = false;
                        this.settings_notice = Some("SSH host deleted locally.".to_owned());
                    }
                    Ok(Ok(false)) => {
                        this.settings_notice = Some("SSH host was already absent.".to_owned());
                    }
                    Ok(Err(error)) => this.settings_notice = Some(error.to_string()),
                    Err(_) => {
                        this.settings_notice =
                            Some("SSH service stopped before deletion completed.".to_owned());
                    }
                }
                cx.notify();
            });
        });
        self.tasks.push(task);
    }

    fn import_ssh_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = std::env::var_os("HOME")
            .map_or_else(|| PathBuf::from("."), PathBuf::from)
            .join(".ssh/config");
        let receiver = match self.services.ssh.import_ssh_config(path) {
            Ok(receiver) => receiver,
            Err(error) => {
                self.settings_notice = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            if let Ok(result) = receiver.recv_async().await {
                let _ = this.update_in(cx, |this, _, cx| {
                    this.settings_notice = Some(match result {
                        Ok(0) => "No new concrete aliases were found in ~/.ssh/config.".to_owned(),
                        Ok(count) => format!("Imported {count} SSH config aliases."),
                        Err(error) => error.to_string(),
                    });
                    cx.notify();
                });
            }
        });
        self.tasks.push(task);
    }

    fn open_ssh_configuration_folder(&mut self, cx: &mut Context<Self>) {
        self.settings_notice = Some(match default_infrastructure_workspace_root() {
            Ok(path) => match open_local_target(&path, TargetLocation::default()) {
                Ok(()) => format!("Opened SSH configuration folder: {}", path.display()),
                Err(error) => error,
            },
            Err(error) => format!("Could not resolve SSH configuration folder: {error}"),
        });
        cx.notify();
    }

    fn answer_ssh_prompt(&mut self, accepted: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.ssh_auth_prompt.take() else {
            return;
        };
        let response = if accepted {
            if prompt.kind == AuthPromptKind::HostKeyConfirmation {
                Some("yes".to_owned())
            } else {
                Some(self.ssh_auth_response.read(cx).value().to_string())
            }
        } else {
            None
        };
        let _ = self.services.ssh.respond_to_prompt(
            prompt.id,
            response,
            self.ssh_remember_password && prompt.kind == AuthPromptKind::Password,
        );
        clear_input(&self.ssh_auth_response, window, cx);
        self.ssh_remember_password = false;
        cx.notify();
    }

    fn browse_remote_path(
        &mut self,
        host_id: SshHostId,
        path: RemotePath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.remote_browser_host != Some(host_id) {
            self.remote_history.clear();
            self.remote_history_index = None;
        }
        if self
            .remote_history_index
            .and_then(|index| self.remote_history.get(index))
            != Some(&path)
        {
            const MAX_REMOTE_HISTORY: usize = 128;
            let keep = self.remote_history_index.map_or(0, |index| index + 1);
            self.remote_history.truncate(keep);
            self.remote_history.push(path.clone());
            if self.remote_history.len() > MAX_REMOTE_HISTORY {
                let remove = self.remote_history.len() - MAX_REMOTE_HISTORY;
                self.remote_history.drain(..remove);
            }
            self.remote_history_index = Some(self.remote_history.len() - 1);
        }
        self.load_remote_path(host_id, path, window, cx);
    }

    fn load_remote_path(
        &mut self,
        host_id: SshHostId,
        path: RemotePath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let requested_path = path.clone();
        self.remote_browser_generation = self.remote_browser_generation.wrapping_add(1);
        let request_generation = self.remote_browser_generation;
        self.remote_browser_host = Some(host_id);
        self.remote_browser_path = Some(path.clone());
        self.remote_browser_loading = true;
        self.remote_browser_error = None;
        self.remote_entries.clear();

        let receiver = match self.services.ssh.list_directory(host_id, path) {
            Ok(receiver) => receiver,
            Err(error) => {
                self.remote_browser_loading = false;
                self.remote_browser_error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, _, cx| {
                if this.remote_browser_generation != request_generation
                    || this.remote_browser_host != Some(host_id)
                    || this.remote_browser_path.as_ref() != Some(&requested_path)
                {
                    return;
                }
                match result {
                    Ok(Ok(entries)) => {
                        // Apply the generation-bound direct response. The broadcast event
                        // channel is bounded and may drop non-critical duplicates, so it must not
                        // own the browser loading lifecycle.
                        this.remote_entries = entries;
                        this.remote_browser_loading = false;
                        this.remote_browser_error = None;
                    }
                    Ok(Err(error)) => {
                        this.remote_browser_loading = false;
                        this.remote_browser_error = Some(error.to_string());
                    }
                    Err(error) => {
                        this.remote_browser_loading = false;
                        this.remote_browser_error = Some(format!(
                            "SFTP directory request ended before a result was returned: {error}"
                        ));
                    }
                }
                cx.notify();
            });
        });
        self.tasks.push(task);
        cx.notify();
    }

    fn browse_remote_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(host_id) = self.remote_browser_host else {
            return;
        };
        let Some(index) = self.remote_history_index.filter(|index| *index > 0) else {
            return;
        };
        let next = index - 1;
        let Some(path) = self.remote_history.get(next).cloned() else {
            return;
        };
        self.remote_history_index = Some(next);
        self.load_remote_path(host_id, path, window, cx);
    }

    fn browse_remote_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(host_id) = self.remote_browser_host else {
            return;
        };
        let Some(index) = self.remote_history_index else {
            return;
        };
        let next = index + 1;
        let Some(path) = self.remote_history.get(next).cloned() else {
            return;
        };
        self.remote_history_index = Some(next);
        self.load_remote_path(host_id, path, window, cx);
    }

    fn refresh_remote_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(host_id), Some(path)) =
            (self.remote_browser_host, self.remote_browser_path.clone())
        else {
            return;
        };
        self.load_remote_path(host_id, path, window, cx);
    }

    fn remote_browser_contains(&self, host_id: SshHostId, remote_path: &RemotePath) -> bool {
        self.remote_browser_host == Some(host_id)
            && remote_path
                .parent()
                .is_some_and(|parent| self.remote_browser_path.as_ref() == Some(&parent))
    }

    fn download_remote_file(
        &mut self,
        host_id: SshHostId,
        remote_path: RemotePath,
        file_name: String,
        cx: &mut Context<Self>,
    ) {
        let downloads = std::env::var_os("HOME")
            .map_or_else(|| PathBuf::from("."), PathBuf::from)
            .join("Downloads");
        let local_path = downloads.join(file_name);
        let (detail, level) = match self.services.ssh.start_transfer(TransferRequest::download(
            host_id,
            remote_path,
            local_path.clone(),
        )) {
            Ok(_) => (
                format!("Download queued for {}.", local_path.display()),
                NotificationLevel::Info,
            ),
            Err(error) => (error.to_string(), NotificationLevel::Error),
        };
        self.push_notification("SSH transfer", detail, level);
        cx.notify();
    }

    #[allow(clippy::needless_pass_by_value)]
    fn edit_remote_file(
        &mut self,
        host_id: SshHostId,
        remote_path: RemotePath,
        cx: &mut Context<Self>,
    ) {
        let (detail, level) = match self
            .services
            .ssh
            .start_remote_edit(host_id, remote_path.clone())
        {
            Ok(_) => (
                format!("Preparing remote edit for {}.", remote_path.as_str()),
                NotificationLevel::Info,
            ),
            Err(error) => (error.to_string(), NotificationLevel::Error),
        };
        self.push_notification("SSH remote edit", detail, level);
        cx.notify();
    }

    fn cancel_transfer(&mut self, id: TransferId, cx: &mut Context<Self>) {
        let (detail, level) = if self.services.ssh.cancel_transfer(id) {
            (
                "Transfer cancellation requested".to_owned(),
                NotificationLevel::Warning,
            )
        } else {
            (
                "Transfer is no longer active".to_owned(),
                NotificationLevel::Info,
            )
        };
        self.push_notification("SSH transfer", detail, level);
        cx.notify();
    }

    #[allow(clippy::needless_pass_by_value)]
    fn retry_transfer(&mut self, transfer: TransferSnapshot, cx: &mut Context<Self>) {
        let request = match transfer.direction {
            TransferDirection::Upload => TransferRequest::upload(
                transfer.host_id,
                transfer.local_path.clone(),
                transfer.remote_path.clone(),
            ),
            TransferDirection::Download => TransferRequest::download(
                transfer.host_id,
                transfer.remote_path.clone(),
                transfer.local_path.clone(),
            ),
        };
        let (detail, level) = match self.services.ssh.start_transfer(request) {
            Ok(_) => (
                format!("Retry queued for {}", transfer_display_name(&transfer)),
                NotificationLevel::Info,
            ),
            Err(error) => (error.to_string(), NotificationLevel::Error),
        };
        self.push_notification("SSH transfer", detail, level);
        cx.notify();
    }

    #[allow(clippy::needless_pass_by_value)]
    fn queue_dropped_uploads(
        &mut self,
        host_id: SshHostId,
        destination_directory: RemotePath,
        paths: &[PathBuf],
        cx: &mut Context<Self>,
    ) {
        const MAX_DROPPED_FILES: usize = 32;
        let mut queued = 0usize;
        let mut rejected = 0usize;
        let mut first_error = None;

        for local_path in paths.iter().take(MAX_DROPPED_FILES) {
            if !local_path.is_file() {
                rejected += 1;
                continue;
            }
            let Some(file_name) = local_path
                .file_name()
                .and_then(|value| value.to_str())
                .filter(|value| !value.is_empty())
            else {
                rejected += 1;
                continue;
            };
            let result = destination_directory
                .join(file_name)
                .and_then(|remote_path| {
                    self.services
                        .ssh
                        .start_transfer(TransferRequest::upload(
                            host_id,
                            local_path.clone(),
                            remote_path,
                        ))
                        .map(|_| ())
                        .map_err(|error| error.to_string())
                });
            match result {
                Ok(()) => queued += 1,
                Err(error) => {
                    rejected += 1;
                    first_error.get_or_insert(error);
                }
            }
        }

        rejected += paths.len().saturating_sub(MAX_DROPPED_FILES);
        let detail = match (queued, rejected, first_error) {
            (0, _, Some(error)) => format!("No files were queued: {error}"),
            (0, _, None) => {
                "Drop regular files into the SFTP area; folders are not uploaded in the MVP."
                    .to_owned()
            }
            (queued, 0, _) => format!(
                "Queued {queued} file(s) for upload to {}.",
                remote_path_display(&destination_directory)
            ),
            (queued, rejected, Some(error)) => {
                format!("Queued {queued} file(s); skipped {rejected}. First error: {error}")
            }
            (queued, rejected, None) => {
                format!("Queued {queued} file(s); skipped {rejected} non-file or excess item(s).")
            }
        };
        let level = if queued == 0 {
            NotificationLevel::Warning
        } else {
            NotificationLevel::Info
        };
        self.push_notification("SSH upload", detail, level);
        cx.notify();
    }

    fn handle_ssh_event(&mut self, event: SshEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            SshEvent::HostsChanged(mut hosts) => {
                sort_ssh_hosts_for_manager(&mut hosts);
                self.ssh_hosts = hosts;
            }
            SshEvent::ConnectionStatus {
                host_id,
                connection_id,
                status,
                detail,
            } => {
                self.ssh_status.insert(host_id, status);
                if let Some(connection_id) = connection_id {
                    let key = connection_id.to_string();
                    self.ssh_connection_status.insert(key.clone(), status);
                    if let Some(detail) = detail.as_ref() {
                        self.ssh_connection_detail
                            .insert(key, brief_ssh_detail(detail));
                    } else if matches!(
                        status,
                        ConnectionStatus::Connected | ConnectionStatus::Offline
                    ) {
                        self.ssh_connection_detail.remove(&key);
                    }
                }
                let stage = connection_status_stage(status);
                if let Some(detail) = detail {
                    self.push_ssh_log(host_id, format!("{stage}: {}", brief_ssh_detail(&detail)));
                    self.ssh_status_detail.insert(host_id, detail);
                } else {
                    self.push_ssh_log(host_id, stage);
                    if matches!(
                        status,
                        ConnectionStatus::Connected | ConnectionStatus::Offline
                    ) {
                        self.ssh_status_detail.remove(&host_id);
                    }
                }
            }
            SshEvent::AuthenticationPrompt(prompt) => {
                let status = if prompt.kind == AuthPromptKind::HostKeyConfirmation {
                    ConnectionStatus::TrustRequired
                } else {
                    ConnectionStatus::Authenticating
                };
                let detail = auth_prompt_log(prompt.kind, &prompt.message);
                self.ssh_status.insert(prompt.host_id, status);
                self.ssh_status_detail
                    .insert(prompt.host_id, detail.clone());
                if let Some(connection_id) = prompt.connection_id {
                    let key = connection_id.to_string();
                    self.ssh_connection_status.insert(key.clone(), status);
                    self.ssh_connection_detail
                        .insert(key, brief_ssh_detail(&detail));
                }
                self.push_ssh_log(prompt.host_id, detail);
                self.ssh_auth_prompt = Some(prompt);
                self.ssh_auth_response
                    .update(cx, |input, cx| input.focus(window, cx));
            }
            SshEvent::AuthenticationCancelled { host_id } => {
                self.push_ssh_log(host_id, "Authentication was cancelled");
                self.ssh_status.insert(host_id, ConnectionStatus::Failed);
                self.ssh_status_detail
                    .insert(host_id, "Authentication was cancelled".to_owned());
            }
            SshEvent::RemoteDirectory { .. } => {
                // Directory contents are applied through the generation-bound request/reply
                // channel in `load_remote_path`. The broadcast event remains available for
                // observers, but must not bypass stale-response protection in this view.
            }
            SshEvent::TransferUpdated(snapshot) => {
                let refresh_remote_directory = snapshot.direction == TransferDirection::Upload
                    && snapshot.state == TransferState::Completed
                    && self.remote_browser_contains(snapshot.host_id, &snapshot.remote_path);
                if matches!(snapshot.state, TransferState::Completed) {
                    self.push_notification(
                        "SSH transfer",
                        format!(
                            "{} completed: {}",
                            transfer_direction_label(snapshot.direction),
                            transfer_display_name(&snapshot)
                        ),
                        NotificationLevel::Success,
                    );
                }
                self.transfers.insert(snapshot.id, snapshot);
                prune_finished_transfers(&mut self.transfers);
                if refresh_remote_directory {
                    self.refresh_remote_browser(window, cx);
                }
            }
            SshEvent::RemoteEditUpdated(snapshot) => match snapshot.state {
                RemoteEditState::Ready => {
                    if let Some(local_path) = snapshot.local_path.as_deref() {
                        let (detail, level) = match open_local_target(
                            local_path,
                            TargetLocation::default(),
                        ) {
                            Ok(()) => (
                                format!(
                                    "Editing {}. Saves are synchronized through SFTP after a remote conflict check.",
                                    snapshot.remote_path.as_str()
                                ),
                                NotificationLevel::Info,
                            ),
                            Err(error) => (error, NotificationLevel::Error),
                        };
                        self.push_notification("SSH remote edit", detail, level);
                    }
                }
                RemoteEditState::Saved => {
                    let refresh_remote_directory =
                        self.remote_browser_contains(snapshot.host_id, &snapshot.remote_path);
                    self.push_notification(
                        "SSH remote edit",
                        format!("Remote edit saved: {}", snapshot.remote_path.as_str()),
                        NotificationLevel::Success,
                    );
                    if refresh_remote_directory {
                        self.refresh_remote_browser(window, cx);
                    }
                }
                RemoteEditState::Conflict | RemoteEditState::Failed => {
                    let detail = snapshot.error.unwrap_or_else(|| {
                        format!(
                            "Remote edit could not continue: {}",
                            snapshot.remote_path.as_str()
                        )
                    });
                    self.push_notification("SSH remote edit", detail, NotificationLevel::Error);
                }
                RemoteEditState::Closed => {
                    if let Some(error) = snapshot.error {
                        self.push_notification(
                            "SSH remote edit",
                            error,
                            NotificationLevel::Warning,
                        );
                    }
                }
                _ => {}
            },
            SshEvent::ForwardStatus { detail, .. } => {
                if let Some(detail) = detail {
                    self.push_notification("SSH forwarding", detail, NotificationLevel::Info);
                }
            }
            SshEvent::Warning(message) => {
                self.push_notification("SSH warning", message, NotificationLevel::Warning);
            }
        }
    }

    fn new_tab_action(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.active_tab.saturating_add(1).min(self.tabs.len());
        self.create_tab(index, false, window, cx);
    }

    /// The "New administrator terminal" row of a menu (tab context menu and application menu).
    ///
    /// Elevation is deliberately a *window* action, not a per-tab one: Windows will not hand an
    /// elevated token to a process that a non-elevated process created, so the only way to run a
    /// genuinely privileged shell is to start a second, elevated Nexus that hosts it. The new
    /// window is ephemeral (it restores nothing and persists nothing), which is why the user's tabs
    /// stay exactly where they are. `cwd` decides where that elevated window opens.
    #[cfg(target_os = "windows")]
    fn administrator_menu_row(cwd: PathBuf, cx: &mut Context<Self>) -> AnyElement {
        let already_elevated = nexus_process::is_elevated().unwrap_or(false);
        let label = if already_elevated {
            "Already running as administrator"
        } else {
            "New administrator terminal"
        };
        let mut item = div()
            .id("administrator-menu-row")
            .flex()
            .items_center()
            .justify_between()
            .h(px(32.0))
            .px_2()
            .rounded_md()
            .child(label)
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(Palette::faint())
                    .child("UAC"),
            );
        if already_elevated {
            return item.into_any_element();
        }
        item = item
            .cursor_pointer()
            .hover(|this| this.bg(Palette::surface()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    // Both menus stay open on other overlays; close them so the consent prompt reads as
                    // "this is what I asked for".
                    this.tab_menu = None;
                    this.command_palette_open = false;
                    this.notifications_open = false;
                    this.request_administrator_terminal(&cwd, cx);
                }),
            );
        item.into_any_element()
    }

    /// macOS/Linux keep elevation inside the shell (`sudo`); the menu entry does not exist there.
    #[cfg(not(target_os = "windows"))]
    fn administrator_menu_row(_cwd: PathBuf, _cx: &mut Context<Self>) -> AnyElement {
        div().into_any_element()
    }

    /// The tab-menu form of [`Self::administrator_menu_row`]: elevation starts in that tab's
    /// directory, so the elevated window lands where the user was working.
    fn administrator_tab_menu_item(
        &mut self,
        tab_index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cwd = self
            .tabs
            .get(tab_index)
            .map(|tab| tab.active_pane().read(cx).current_cwd())
            .or_else(user_home_directory)
            .unwrap_or_else(|| PathBuf::from("C:\\"));
        Self::administrator_menu_row(cwd, cx)
    }

    /// Ask Windows for administrator consent and open the elevated window in `cwd`.
    #[cfg(target_os = "windows")]
    fn request_administrator_terminal(&mut self, cwd: &std::path::Path, cx: &mut Context<Self>) {
        let executable = match std::env::current_exe() {
            Ok(executable) => executable,
            Err(error) => {
                self.push_notification(
                    "Administrator terminal",
                    format!("Could not locate the Nexus executable: {error}"),
                    NotificationLevel::Error,
                );
                return;
            }
        };
        let arguments = format!("--elevated --cwd \"{}\"", cwd.display());
        match nexus_process::run_elevated(&executable, &arguments, Some(cwd)) {
            Ok(()) => self.push_notification(
                "Administrator terminal",
                "Windows is asking for administrator consent; the elevated window opens separately because a session cannot be raised in place.",
                NotificationLevel::Info,
            ),
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                self.push_notification(
                    "Administrator terminal",
                    "The administrator request was declined.",
                    NotificationLevel::Info,
                );
            }
            Err(error) => self.push_notification(
                "Administrator terminal",
                format!("Could not start the elevated window: {error}"),
                NotificationLevel::Error,
            ),
        }
        cx.notify();
    }

    fn select_session_1(
        &mut self,
        _: &SelectSession1,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_session_action(1, window, cx);
    }
    fn select_session_2(
        &mut self,
        _: &SelectSession2,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_session_action(2, window, cx);
    }
    fn select_session_3(
        &mut self,
        _: &SelectSession3,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_session_action(3, window, cx);
    }
    fn select_session_4(
        &mut self,
        _: &SelectSession4,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_session_action(4, window, cx);
    }
    fn select_session_5(
        &mut self,
        _: &SelectSession5,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_session_action(5, window, cx);
    }
    fn select_session_6(
        &mut self,
        _: &SelectSession6,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_session_action(6, window, cx);
    }
    fn select_session_7(
        &mut self,
        _: &SelectSession7,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_session_action(7, window, cx);
    }
    fn select_session_8(
        &mut self,
        _: &SelectSession8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_session_action(8, window, cx);
    }

    fn close_tab_action(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.screen == WorkspaceScreen::Settings {
            self.close_settings(window, cx);
        } else if self.screen == WorkspaceScreen::Hosts {
            self.show_terminal(window, cx);
        } else if self
            .tabs
            .get(self.active_tab)
            .is_some_and(|tab| tab.pane_count() > 1)
        {
            self.close_focused_pane(window, cx);
        } else {
            self.request_close_active(cx);
        }
    }

    fn request_close_active(&mut self, cx: &mut Context<Self>) {
        self.request_close_at(self.active_tab, cx);
    }

    pub fn should_close_window(&mut self, cx: &mut Context<Self>) -> bool {
        if self.allow_window_close_once {
            self.allow_window_close_once = false;
            return true;
        }
        let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.requires_close_confirmation(cx))
        else {
            return true;
        };
        self.window_close_pending = true;
        self.active_session = self
            .session_index_of(self.tabs[index].session_id)
            .unwrap_or(self.active_session);
        self.active_tab = index;
        self.screen = WorkspaceScreen::Terminal;
        self.close_confirmation = Some(self.tabs[index].id);
        cx.notify();
        false
    }

    fn continue_window_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.requires_close_confirmation(cx))
        else {
            self.window_close_pending = false;
            self.allow_window_close_once = true;
            window.remove_window();
            return;
        };
        self.active_session = self
            .session_index_of(self.tabs[index].session_id)
            .unwrap_or(self.active_session);
        self.active_tab = index;
        self.screen = WorkspaceScreen::Terminal;
        self.close_confirmation = Some(self.tabs[index].id);
        cx.notify();
    }

    /// Single guarded close entry used by the tab "×", Cmd-W, the context menu and the
    /// confirmation dialog. The request is keyed by stable `TabId`, never by a render-time index:
    /// a drag-reorder, background activation or bulk close between paint and click must not move
    /// the guard to a different tab.
    fn request_close_at(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tab_id) = self.tabs.get(index).map(|tab| tab.id) else {
            return;
        };
        self.request_close_tab(tab_id, cx);
    }

    fn request_close_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
            self.close_confirmation = None;
            return;
        };
        if self.tabs[index].requires_close_confirmation(cx) {
            self.close_confirmation = Some(tab_id);
            cx.notify();
            return;
        }
        self.close_tab_at(index, cx);
    }

    fn close_tab_at(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.tabs.is_empty() || index >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(index);
        let ghost_width = self
            .tab_widths
            .get(&tab.id)
            .map_or(244.0 * self.config.appearance.zoom, SpringValue::position);
        let ghost_title: SharedString = tab.active_pane().read(cx).title().into();
        self.tab_widths.remove(&tab.id);
        // Land the surviving pills on the same snappy curve as a closing pane; the target width
        // changes on the next render because the visible tab count dropped.
        let close = close_config();
        for spring in self.tab_widths.values_mut() {
            let position = spring.position();
            *spring = SpringValue::new(position, close);
        }
        self.closing_tabs.push(ClosingTabGhost {
            index,
            session_id: tab.session_id,
            color: tab.color,
            title: ghost_title,
            width: ghost_width,
            presence: SpringValue::new(1.0, close),
        });
        let (title, cwd, lineage, command_count, workspace_root, pane_key) = {
            let pane = tab.active_pane().read(cx);
            let context = pane.context_snapshot();
            (
                pane.title(),
                pane.current_cwd(),
                pane.tab_lineage_id(),
                pane.completed_command_count(),
                context.workspace_root,
                pane.pane_key().to_owned(),
            )
        };
        if self.config.session_archive.enabled {
            let remote_host_id = self
                .sessions
                .iter()
                .find(|session| session.id == tab.session_id)
                .and_then(|session| match &session.endpoint {
                    SessionEndpoint::RemoteDaemon { host_id } => Some(host_id.clone()),
                    SessionEndpoint::Local => None,
                });
            let kind = if let Some(root) = workspace_root
                && tab.project_workspace_id.is_some()
            {
                ClosedTabKind::Project { root }
            } else if let Some(host_id) = tab.ssh_host_id {
                ClosedTabKind::Ssh { host_id }
            } else if let Some(host_id) = remote_host_id {
                ClosedTabKind::Remote { host_id, cwd }
            } else {
                ClosedTabKind::Local { cwd }
            };
            self.recently_closed.push_front(ClosedTab {
                title,
                session_id: tab.session_id,
                pinned: tab.pinned,
                color: tab.color,
                tab_lineage_id: lineage,
                pane_key,
                kind,
                command_count,
            });
            self.recently_closed
                .truncate(self.config.session_archive.max_archives);
        }
        tab.close_all_sessions(cx);
        let session_id = self.active_session_id();
        let visible = self.session_tab_indices(session_id);
        self.active_tab = if visible.contains(&self.active_tab) {
            self.active_tab
        } else {
            visible
                .first()
                .copied()
                .unwrap_or_else(|| self.active_tab.min(self.tabs.len().saturating_sub(1)))
        };
        self.rebuild_session_links();
        self.sync_tab_activity(cx);
        self.close_confirmation = None;
        cx.notify();
    }

    fn reopen_closed_tab(
        &mut self,
        _: &ReopenClosedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Closed-tab history is per session: reopening in `electric-oasis` must not resurrect a
        // tab that belonged to `morning-cove`.
        let active_id = self.active_session_id();
        let Some(position) = self
            .recently_closed
            .iter()
            .position(|closed| closed.session_id == active_id)
        else {
            self.settings_notice =
                Some("No recently closed tab is available in this session.".to_owned());
            cx.notify();
            return;
        };
        let Some(closed) = self.recently_closed.remove(position) else {
            return;
        };
        let title = closed.title.clone();
        let can_reattach =
            !closed.pane_key.is_empty() && self.services.session_backend().is_daemon();
        let is_local_reattach = can_reattach && matches!(closed.kind, ClosedTabKind::Local { .. });
        let reopen_pane_key = (!closed.pane_key.is_empty()).then(|| closed.pane_key.clone());
        match closed.kind.clone() {
            ClosedTabKind::Local { cwd } => {
                let restored_context = RestoredSessionContext {
                    title: closed.title.clone(),
                    previous_cwd: Some(cwd.clone()),
                    command_count: closed.command_count,
                };
                let lineage = closed.tab_lineage_id;
                let pane = cx.new(|cx| {
                    PaneView::new_restored_local(
                        window,
                        cx,
                        self.config.clone(),
                        Arc::clone(&self.services),
                        cwd,
                        lineage,
                        restored_context,
                        reopen_pane_key,
                    )
                });
                self.tabs.push(Tab {
                    id: TabId::new(),
                    session_id: active_id,
                    group: SplitTree::new(pane),
                    maximized: None,
                    pinned: closed.pinned,
                    ssh_host_id: None,
                    ssh_title: None,
                    project_workspace_id: None,
                    color: closed.color,
                    dormant: None,
                });
                self.active_tab = self.tabs.len().saturating_sub(1);
                self.rebuild_session_links();
                self.scroll_active_tab_into_view();
                self.focus_active(window, cx);
            }
            ClosedTabKind::Project { root } => {
                self.pending_reopen = Some(closed);
                self.request_project_workspace(root, false, None, window, cx);
            }
            ClosedTabKind::Ssh { host_id } => {
                self.pending_reopen = Some(closed);
                self.connect_ssh_host(host_id, window, cx);
            }
            ClosedTabKind::Remote { host_id, cwd } => {
                self.reopen_remote_tab(closed, host_id, cwd, window, cx);
            }
        }
        self.screen = WorkspaceScreen::Terminal;
        self.settings_notice = Some(if is_local_reattach {
            format!("Reopened “{title}”; attached to its background session.")
        } else {
            format!("Reopening “{title}” as a new session; the previous process is not restored.")
        });
        cx.notify();
    }

    fn next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        let visible = self.visible_tab_indices();
        if visible.is_empty() {
            return;
        }
        let position = self
            .visible_tab_position(self.active_tab)
            .map_or(0, |position| (position + 1) % visible.len());
        self.active_tab = visible[position];
        self.scroll_active_tab_into_view();
        self.screen = WorkspaceScreen::Terminal;
        self.activate_persisted_tab(self.active_tab, window, cx);
        self.sync_active_session_tab();
        self.focus_active(window, cx);
        cx.notify();
    }

    fn previous_tab(&mut self, _: &PreviousTab, window: &mut Window, cx: &mut Context<Self>) {
        let visible = self.visible_tab_indices();
        if visible.is_empty() {
            return;
        }
        let position = self
            .visible_tab_position(self.active_tab)
            .map_or(0, |position| {
                position.checked_sub(1).unwrap_or(visible.len() - 1)
            });
        self.active_tab = visible[position];
        self.scroll_active_tab_into_view();
        self.screen = WorkspaceScreen::Terminal;
        self.activate_persisted_tab(self.active_tab, window, cx);
        self.sync_active_session_tab();
        self.focus_active(window, cx);
        cx.notify();
    }

    fn duplicate_tab(&mut self, _: &DuplicateTab, window: &mut Window, cx: &mut Context<Self>) {
        let (pinned, color) = self
            .tabs
            .get(self.active_tab)
            .map_or((false, TabColor::Standard), |tab| (tab.pinned, tab.color));
        self.create_tab(self.active_tab.saturating_add(1), pinned, window, cx);
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.color = color;
        }
    }

    fn toggle_pin_tab(&mut self, _: &TogglePinTab, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.pinned = !tab.pinned;
            cx.notify();
        }
    }

    fn move_tab_left(&mut self, _: &MoveTabLeft, _: &mut Window, cx: &mut Context<Self>) {
        let visible = self.visible_tab_indices();
        let Some(position) = self.visible_tab_position(self.active_tab) else {
            return;
        };
        if position > 0 {
            let target = visible[position - 1];
            self.tabs.swap(self.active_tab, target);
            self.active_tab = target;
            self.scroll_active_tab_into_view();
            cx.notify();
        }
    }

    fn move_tab_right(&mut self, _: &MoveTabRight, _: &mut Window, cx: &mut Context<Self>) {
        let visible = self.visible_tab_indices();
        let Some(position) = self.visible_tab_position(self.active_tab) else {
            return;
        };
        if position + 1 < visible.len() {
            let target = visible[position + 1];
            self.tabs.swap(self.active_tab, target);
            self.active_tab = target;
            self.scroll_active_tab_into_view();
            cx.notify();
        }
    }

    fn open_session_switcher_action(
        &mut self,
        _: &OpenSessionSwitcher,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let zoom = self.config.appearance.zoom;
        self.open_session_switcher(point(px(96.0 * zoom), px(44.0 * zoom)), window, cx);
    }

    fn new_session_action(&mut self, _: &NewSession, window: &mut Window, cx: &mut Context<Self>) {
        self.create_generated_session(window, cx);
    }

    fn rename_session_action(
        &mut self,
        _: &RenameSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_session_rename(self.active_session_id(), window, cx);
    }

    fn close_session_action(&mut self, _: &CloseSession, _: &mut Window, cx: &mut Context<Self>) {
        self.request_close_session(self.active_session_id(), cx);
    }

    fn next_session_action(
        &mut self,
        _: &NextSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.next_session(1, window, cx);
    }

    fn previous_session_action(
        &mut self,
        _: &PreviousSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.next_session(-1, window, cx);
    }

    fn select_session_action(
        &mut self,
        number: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Hotkeys are 1-based (`⌘1` is the first session); the vector is 0-based.
        if let Some(index) = number.checked_sub(1) {
            self.select_session_number(index, window, cx);
        }
    }

    fn background_sessions_status_action(
        &mut self,
        _: &BackgroundSessionsStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_background_sessions_command(BackgroundSessionsCommand::Status, window, cx);
    }

    fn start_background_sessions_action(
        &mut self,
        _: &StartBackgroundSessions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_background_sessions_command(BackgroundSessionsCommand::Start, window, cx);
    }

    fn reconnect_background_sessions_action(
        &mut self,
        _: &ReconnectBackgroundSessions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_background_sessions_command(BackgroundSessionsCommand::Reconnect, window, cx);
    }

    fn restart_background_sessions_action(
        &mut self,
        _: &RestartBackgroundSessions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_background_sessions_command(BackgroundSessionsCommand::Restart, window, cx);
    }

    fn stop_background_sessions_action(
        &mut self,
        _: &StopBackgroundSessions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_background_sessions_command(BackgroundSessionsCommand::Stop, window, cx);
    }

    /// Run daemon control off the UI thread. A wedged or slow daemon must never freeze paint or
    /// typing; the notice is updated when the worker replies.
    fn run_background_sessions_command(
        &mut self,
        command: BackgroundSessionsCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(
            command,
            BackgroundSessionsCommand::Restart | BackgroundSessionsCommand::Stop
        ) {
            let confirmed = self
                .pending_background_command
                .take()
                .is_some_and(|(pending, at)| {
                    pending == command && at.elapsed() <= std::time::Duration::from_secs(15)
                });
            if !confirmed {
                self.pending_background_command = Some((command, Instant::now()));
                self.background_notice = Some(
                    "This ends every background pane. Run the same command again within 15 seconds to confirm."
                        .to_owned(),
                );
                cx.notify();
                return;
            }
        } else {
            self.pending_background_command = None;
        }
        let (sender, receiver) = flume::bounded(1);
        let spawn = std::thread::Builder::new()
            .name("nexus-background-sessions".to_owned())
            .spawn(move || {
                let _ = sender.send(command.run());
            });
        if let Err(error) = spawn {
            self.settings_notice = Some(format!(
                "Could not start the daemon control worker: {error}"
            ));
            cx.notify();
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| {
                match outcome {
                    Ok(Ok(BackgroundSessionsOutcome { notice, backend })) => {
                        if let Some(backend) = backend {
                            this.services.set_session_backend(backend);
                        }
                        this.background_notice = Some(notice.clone());
                        this.settings_notice = Some(notice);
                    }
                    Ok(Err(error)) => {
                        this.background_notice = Some(error.clone());
                        this.settings_notice = Some(error);
                    }
                    Err(_) => {
                        let message =
                            "Background session control worker stopped unexpectedly.".to_owned();
                        this.background_notice = Some(message.clone());
                        this.settings_notice = Some(message);
                    }
                }
                if let Some(notice) = this.background_notice.clone() {
                    let clear = cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(10))
                            .await;
                        let _ = this.update_in(cx, |this, _window, cx| {
                            if this.background_notice.as_deref() == Some(notice.as_str()) {
                                this.background_notice = None;
                                cx.notify();
                            }
                        });
                    });
                    this.tasks.push(clear);
                }
                cx.notify();
            });
        });
        self.tasks.push(task);
    }

    fn open_settings_action(&mut self, _: &OpenSettings, _: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(cx);
    }

    fn open_keyboard_shortcuts(
        &mut self,
        _: &OpenKeyboardShortcuts,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_section = SettingsSection::KeyboardShortcuts;
        self.settings_notice = None;
        self.open_settings(cx);
    }

    fn show_terminal_action(
        &mut self,
        _: &ShowTerminal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_terminal(window, cx);
    }

    fn open_command_palette_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette_open {
            self.command_palette_open = false;
            self.focus_active(window, cx);
            cx.notify();
            return;
        }
        self.command_palette_open = true;
        self.palette_opacity.reset(0.0);
        self.palette_opacity
            .set_target(1.0, self.config.appearance.reduced_motion);
        self.notifications_open = false;
        self.tab_menu = None;
        if self.command_palette.is_none() {
            self.command_palette = Some(cx.new(|cx| CommandState::new(window, cx)));
        }
        if let Some(palette) = self.command_palette.clone() {
            palette.update(cx, |palette, cx| {
                palette.set_query("", window, cx);
                palette.focus(window, cx);
            });
        }
        cx.notify();
    }

    fn open_command_palette(
        &mut self,
        _: &OpenCommandPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_command_palette_action(window, cx);
    }

    fn split_right(&mut self, _: &SplitRight, window: &mut Window, cx: &mut Context<Self>) {
        self.split_focused_pane(SplitAxis::Horizontal, window, cx);
    }

    fn split_down(&mut self, _: &SplitDown, window: &mut Window, cx: &mut Context<Self>) {
        self.split_focused_pane(SplitAxis::Vertical, window, cx);
    }

    /// Seed pane/layout motion from a split mutation.
    ///
    /// `previous_flexes` already has the new leaf's zero slot padded in, so every spring is keyed
    /// by its post-split index. The new leaf grows from ~0 while the existing leaves animate from
    /// their current ratios to the equal-share target.
    fn apply_split_outcome(
        &mut self,
        tab_index: usize,
        outcome: &SplitOutcome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.tabs.get_mut(tab_index) {
            tab.maximized = None;
        }
        self.pane_opacity
            .insert(outcome.pane_id, SpringValue::new(0.0, focus_config()));
        let config = split_config();
        for (index, flex) in outcome.previous_flexes.iter().enumerate() {
            self.split_motion.insert(
                (outcome.split_id, index),
                SpringValue::new(flex.max(0.01), config),
            );
        }
        self.sync_tab_activity(cx);
        if tab_index == self.active_tab {
            self.begin_pane_layout_animation(window, cx);
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    fn split_focused_pane(
        &mut self,
        axis: SplitAxis,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(PaneId, Entity<PaneView>)> {
        let index = self.tabs.get(self.active_tab).map(|_| self.active_tab)?;
        if self.tabs[index].dormant.is_some() {
            self.settings_notice = Some("Restore this tab before splitting it.".to_owned());
            cx.notify();
            return None;
        }
        if !self.pending_pane_closes.is_empty() {
            self.finalize_pending_pane_closes(cx);
        }
        let tab_id = self.tabs[index].id;
        let target = self.tabs[index].group.focused();
        let source = self.tabs[index].active_pane().clone();
        let kind = source.read(cx).pane_kind();
        if let PaneKind::Ssh { host_id, .. } = kind {
            // A second SSH pane needs its own connection; resolve it off the UI thread.
            self.begin_async_ssh_split(tab_id, target, axis, &host_id, window, cx);
            return None;
        }
        let pane = self.new_pane_like(&source, window, cx);
        let outcome = self.tabs[index]
            .group
            .split_at(target, axis, pane.clone(), [1.0, 1.0])?;
        let pane_id = outcome.pane_id;
        self.apply_split_outcome(index, &outcome, window, cx);
        Some((pane_id, pane))
    }

    /// Create a pane of the same kind as `source`.
    ///
    /// Local shells inherit the focused cwd; project-workspace leaves clone their resolved
    /// command and context so the new leaf runs the same template and startup steps.
    fn new_pane_like(
        &self,
        source: &Entity<PaneView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<PaneView> {
        let (command, context, cwd, backend) = {
            let pane = source.read(cx);
            (
                pane.session_command().cloned(),
                pane.workspace_context().cloned(),
                pane.current_cwd(),
                pane.backend().clone(),
            )
        };
        if let (Some(command), Some(context)) = (command, context) {
            let config = self.config.clone();
            let services = Arc::clone(&self.services);
            return cx.new(|cx| {
                PaneView::new_workspace_from_command(window, cx, config, services, command, context)
            });
        }
        let config = self.config.clone();
        let services = Arc::clone(&self.services);
        if backend.is_remote() {
            return cx
                .new(|cx| PaneView::new_remote_at_cwd(window, cx, config, services, backend, cwd));
        }
        cx.new(|cx| PaneView::new_local_at_cwd(window, cx, config, services, cwd))
    }

    /// Reconnect one failed/offline SSH leaf in place, keeping its tree position and id.
    fn reconnect_ssh_pane(
        &mut self,
        tab_id: TabId,
        pane_id: PaneId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ssh_connecting.is_some() {
            self.settings_notice =
                Some("Another SSH connection is starting; retry in a moment.".to_owned());
            cx.notify();
            return;
        }
        let Some((host_id, connection_id)) = self
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| tab.group.pane(pane_id))
            .map(|pane| {
                let pane = pane.read(cx);
                pane.pane_kind()
            })
            .and_then(|kind| match kind {
                PaneKind::Ssh {
                    host_id,
                    connection_id,
                    ..
                } => Some((host_id, connection_id)),
                PaneKind::LocalShell => None,
            })
        else {
            self.settings_notice = Some("This pane is not an SSH session.".to_owned());
            cx.notify();
            return;
        };
        if self
            .ssh_connection_status
            .get(&connection_id)
            .is_some_and(|status| *status == ConnectionStatus::Connected)
        {
            self.settings_notice = Some("This SSH pane is already connected.".to_owned());
            cx.notify();
            return;
        }
        let Ok(host_uuid) = uuid::Uuid::parse_str(&host_id) else {
            self.settings_notice = Some("The SSH host identifier is invalid.".to_owned());
            cx.notify();
            return;
        };
        let host_id = SshHostId(host_uuid);
        if !self.ssh_hosts.iter().any(|host| host.id == host_id) {
            self.settings_notice = Some("The SSH host is no longer saved.".to_owned());
            cx.notify();
            return;
        }
        self.ssh_connecting = Some(host_id);
        self.ssh_status.insert(host_id, ConnectionStatus::Resolving);
        self.ssh_status_detail
            .insert(host_id, "Reconnecting this pane".to_owned());
        let receiver = match self.services.ssh.open_terminal(host_id) {
            Ok(receiver) => receiver,
            Err(error) => {
                self.ssh_connecting = None;
                self.ssh_status.insert(host_id, ConnectionStatus::Failed);
                self.ssh_status_detail.insert(host_id, error.to_string());
                cx.notify();
                return;
            }
        };
        let config = self.config.clone();
        let services = Arc::clone(&self.services);
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.ssh_connecting = None;
                match result {
                    Ok(Ok(spec)) => {
                        let command = session_command(&spec);
                        let connection_key = spec.connection_id.to_string();
                        this.ssh_connection_status
                            .insert(connection_key.clone(), ConnectionStatus::Connected);
                        this.ssh_connection_detail.remove(&connection_key);
                        let pane =
                            cx.new(|cx| PaneView::new_ssh(window, cx, config, services, command));
                        if !this.replace_pane_entity(tab_id, pane_id, pane, window, cx) {
                            this.settings_notice = Some(
                                "The pane closed before the new connection was ready.".to_owned(),
                            );
                        }
                        this.ssh_status.insert(host_id, ConnectionStatus::Connected);
                        this.ssh_status_detail.remove(&host_id);
                        this.push_ssh_log(host_id, "Pane reconnected");
                    }
                    Ok(Err(error)) => {
                        let detail = error.to_string();
                        this.ssh_status.insert(host_id, ConnectionStatus::Failed);
                        this.ssh_status_detail.insert(host_id, detail.clone());
                        this.push_ssh_log(host_id, detail);
                        cx.notify();
                    }
                    Err(_) => {
                        let detail = "SSH service stopped before returning a connection".to_owned();
                        this.ssh_status.insert(host_id, ConnectionStatus::Failed);
                        this.ssh_status_detail.insert(host_id, detail.clone());
                        this.push_ssh_log(host_id, detail);
                        cx.notify();
                    }
                }
            });
        });
        self.tasks.push(task);
        cx.notify();
    }

    /// Swap the entity behind a leaf and terminate the replaced session.
    fn replace_pane_entity(
        &mut self,
        tab_id: TabId,
        pane_id: PaneId,
        pane: Entity<PaneView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
            return false;
        };
        let previous = self.tabs[index].group.pane(pane_id).cloned();
        if !self.tabs[index].group.replace_pane(pane_id, pane) {
            return false;
        }
        if let Some(previous) = previous {
            previous.update(cx, |pane, _| pane.terminate_session());
        }
        self.focus_pane_in_tab(index, pane_id, window, cx);
        self.sync_tab_activity(cx);
        cx.notify();
        true
    }

    /// Open a second SSH connection for a split and insert the pane when the broker answers.
    fn begin_async_ssh_split(
        &mut self,
        tab_id: TabId,
        target: PaneId,
        axis: SplitAxis,
        host_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host_id) = self
            .ssh_hosts
            .iter()
            .find(|host| host.id.to_string() == host_id)
            .map(|host| host.id)
        else {
            self.settings_notice =
                Some("The SSH host for this pane is no longer saved.".to_owned());
            cx.notify();
            return;
        };
        if self.ssh_connecting.is_some() {
            self.settings_notice =
                Some("Another SSH connection is starting; retry the split in a moment.".to_owned());
            cx.notify();
            return;
        }
        self.ssh_connecting = Some(host_id);
        self.ssh_status.insert(host_id, ConnectionStatus::Resolving);
        self.ssh_status_detail
            .insert(host_id, "Opening a second SSH pane".to_owned());
        let receiver = match self.services.ssh.open_terminal(host_id) {
            Ok(receiver) => receiver,
            Err(error) => {
                self.ssh_connecting = None;
                self.ssh_status.insert(host_id, ConnectionStatus::Failed);
                self.ssh_status_detail.insert(host_id, error.to_string());
                cx.notify();
                return;
            }
        };
        let config = self.config.clone();
        let services = Arc::clone(&self.services);
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.ssh_connecting = None;
                match result {
                    Ok(Ok(spec)) => {
                        let command = session_command(&spec);
                        let connection_key = spec.connection_id.to_string();
                        this.ssh_connection_status
                            .insert(connection_key.clone(), ConnectionStatus::Connected);
                        this.ssh_connection_detail.remove(&connection_key);
                        // The split requested a host-level stage while it resolved; leaving it at
                        // `Resolving` keeps the full-screen "Restoring SSH connection" sheet up
                        // forever even after the new channel is live.
                        this.ssh_status.insert(host_id, ConnectionStatus::Connected);
                        this.ssh_status_detail.remove(&host_id);
                        let pane =
                            cx.new(|cx| PaneView::new_ssh(window, cx, config, services, command));
                        this.insert_split_pane(tab_id, target, axis, pane, window, cx);
                    }
                    Ok(Err(error)) => {
                        let detail = error.to_string();
                        this.ssh_status.insert(host_id, ConnectionStatus::Failed);
                        this.ssh_status_detail.insert(host_id, detail.clone());
                        this.push_ssh_log(host_id, detail);
                        cx.notify();
                    }
                    Err(_) => {
                        let detail = "SSH service stopped before returning a connection".to_owned();
                        this.ssh_status.insert(host_id, ConnectionStatus::Failed);
                        this.ssh_status_detail.insert(host_id, detail.clone());
                        this.push_ssh_log(host_id, detail);
                        cx.notify();
                    }
                }
            });
        });
        self.tasks.push(task);
    }

    fn insert_split_pane(
        &mut self,
        tab_id: TabId,
        target: PaneId,
        axis: SplitAxis,
        pane: Entity<PaneView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
            return;
        };
        let Some(outcome) = self.tabs[index]
            .group
            .split_at(target, axis, pane, [1.0, 1.0])
        else {
            self.settings_notice =
                Some("The pane that requested the split is no longer open.".to_owned());
            cx.notify();
            return;
        };
        self.apply_split_outcome(index, &outcome, window, cx);
    }

    /// Split horizontally and open Git Review in the new right-hand pane.
    ///
    /// Git Review used to replace the focused pane's surface, which looked like a full-window
    /// takeover on a maximized pane. The review is now a normal split: the source terminal keeps
    /// its live session on the left and the diff gets its own pane, with smaller typography.
    fn open_git_review_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        if tab.ssh_host_id.is_some() {
            self.settings_notice = Some("Git Review is available for local tabs only.".to_owned());
            cx.notify();
            return;
        }
        let root = tab.active_pane().read(cx).git_repository_root();
        let Some(root) = root else {
            self.settings_notice = Some("No Git repository is detected for this tab".to_owned());
            cx.notify();
            return;
        };
        let Some((pane_id, pane)) = self.split_focused_pane(SplitAxis::Horizontal, window, cx)
        else {
            return;
        };
        pane.update(cx, |pane, cx| {
            pane.open_git_review_at(root, window, cx);
        });
        self.focus_pane_in_tab(self.active_tab, pane_id, window, cx);
    }

    /// Defer PTY/grid geometry for the tab while a split spring is moving the bounds.
    ///
    /// The visual rectangle animates every frame, but reflowing the shell inside it every frame
    /// makes the prompt visibly twitch. The flush is driven by the settled spring in
    /// `render_split_node`, so the one reflow happens on the frame the divider stops moving.
    /// A slow fallback timer only exists so a hidden window cannot leave the flag stuck.
    fn begin_pane_layout_animation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let panes: Vec<Entity<PaneView>> = self
            .tabs
            .get(self.active_tab)
            .map_or_default(|tab| tab.panes().into_iter().map(|(_, pane)| pane).collect());
        if panes.is_empty() {
            return;
        }
        self.split_layout_animating = true;
        for pane in &panes {
            pane.update(cx, |pane, cx| pane.set_layout_animating(true, cx));
        }
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1200))
                .await;
            let _ = this.update(cx, WorkspaceView::finish_pane_layout_animation);
        })
        .detach();
    }

    fn finish_pane_layout_animation(&mut self, cx: &mut Context<Self>) {
        if !self.split_layout_animating {
            return;
        }
        self.split_layout_animating = false;
        self.finalize_pending_pane_closes(cx);
        let panes: Vec<Entity<PaneView>> = self
            .tabs
            .get(self.active_tab)
            .map_or_default(|tab| tab.panes().into_iter().map(|(_, pane)| pane).collect());
        for pane in panes {
            pane.update(cx, |pane, cx| pane.set_layout_animating(false, cx));
        }
    }

    fn close_pane_action(&mut self, _: &ClosePane, window: &mut Window, cx: &mut Context<Self>) {
        self.close_focused_pane(window, cx);
    }

    fn close_focused_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane_count) = self.tabs.get(self.active_tab).map(Tab::pane_count) else {
            return;
        };
        if pane_count <= 1 {
            self.request_close_active(cx);
            return;
        }
        // A second close while one is still animating would retarget the same axes and resurrect
        // the first leaf's flex. Land the previous close first; the user sees at most one spring
        // per click.
        if !self.pending_pane_closes.is_empty() {
            self.finalize_pending_pane_closes(cx);
        }
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let tab_id = tab.id;
        let pane_id = tab.group.focused();
        let pane = tab.group.pane(pane_id).cloned();
        let content_size = self
            .pane_bounds
            .borrow()
            .get(&pane_id)
            .map(|bounds| bounds.size);
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        let Some(outcome) = tab.group.begin_close(pane_id) else {
            // A lone leaf has no parent axis; fall back to the immediate path.
            tab.group.remove(pane_id);
            if let Some(pane) = &pane {
                pane.update(cx, |pane, _| pane.close_session());
            }
            self.pane_opacity.remove(&pane_id);
            self.pane_bounds.borrow_mut().remove(&pane_id);
            self.sync_tab_activity(cx);
            self.focus_active(window, cx);
            cx.notify();
            return;
        };
        // Replace the soft split springs on this axis with the close curve. Reusing the split
        // springs leaves an overdamped tail: the last few percent of the travel takes hundreds of
        // milliseconds, so the card lingers as a thin strip and the layout moves again later.
        let close = close_config();
        for (index, previous) in outcome.previous_flexes.iter().enumerate() {
            let target = outcome
                .target_flexes
                .get(index)
                .copied()
                .unwrap_or(*previous);
            let mut spring = SpringValue::new(*previous, close);
            spring.set_target(target, false);
            self.split_motion.insert((outcome.split_id, index), spring);
        }
        tab.maximized = None;
        // Keep the session alive until the card has faded. Terminating it now clears the terminal,
        // which makes the shrinking card look like an empty gray strip on the right edge.
        // The card stays linked while its flex animates to zero, so its opacity spring and frozen
        // content size keep working until `finish_pane_layout_animation` removes the leaf.
        self.pending_pane_closes.push(PaneCloseTransition {
            tab_id,
            pane_id,
            split_id: outcome.split_id,
            axis: outcome.axis,
            index: outcome.index,
            start_flex: outcome.start_flex,
            content_size,
        });
        self.sync_tab_activity(cx);
        self.focus_active(window, cx);
        self.begin_pane_layout_animation(window, cx);
        cx.notify();
    }

    /// Remove leaves whose close spring has settled and drop their per-pane state.
    ///
    /// Springs for the closed axis are dropped instead of shifted: after a middle child leaves,
    /// the surviving children occupy new indices and an inherited spring would start the next
    /// pane from the removed pane's zero.
    fn finalize_pending_pane_closes(&mut self, cx: &mut Context<Self>) {
        if self.pending_pane_closes.is_empty() {
            return;
        }
        let transitions = std::mem::take(&mut self.pending_pane_closes);
        for transition in &transitions {
            if let Some(index) = self.tabs.iter().position(|tab| tab.id == transition.tab_id) {
                let (panes, closed_pane) = {
                    let tab = &mut self.tabs[index];
                    let closed_pane = tab.group.pane(transition.pane_id).cloned();
                    let _ = tab.group.remove(transition.pane_id);
                    let panes = tab
                        .group
                        .panes()
                        .into_iter()
                        .map(|(_, pane)| pane)
                        .collect::<Vec<_>>();
                    (panes, closed_pane)
                };
                if let Some(closed_pane) = closed_pane {
                    closed_pane.update(cx, |pane, _| pane.close_session());
                }
                // The tab may not be the active one any more; release its survivors' deferred
                // PTY resize anyway so they do not keep waiting for a later animation.
                for pane in panes {
                    pane.update(cx, |pane, cx| pane.set_layout_animating(false, cx));
                }
            }
            self.pane_opacity.remove(&transition.pane_id);
            self.pane_close_opacity.remove(&transition.pane_id);
            self.pane_bounds.borrow_mut().remove(&transition.pane_id);
            self.split_motion
                .retain(|(split_id, _), _| *split_id != transition.split_id);
        }
        self.prune_split_motion();
        cx.notify();
    }

    /// Drop split springs that no longer map to a live child index.
    fn prune_split_motion(&mut self) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            self.split_motion.clear();
            return;
        };
        let counts = tab.group.axis_child_counts();
        self.split_motion.retain(|(split_id, index), _| {
            counts
                .iter()
                .any(|(live_id, count)| live_id == split_id && *index < *count)
        });
    }

    fn toggle_maximize_pane(
        &mut self,
        _: &ToggleMaximizePane,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        if tab.pane_count() <= 1 {
            return;
        }
        let focused = tab.group.focused();
        let restoring = tab.maximized == Some(focused);
        let root = restoring.then(|| tab.group.root().clone());
        if let Some(root) = root {
            let mut seeds = Vec::new();
            seed_restore_springs(&root, focused, &mut seeds);
            let config = close_config();
            for (split_id, index, start) in seeds {
                self.split_motion
                    .insert((split_id, index), SpringValue::new(start, config));
            }
        }
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        tab.maximized = if restoring { None } else { Some(focused) };
        if restoring {
            self.begin_pane_layout_animation(window, cx);
        }
        cx.notify();
    }

    fn focus_pane_left(&mut self, _: &FocusPaneLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_pane_step(false, window, cx);
    }

    fn focus_pane_right(
        &mut self,
        _: &FocusPaneRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_pane_step(true, window, cx);
    }

    fn focus_pane_up(&mut self, _: &FocusPaneUp, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_pane_step(false, window, cx);
    }

    fn focus_pane_down(&mut self, _: &FocusPaneDown, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_pane_step(true, window, cx);
    }

    fn focus_pane_step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        if tab.pane_count() <= 1 {
            return;
        }
        tab.group.focus_step(forward);
        tab.maximized = None;
        self.sync_tab_activity(cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    fn adjust_text_size(&mut self, delta: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.config.appearance.zoom = (self.config.appearance.zoom + delta).clamp(0.8, 1.5);
        self.save_config(window, cx);
    }

    fn increase_text_size(
        &mut self,
        _: &IncreaseTextSize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adjust_text_size(0.05, window, cx);
    }

    fn decrease_text_size(
        &mut self,
        _: &DecreaseTextSize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adjust_text_size(-0.05, window, cx);
    }

    fn reset_text_size(&mut self, _: &ResetTextSize, window: &mut Window, cx: &mut Context<Self>) {
        self.config.appearance.zoom = 1.0;
        self.save_config(window, cx);
    }

    fn clear_visual_history(
        &mut self,
        _: &ClearVisualHistory,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            tab.active_pane()
                .update(cx, super::pane::PaneView::clear_visual_history);
        }
    }

    fn previous_block(&mut self, _: &PreviousBlock, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            tab.active_pane()
                .update(cx, |pane, cx| pane.navigate_block(true, cx));
        }
    }

    fn next_block(&mut self, _: &NextBlock, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            tab.active_pane()
                .update(cx, |pane, cx| pane.navigate_block(false, cx));
        }
    }

    fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_tab_activity(cx);
        if let Some(tab) = self.tabs.get(self.active_tab) {
            tab.active_pane()
                .update(cx, |pane, cx| pane.focus_prompt(window, cx));
        }
    }

    /// Submit a command to the active tab for automation.
    ///
    /// Used by `scripts/visual-test.py`: the app is a GUI process, so its stdin is not the shell.
    /// This runs the same session submit path the composer uses and returns whether it was accepted.
    pub fn run_programmatic_command(&mut self, command: &str, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return false;
        };
        tab.active_pane()
            .update(cx, |pane, cx| pane.run_programmatic_command(command, cx))
    }

    fn sync_tab_activity(&mut self, cx: &mut Context<Self>) {
        for (index, tab) in self.tabs.iter().enumerate() {
            let tab_active = self.screen == WorkspaceScreen::Terminal && index == self.active_tab;
            let focused = tab.group.focused();
            for (pane_id, pane) in tab.panes() {
                let active = tab_active && pane_id == focused;
                pane.update(cx, |pane, cx| pane.set_tab_active(active, cx));
            }
        }
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.screen = WorkspaceScreen::Settings;
        self.command_palette_open = false;
        self.sync_tab_activity(cx);
        cx.notify();
    }

    fn show_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = WorkspaceScreen::Terminal;
        self.command_palette_open = false;
        self.focus_active(window, cx);
        cx.notify();
    }

    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_terminal(window, cx);
    }

    fn install_shell_integration(&mut self, cx: &mut Context<Self>) {
        let installer = IntegrationInstaller;
        if let Some(plan) = self.pending_integration_plan.take() {
            self.settings_notice = Some(match installer.install(&plan) {
                Ok(result) if result.changed => format!(
                    "Installed shell integration in {}. Open a new tab to activate it.",
                    result.rc_path.display()
                ),
                Ok(result) => format!(
                    "Shell integration is already current in {}.",
                    result.rc_path.display()
                ),
                Err(error) => format!("Shell integration was not installed: {error}"),
            });
            cx.notify();
            return;
        }

        self.settings_notice = Some(match installer.plan_for_current_shell() {
            Ok(plan) if plan.already_installed => format!(
                "Shell integration is current in {}. The local script and source block match the bundled version.",
                plan.rc_path.display()
            ),
            Ok(plan) => {
                let message = format!(
                    "Review the exact change below, then press Confirm installation. Nothing has been written yet.\nRC file: {}\nScript: {}\n{}",
                    plan.rc_path.display(),
                    plan.script_path.display(),
                    plan.preview_diff
                );
                self.pending_integration_plan = Some(plan);
                message
            }
            Err(error) => format!("Shell integration plan failed: {error}"),
        });
        cx.notify();
    }

    fn cancel_shell_integration(&mut self, cx: &mut Context<Self>) {
        self.pending_integration_plan = None;
        self.settings_notice =
            Some("Shell integration change cancelled; no files were modified.".to_owned());
        cx.notify();
    }

    fn uninstall_shell_integration(&mut self, cx: &mut Context<Self>) {
        let installer = IntegrationInstaller;
        self.pending_integration_plan = None;
        self.settings_notice = Some(match installer.plan_for_current_shell() {
            Ok(plan) => match installer.uninstall(plan.shell) {
                Ok(true) => format!(
                    "Removed the Nexus source block from {}. Existing shell sessions are unchanged.",
                    plan.rc_path.display()
                ),
                Ok(false) => format!(
                    "No Nexus source block was found in {}.",
                    plan.rc_path.display()
                ),
                Err(error) => format!("Shell integration was not removed: {error}"),
            },
            Err(error) => format!("Shell integration uninstall plan failed: {error}"),
        });
        cx.notify();
    }

    fn clear_history_all(&mut self, cx: &mut Context<Self>) {
        self.history_repair_pending = false;
        if !self.history_clear_pending {
            self.history_clear_pending = true;
            self.settings_notice = Some(
                "This deletes all Nexus input/search history from the local database and hot cache. Shell files such as .zsh_history/.bash_history are not touched. Press Clear Nexus history again to confirm.".to_owned(),
            );
            cx.notify();
            return;
        }
        self.history_clear_pending = false;
        self.settings_notice = Some(
            match self.services.history.clear_scope(HistoryClearScope::All) {
                Ok(()) => "All Nexus input/search history was cleared. System shell history files were left unchanged.".to_owned(),
                Err(error) => format!("History could not be cleared: {error}"),
            },
        );
        cx.notify();
    }

    fn clear_history_current_directory(&mut self, cx: &mut Context<Self>) {
        self.history_clear_pending = false;
        let cwd = self
            .tabs
            .get(self.active_tab)
            .map(|tab| tab.active_pane().read(cx).current_cwd());
        self.settings_notice = Some(match cwd {
            Some(cwd) => match self
                .services
                .history
                .clear_scope(HistoryClearScope::CurrentDirectory(cwd.clone()))
            {
                Ok(()) => format!("Cleared history recorded for {}.", cwd.display()),
                Err(error) => format!("Directory history could not be cleared: {error}"),
            },
            None => "The active tab has no known local working directory.".to_owned(),
        });
        cx.notify();
    }

    fn clear_history_repository(&mut self, cx: &mut Context<Self>) {
        self.history_clear_pending = false;
        let root = self
            .tabs
            .get(self.active_tab)
            .and_then(|tab| tab.active_pane().read(cx).current_git_root());
        self.settings_notice = Some(match root {
            Some(root) => match self
                .services
                .history
                .clear_scope(HistoryClearScope::Repository(root.clone()))
            {
                Ok(()) => format!(
                    "Cleared history recorded for repository {}.",
                    root.display()
                ),
                Err(error) => format!("Repository history could not be cleared: {error}"),
            },
            None => "The active tab has no detected Git repository.".to_owned(),
        });
        cx.notify();
    }

    /// Logging controls for the Debug section.
    ///
    /// A packaged `.app` has no attached terminal, so this is the only place a user can
    /// turn on the diagnostics that make a hang diagnosable after the fact.
    fn render_logging_settings_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let status = nexus_logging::status();
        let detail = if let Some(error) = &status.error {
            format!("File logging is unavailable: {error}")
        } else {
            format!(
                "Effective level {}. Rotates at {} per file and keeps the newest {} files — about {} on disk. Written this run: {}. Files in the ring: {}. Dropped records: {}.",
                status.level.label(),
                human_bytes(status.max_file_bytes),
                status.max_files,
                human_bytes(status.ring_budget_bytes),
                human_bytes(status.written_bytes),
                status.ring_files,
                status.dropped_records,
            )
        };
        let folder = status.directory.display().to_string();
        let active = status.destination_summary();
        div()
            .mt_3()
            .rounded_md()
            .border_1()
            .border_color(Palette::border())
            .bg(Palette::surface())
            .px_3()
            .py_3()
            .flex()
            .flex_col()
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(Palette::foreground())
                    .child("Logs"),
            )
            .child(
                div()
                    .mt_1()
                    .text_size(px(8.5))
                    .text_color(Palette::muted())
                    .child(
                        "A packaged Nexus is launched without a terminal, so when the interface stops responding there is normally nothing left to inspect. Turning file logging on persists the same diagnostic stream to a rotating file that survives a hang, a crash or a force-quit, and that can be attached to a report. Verbose debug logging additionally records per-phase session bootstrap, block lifecycle, pipeline saturation and slow-frame timing — turn it on, reproduce the problem, then turn it back off.",
                    ),
            )
            .child(toggle_row(
                "Write logs to file",
                "Persist diagnostics to the rotating file below. Records are queued and written by one dedicated thread, so enabling this cannot stall the interface.",
                self.config.logging.file_enabled,
                "debug-log-file-toggle",
                cx.listener(|this, _, window, cx| {
                    this.config.logging.file_enabled = !this.config.logging.file_enabled;
                    this.apply_logging_settings(window, cx);
                }),
            ))
            .child(toggle_row(
                "Verbose debug logging",
                "Raise the level to Debug and add file/line detail plus the high-frequency session, block, pipeline and frame instrumentation. Expect a much larger file; use it to capture a hang, then switch it off.",
                self.config.logging.debug_enabled,
                "debug-log-debug-toggle",
                cx.listener(|this, _, window, cx| {
                    this.config.logging.debug_enabled = !this.config.logging.debug_enabled;
                    this.apply_logging_settings(window, cx);
                }),
            ))
            .child(setting_choice_row(
                "File log level",
                self.config.logging.level.label().to_owned(),
                "debug-log-level-choice",
                cx.listener(|this, _, window, cx| {
                    let levels = nexus_domain::LogLevel::ALL;
                    let current = this.config.logging.level;
                    let index = levels.iter().position(|level| *level == current).unwrap_or(0);
                    this.config.logging.level = levels[(index + 1) % levels.len()];
                    this.apply_logging_settings(window, cx);
                }),
            ))
            .child(toggle_row(
                "Mirror to stderr",
                "Also keep writing to the console that launched Nexus, which is what `just dev` shows. Turn this off when a launcher captures stderr and every record would otherwise appear twice.",
                self.config.logging.stderr_enabled,
                "debug-log-stderr-toggle",
                cx.listener(|this, _, window, cx| {
                    this.config.logging.stderr_enabled = !this.config.logging.stderr_enabled;
                    this.apply_logging_settings(window, cx);
                }),
            ))
            .child(setting_value_row("Log folder", folder))
            .child(setting_value_row("Active file", active))
            .child(
                div()
                    .mt_3()
                    .text_size(px(9.5))
                    .text_color(Palette::muted())
                    .child(detail),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .justify_end()
                    .mt_3()
                    .child(settings_action_button(
                        "debug-log-refresh",
                        "Refresh",
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.settings_notice =
                                Some("Logging status refreshed from the writer thread.".to_owned());
                            cx.notify();
                        }),
                    ))
                    .child(settings_action_button(
                        "debug-log-reveal",
                        "Reveal log folder",
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.reveal_log_folder(cx);
                        }),
                    )),
            )
    }

    /// Apply logging settings to the live subscriber and persist them.
    ///
    /// The runtime switch happens first so the change is observable in the very next
    /// record even if writing the configuration file fails.
    fn apply_logging_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        nexus_logging::apply(&self.config.logging);
        self.save_config(window, cx);
        let status = nexus_logging::status();
        self.settings_notice = Some(format!(
            "Logging updated — level {}, destination {}.",
            status.level.label(),
            status.destination_summary()
        ));
        cx.notify();
    }

    fn reveal_log_folder(&mut self, cx: &mut Context<Self>) {
        let directory = nexus_logging::status().directory;
        self.settings_notice = Some(match reveal_in_file_manager(&directory) {
            Ok(()) => format!("Opened {}.", directory.display()),
            Err(error) => format!("Could not open {}: {error}", directory.display()),
        });
        cx.notify();
    }

    /// Writes a point-in-time diagnostics snapshot next to the other Nexus application data.
    ///
    /// A wedged tab has to be inspected *while it is still wedged*: bounded-queue depths, the
    /// session bootstrap phase and timeline cache occupancy are gone the moment the application is
    /// restarted, which is exactly the recovery step the freeze reports describe.
    fn write_diagnostics_snapshot(&mut self, cx: &mut Context<Self>) {
        if self.diagnostics_running {
            self.settings_notice =
                Some("A diagnostics snapshot is already being written.".to_owned());
            cx.notify();
            return;
        }
        self.diagnostics_running = true;
        let tabs = self
            .tabs
            .iter()
            .map(|tab| {
                let pane = tab.active_pane().read(cx);
                crate::diagnostics::TabDiagnostics {
                    title: pane.title(),
                    remote: tab.ssh_host_id.is_some(),
                    pane: pane.diagnostics(),
                }
            })
            .collect::<Vec<_>>();
        let result = AppConfig::data_dir()
            .map_err(|error| error.to_string())
            .and_then(|directory| {
                crate::diagnostics::write_snapshot(
                    &directory,
                    self.opened_at.elapsed(),
                    self.active_tab,
                    &tabs,
                )
                .map_err(|error| error.to_string())
            });
        self.diagnostics_running = false;
        self.settings_notice = Some(match result {
            Ok(path) => format!("Diagnostics snapshot written to {}.", path.display()),
            Err(error) => format!("Diagnostics snapshot could not be written: {error}"),
        });
        cx.notify();
    }

    fn repair_likely_glued_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.history_clear_pending = false;
        if self.history_repair_running {
            self.settings_notice =
                Some("History repair is already running in the background.".to_owned());
            cx.notify();
            return;
        }
        if !self.history_repair_pending {
            self.history_repair_pending = true;
            self.settings_notice = Some(
                "Repair scans the complete Nexus history database plus local bash/zsh history files and removes only high-confidence command concatenations. Regular shell history files are rewritten atomically only if unchanged during analysis; symlinks/oversized files are skipped. Press Repair glued history again to confirm."
                    .to_owned(),
            );
            cx.notify();
            return;
        }

        self.history_repair_pending = false;
        self.history_repair_running = true;
        self.settings_notice = Some("Analyzing Nexus and local shell history…".to_owned());
        let nexus_receiver = self.services.history.repair_likely_concatenated();
        let shell_receiver = self.services.shell_history.repair_likely_concatenated();
        let task = cx.spawn_in(window, async move |this, cx| {
            let nexus_result = nexus_receiver.recv_async().await;
            let shell_result = match shell_receiver {
                Ok(receiver) => receiver.recv_async().await,
                Err(error) => {
                    let message = match nexus_result {
                        Ok(Ok(nexus)) => format!(
                            "Nexus DB repair completed (removed {} entries), but local shell-history analysis could not start: {error}",
                            nexus.removed_entries
                        ),
                        Ok(Err(nexus_error)) => format!(
                            "Nexus DB repair failed ({nexus_error}); local shell-history analysis could not start: {error}"
                        ),
                        Err(_) => format!(
                            "Nexus history repair worker stopped unexpectedly; local shell-history analysis could not start: {error}"
                        ),
                    };
                    let _ = this.update_in(cx, |this, _, cx| {
                        this.history_repair_running = false;
                        this.settings_notice = Some(message);
                        cx.notify();
                    });
                    return;
                }
            };
            let _ = this.update_in(cx, |this, _, cx| {
                this.history_repair_running = false;
                this.settings_notice = Some(match (nexus_result, shell_result) {
                    (Ok(Ok(nexus)), Ok(Ok(shell))) => format!(
                        "History repair complete. Nexus DB: scanned {}, removed {} suspicious entries ({} command patterns). Local shell history: scanned {} files / {} entries, changed {} files, removed {} entries, skipped {} unsafe/unavailable files.",
                        nexus.scanned_entries,
                        nexus.removed_entries,
                        nexus.suspicious_commands,
                        shell.scanned_files,
                        shell.scanned_entries,
                        shell.changed_files,
                        shell.removed_entries,
                        shell.skipped_files,
                    ),
                    (Ok(Err(error)), Ok(Ok(shell))) => format!(
                        "Local shell-history repair completed (removed {} entries), but Nexus DB repair failed: {error}",
                        shell.removed_entries
                    ),
                    (Ok(Ok(nexus)), Ok(Err(error))) => format!(
                        "Nexus DB repair completed (removed {} entries), but local shell-history repair failed: {error}",
                        nexus.removed_entries
                    ),
                    (Ok(Err(nexus_error)), Ok(Err(shell_error))) => format!(
                        "History repair failed. Nexus DB: {nexus_error}; local shell history: {shell_error}"
                    ),
                    (Err(_), _) =>
                        "Nexus history repair worker stopped unexpectedly.".to_owned(),
                    (_, Err(_)) =>
                        "Local shell-history repair worker stopped unexpectedly.".to_owned(),
                });
                cx.notify();
            });
        });
        self.tasks.push(task);
        cx.notify();
    }

    /// Persist the config without validating/applying it on the UI thread.
    ///
    /// Layout-only switches (vertical tabs) already updated `self.config` and repaint from it;
    /// re-running validation, font resolution and `apply_config` for every pane cost ~120 ms per
    /// toggle. The file write is independent of the window, so it belongs on the background
    /// executor.
    fn save_config_async(&mut self, cx: &mut Context<Self>) {
        let config = self.config.clone();
        cx.background_executor()
            .spawn(async move {
                let _guard = CONFIG_SAVE_LOCK
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if let Err(error) = config.save() {
                    tracing::warn!(%error, "background config save failed");
                }
            })
            .detach();
        cx.notify();
    }

    fn save_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            let composer_height = tab.active_pane().read(cx).composer_height();
            self.config.appearance.composer_height = composer_height;
        }
        self.settings_notice = Some(match self.config.clone().validated() {
            Ok(value) => match value.save() {
                Ok(path) => {
                    window.set_rem_size(px(16.0 * value.appearance.zoom));
                    self.config.clone_from(&value);
                    let panes = self
                        .tabs
                        .iter()
                        .map(|tab| tab.active_pane().clone())
                        .collect::<Vec<_>>();
                    for pane in panes {
                        pane.update(cx, |pane, cx| {
                            pane.apply_config(value.clone(), window, cx);
                        });
                    }
                    format!(
                        "Saved settings to {} and applied prompt/UI settings to open tabs.",
                        path.display()
                    )
                }
                Err(error) => format!("Failed to save settings: {error}"),
            },
            Err(error) => format!("Settings were rejected: {error}"),
        });
        cx.notify();
    }

    /// Render the opt-in right-hand side panel overlay, or an empty element when the feature is
    /// compiled out.
    #[cfg(feature = "side-panel")]
    fn render_side_panel_overlay(
        &mut self,
        alternate_screen_capture: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // The panel overlays native/block terminal content instead of participating in flex
        // sizing, so PTY columns and virtual block wrapping stay stable. A true alternate-screen
        // application gets the unobstructed terminal surface; the panel state is preserved and it
        // reappears when the application returns to normal screen.
        if !side_panel_visible_for_terminal_surface(self.side_panel_open, alternate_screen_capture)
        {
            return div().into_any_element();
        }
        div()
            .absolute()
            .top(px(0.0))
            .right(px(0.0))
            .bottom(px(0.0))
            .w(px(320.0))
            .occlude()
            .child(self.render_side_panel(cx))
            .into_any_element()
    }

    /// The default build has no side panel. Still read the state so restore/settings stay
    /// consistent, but never paint a surface or reserve layout for it.
    #[cfg(not(feature = "side-panel"))]
    fn render_side_panel_overlay(
        &mut self,
        alternate_screen_capture: bool,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let _ =
            side_panel_visible_for_terminal_surface(self.side_panel_open, alternate_screen_capture);
        div().into_any_element()
    }

    #[cfg(feature = "side-panel")]
    fn render_side_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let section = self.side_panel_section;
        let workspace_count = self.project_workspaces.len();
        let host_count = self.ssh_hosts.len();
        let ai_count = self.ai_messages.len();
        let active_transfers = self
            .transfers
            .values()
            .filter(|transfer| {
                matches!(
                    transfer.state,
                    TransferState::Queued
                        | TransferState::Connecting
                        | TransferState::Running
                        | TransferState::Finalizing
                )
            })
            .count();
        let content: AnyElement = match section {
            SidePanelSection::Workspaces => {
                self.render_project_workspace_panel(cx).into_any_element()
            }
            SidePanelSection::Ssh => self.render_ssh_panel(cx).into_any_element(),
            SidePanelSection::Ai => self.render_ai_panel(cx).into_any_element(),
        };
        let panel_width = 320.0;

        div()
            .flex()
            .flex_col()
            .w(px(panel_width))
            .min_w(px(panel_width))
            .max_w(px(panel_width))
            .h_full()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .border_l_1()
            .border_color(Palette::border())
            .bg(Palette::surface_muted())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .py_2()
                    .border_b_1()
                    .border_color(Palette::border())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(side_panel_tab(
                                "side-panel-ssh",
                                side_panel_ssh_icon(section == SidePanelSection::Ssh),
                                "SSH",
                                host_count,
                                section == SidePanelSection::Ssh,
                                cx.listener(|this, _, window, cx| {
                                    this.side_panel_section = SidePanelSection::Ssh;
                                    this.ssh_search_open = false;
                                    this.refresh_ssh_hosts(window, cx);
                                    cx.notify();
                                }),
                            ))
                            .child(side_panel_tab(
                                "side-panel-workspaces",
                                side_panel_workspace_icon(section == SidePanelSection::Workspaces),
                                "Workspaces",
                                workspace_count,
                                section == SidePanelSection::Workspaces,
                                cx.listener(|this, _, window, cx| {
                                    this.side_panel_section = SidePanelSection::Workspaces;
                                    this.project_workspace_search_open = false;
                                    this.refresh_project_workspaces(window, cx);
                                    cx.notify();
                                }),
                            ))
                            .child(side_panel_tab(
                                "side-panel-ai",
                                side_panel_ai_icon(section == SidePanelSection::Ai),
                                "AI",
                                ai_count,
                                section == SidePanelSection::Ai,
                                cx.listener(|this, _, window, cx| {
                                    this.side_panel_section = SidePanelSection::Ai;
                                    this.ai_prompt
                                        .update(cx, |input, cx| input.focus(window, cx));
                                    cx.notify();
                                }),
                            ))
                            .when(active_transfers > 0, |this| {
                                this.child(
                                    div()
                                        .ml_1()
                                        .rounded_full()
                                        .bg(Palette::accent())
                                        .px_2()
                                        .py(px(1.0))
                                        .text_size(px(8.5))
                                        .text_color(Palette::background())
                                        .child(format!("{active_transfers}")),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("close-side-panel")
                            .cursor_pointer()
                            .rounded_md()
                            .px_2()
                            .py_1()
                            .text_color(Palette::muted())
                            .hover(|this| this.bg(Palette::surface_raised()))
                            .child("×")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.side_panel_open = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(content),
            )
    }

    #[cfg(feature = "side-panel")]
    fn render_ai_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let chat_runtime = self.config.ai.selected_chat_runtime();
        let configured = self.config.ai.enabled && chat_runtime.is_some();
        let active = self.ai_active_turn.is_some();
        let mode_label = match self.ai_mode {
            AiMode::Ask => "Ask",
            AiMode::Analyze => "Analyze",
            AiMode::Edit => "Edit",
            AiMode::Agent => "Agent",
        };
        let context = self.current_ai_context(cx);
        let can_include_latest_block = !context.remote;
        let latest_block_included = self.ai_include_latest_block && can_include_latest_block;
        let context_label = if context.remote {
            "Remote metadata only; output remains local unless explicitly included".to_owned()
        } else {
            context.current_directory.as_ref().map_or_else(
                || "No active terminal context".to_owned(),
                |cwd| ellipsize_middle(&cwd.display().to_string(), 42),
            )
        };
        let preset_label = chat_runtime.as_ref().map(|runtime| {
            let name = self
                .config
                .ai
                .chat_provider_id
                .as_deref()
                .and_then(|id| self.config.ai.provider_profile(id))
                .map_or_else(
                    || runtime.provider.label().to_owned(),
                    |profile| profile.name.clone(),
                );
            format!("{name} · {}", runtime.model)
        });
        let messages = self.ai_messages.clone();
        let usage = match (self.ai_input_tokens, self.ai_output_tokens) {
            (Some(input), Some(output)) => Some(format!("{input} in · {output} out")),
            (Some(input), None) => Some(format!("{input} input tokens")),
            (None, Some(output)) => Some(format!("{output} output tokens")),
            (None, None) => None,
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(Palette::border())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(Palette::foreground())
                                            .child("Assistant"),
                                    )
                                    .child(
                                        div()
                                            .id("ai-mode")
                                            .cursor_pointer()
                                            .rounded_md()
                                            .px_2()
                                            .py_1()
                                            .text_size(px(8.5))
                                            .text_color(Palette::accent())
                                            .hover(|this| this.bg(Palette::surface_raised()))
                                            .child(mode_label)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.cycle_ai_mode(cx);
                                            })),
                                    ),
                            )
                            .child(assistant_settings_button(
                                configured,
                                cx.listener(|this, _, _, cx| {
                                    this.settings_section = SettingsSection::Ai;
                                    this.side_panel_open = false;
                                    this.open_settings(cx);
                                    this.scroll_active_tab_into_view();
                                }),
                            )),
                    )
                    .when_some(preset_label, |this, preset_label| {
                        this.child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(8.2))
                                .text_color(Palette::muted())
                                .child(preset_label),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(8.2))
                                    .text_color(Palette::faint())
                                    .child(context_label),
                            )
                            .child(
                                div()
                                    .id("ai-latest-block-context")
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .rounded_md()
                                    .px_2()
                                    .py_1()
                                    .text_size(px(8.0))
                                    .text_color(if latest_block_included {
                                        Palette::accent()
                                    } else {
                                        Palette::faint()
                                    })
                                    .child(if !can_include_latest_block {
                                        "Remote"
                                    } else if latest_block_included {
                                        "Block ✓"
                                    } else {
                                        "Block +"
                                    })
                                    .when(can_include_latest_block, |this| {
                                        this.hover(|this| this.bg(Palette::surface_raised()))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.ai_include_latest_block =
                                                    !this.ai_include_latest_block;
                                                cx.notify();
                                            }))
                                    }),
                            ),
                    ),
            )
            .child(
                div()
                    .id("ai-message-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.ai_scroll)
                    .p_3()
                    .gap_3()
                    .when(messages.is_empty(), |this| {
                        this.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_1()
                                .text_size(px(9.5))
                                .text_color(Palette::muted())
                                .child("Ask about the active terminal context."),
                        )
                    })
                    .children(messages.into_iter().enumerate().map(|(index, message)| {
                        let user = message.role == AiMessageRole::User;
                        let message_body = if message.content.is_empty() {
                            "…".to_owned()
                        } else {
                            message.content
                        };
                        div()
                            .id(("ai-message", index))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .rounded_lg()
                            .border_1()
                            .border_color(if user {
                                rgba_opacity(Palette::accent(), 0.45)
                            } else {
                                Palette::border()
                            })
                            .bg(if user {
                                rgba_opacity(Palette::accent(), 0.09)
                            } else {
                                Palette::background()
                            })
                            .p_3()
                            .child(
                                div()
                                    .text_size(px(8.0))
                                    .text_color(if user {
                                        Palette::accent()
                                    } else {
                                        Palette::muted()
                                    })
                                    .child(if user { "YOU" } else { "NEXUS" }),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .line_height(px(15.0))
                                    .text_color(Palette::foreground())
                                    .child(message_body),
                            )
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .border_t_1()
                    .border_color(Palette::border())
                    .when_some(self.ai_notice.clone(), |this, notice| {
                        this.child(
                            div()
                                .text_size(px(8.5))
                                .text_color(Palette::muted())
                                .child(notice),
                        )
                    })
                    .when_some(usage, |this, usage| {
                        this.child(
                            div()
                                .text_size(px(8.0))
                                .text_color(Palette::faint())
                                .child(usage),
                        )
                    })
                    .child(
                        div()
                            .min_h(px(72.0))
                            .rounded_lg()
                            .border_1()
                            .border_color(Palette::border())
                            .bg(Palette::background())
                            .p_2()
                            .child(Textarea::new(&self.ai_prompt).appearance(false)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(8.0))
                                    .text_color(Palette::faint())
                                    .child("Explicit context only"),
                            )
                            .child(
                                div()
                                    .id("ai-send-stop")
                                    .cursor_pointer()
                                    .rounded_md()
                                    .bg(if active {
                                        Palette::danger()
                                    } else {
                                        Palette::accent()
                                    })
                                    .px_3()
                                    .py_2()
                                    .text_size(px(9.0))
                                    .text_color(Palette::background())
                                    .child(if active { "Stop" } else { "Send" })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if active {
                                            this.cancel_ai_turn(cx);
                                        } else {
                                            this.start_ai_turn(window, cx);
                                        }
                                    })),
                            ),
                    ),
            )
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    #[cfg(feature = "side-panel")]
    fn render_ssh_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        // Traceability: the pencil + green check replace the former "Edit" / "Save changes" labels.
        let saved_host_ids = self
            .ssh_hosts
            .iter()
            .map(|host| host.id)
            .collect::<std::collections::HashSet<_>>();
        self.ssh_host_row_focus
            .retain(|host_id, _| saved_host_ids.contains(host_id));
        let query = self.ssh_filter.read(cx).value().clone();
        let hosts = self
            .ssh_hosts
            .iter()
            .filter(|host| ssh_host_matches_query(host, &query))
            .cloned()
            .collect::<Vec<_>>();
        let remote_entries = self.remote_entries.clone();
        let remote_path = self.remote_browser_path.clone();
        let remote_browser_host = self.remote_browser_host;
        let remote_browser_loading = self.remote_browser_loading;
        let remote_browser_error = self.remote_browser_error.clone();
        let remote_host_title = remote_browser_host.and_then(|host_id| {
            self.ssh_hosts
                .iter()
                .find(|host| host.id == host_id)
                .map(|host| format!("{} · {}", host.label, host.display_address()))
        });
        let remote_can_back = self.remote_history_index.is_some_and(|index| index > 0);
        let remote_can_forward = self
            .remote_history_index
            .is_some_and(|index| index + 1 < self.remote_history.len());
        let mut transfers = self.transfers.values().cloned().collect::<Vec<_>>();
        transfers.sort_by_key(|transfer| transfer_state_rank(transfer.state));
        let transfers_for_files = transfers.clone();

        div()
            .id("ssh-side-panel-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .h_full()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .when(self.ssh_form_open, |this| {
                        this.child(
                            div()
                                .id("cancel-ssh-host-form")
                                .cursor_pointer()
                                .rounded_md()
                                .px_2()
                                .py_1()
                                .text_color(Palette::muted())
                                .hover(|this| this.bg(Palette::surface_raised()))
                                .child("←")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.cancel_ssh_host_form(window, cx);
                                })),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(Palette::foreground())
                                .child(if self.ssh_editing_host.is_some() {
                                    "Edit SSH server"
                                } else {
                                    "New SSH server"
                                }),
                        )
                        .child(
                            div()
                                .id("save-ssh-host")
                                .cursor_pointer()
                                .rounded_md()
                                .px_2()
                                .py_1()
                                .text_color(Palette::success())
                                .hover(|this| this.bg(Palette::surface_raised()))
                                .child("✓")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.save_ssh_host(window, cx);
                                })),
                        )
                    })
                    .when(!self.ssh_form_open && self.remote_browser_path.is_none(), |this| {
                        this.when(self.ssh_search_open, |this| {
                            this.child(
                                div()
                                    .flex_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(Palette::border())
                                    .bg(Palette::background())
                                    .px_2()
                                    .py_1()
                                    .child(Input::new(&self.ssh_filter).appearance(false)),
                            )
                        })
                        .child(
                            div()
                                .ml_auto()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(side_panel_icon_button(
                                    "open-ssh-config-folder",
                                    "⌂",
                                    "Config",
                                    false,
                                    cx.listener(|this, _, _, cx| {
                                        this.open_ssh_configuration_folder(cx);
                                    }),
                                ))
                                .child(side_panel_icon_button(
                                    "toggle-ssh-search",
                                    "⌕",
                                    "Search",
                                    self.ssh_search_open,
                                    cx.listener(|this, _, window, cx| {
                                        this.ssh_search_open = !this.ssh_search_open;
                                        if this.ssh_search_open {
                                            this.ssh_filter
                                                .update(cx, |input, cx| input.focus(window, cx));
                                        } else {
                                            clear_input(&this.ssh_filter, window, cx);
                                        }
                                        cx.notify();
                                    }),
                                ))
                                .child(side_panel_icon_button(
                                    "import-ssh-config",
                                    "↧",
                                    "Import",
                                    false,
                                    cx.listener(|this, _, window, cx| {
                                        this.import_ssh_config(window, cx);
                                    }),
                                )),
                        )
                    }),
            )
            .when(self.ssh_form_open, |this| {
                this.child(
                    div()
                        .mx_3()
                        .mb_3()
                        .rounded_lg()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::background())
                        .p_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(form_input("Label", &self.ssh_label))
                        .child(form_input("Hostname", &self.ssh_hostname))
                        .child(form_input("Port", &self.ssh_port))
                        .child(form_input("Username", &self.ssh_username))
                        .child(form_input("Folder", &self.ssh_folder))
                        .child(form_input("Tags (comma separated)", &self.ssh_tags))
                        .child(
                            div()
                                .id("ssh-platform-cycle")
                                .flex()
                                .items_center()
                                .justify_between()
                                .rounded_md()
                                .border_1()
                                .border_color(Palette::border())
                                .bg(Palette::surface_muted())
                                .px_2()
                                .py_2()
                                .cursor_pointer()
                                .child(
                                    div()
                                        .text_size(px(9.5))
                                        .text_color(Palette::muted())
                                        .child("Operating system"),
                                )
                                .child(
                                    div()
                                        .text_size(px(9.5))
                                        .text_color(Palette::foreground())
                                        .child(ssh_host_platform_editor_label(self.ssh_platform)),
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ssh_platform = next_ssh_host_platform(this.ssh_platform);
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("ssh-favorite-toggle")
                                .flex()
                                .items_center()
                                .justify_between()
                                .rounded_md()
                                .border_1()
                                .border_color(Palette::border())
                                .bg(Palette::surface_muted())
                                .px_2()
                                .py_2()
                                .cursor_pointer()
                                .child(
                                    div()
                                        .text_size(px(9.5))
                                        .text_color(Palette::muted())
                                        .child("Favorite"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(if self.ssh_favorite {
                                            Palette::warning()
                                        } else {
                                            Palette::faint()
                                        })
                                        .child(if self.ssh_favorite { "★" } else { "☆" }),
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ssh_favorite = !this.ssh_favorite;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("ssh-enhanced-integration-toggle")
                                .flex()
                                .items_start()
                                .gap_2()
                                .rounded_md()
                                .border_1()
                                .border_color(if self.ssh_enhanced_integration {
                                    Palette::accent()
                                } else {
                                    Palette::border()
                                })
                                .bg(if self.ssh_enhanced_integration {
                                    rgba_opacity(Palette::accent(), 0.08)
                                } else {
                                    Palette::surface_muted()
                                })
                                .p_2()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ssh_enhanced_integration =
                                        !this.ssh_enhanced_integration;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .w(px(18.0))
                                        .text_color(if self.ssh_enhanced_integration {
                                            Palette::accent()
                                        } else {
                                            Palette::faint()
                                        })
                                        .child(if self.ssh_enhanced_integration { "✓" } else { "○" }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_size(px(10.0))
                                                .text_color(Palette::foreground())
                                                .child("Enhanced Bash blocks"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(9.0))
                                                .text_color(Palette::muted())
                                                .child(
                                                    "Opt-in ephemeral Bash rcfile enables the native bottom composer and command blocks. No remote dotfiles are changed; unsupported hosts fall back to Classic SSH.",
                                                ),
                                        ),
                                ),
                        )
                        .when_some(self.ssh_editing_host, |this, host_id| {
                            let confirming = self.ssh_delete_pending == Some(host_id);
                            this.child(
                                div()
                                    .id("delete-ssh-host")
                                    .mt_2()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(Palette::danger())
                                    .bg(if confirming {
                                        Palette::danger()
                                    } else {
                                        Palette::danger_soft()
                                    })
                                    .px_3()
                                    .py_2()
                                    .cursor_pointer()
                                    .text_size(px(9.5))
                                    .text_color(if confirming {
                                        Palette::background()
                                    } else {
                                        Palette::danger()
                                    })
                                    .child(if confirming {
                                        "Confirm delete host"
                                    } else {
                                        "Delete host"
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.delete_ssh_host(host_id, window, cx);
                                    })),
                            )
                        }),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .flex_shrink_0()
                    .when_some(remote_path, |this, path| {
                        let path_label = ellipsize_middle(&remote_path_display(&path), 42);
                        let parent = path.parent();
                        let drop_destination = path.clone();
                        this.child(
                            div()
                                .mx_3()
                                .mb_3()
                                .rounded_lg()
                                .border_1()
                                .border_color(Palette::border())
                                .bg(Palette::background())
                                .overflow_hidden()
                                // Finder drops are accepted by the whole active SFTP browser,
                                // not only by the narrow hint row. This matches the visible
                                // destination model and avoids missed drops near file rows.
                                .can_drop(|value, _, _| {
                                    value
                                        .downcast_ref::<ExternalPaths>()
                                        .is_some_and(|paths| !paths.paths().is_empty())
                                })
                                .on_drop(cx.listener({
                                    let destination = drop_destination.clone();
                                    move |this, paths: &ExternalPaths, _, cx| {
                                        if this.side_panel_section != SidePanelSection::Ssh {
                                            return;
                                        }
                                        if let Some(host_id) = remote_browser_host {
                                            this.queue_dropped_uploads(
                                                host_id,
                                                destination.clone(),
                                                paths.paths(),
                                                cx,
                                            );
                                        }
                                    }
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .px_3()
                                        .py_2()
                                        .border_b_1()
                                        .border_color(Palette::border())
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .text_color(Palette::foreground())
                                                        .child(
                                                            remote_host_title.unwrap_or_else(|| {
                                                                "Remote server".to_owned()
                                                            }),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .mt_1()
                                                        .text_size(px(9.0))
                                                        .text_color(Palette::faint())
                                                        .child("SFTP browser"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("close-remote-browser")
                                                .cursor_pointer()
                                                .rounded_md()
                                                .px_2()
                                                .py_1()
                                                .text_size(px(10.0))
                                                .border_1()
                                                .border_color(Palette::accent_soft())
                                                .bg(Palette::surface())
                                                .text_color(Palette::accent())
                                                .hover(|this| this.bg(Palette::accent_soft()))
                                                .child("← Hosts")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.remote_browser_host = None;
                                                    this.remote_browser_path = None;
                                                    this.remote_entries.clear();
                                                    this.remote_history.clear();
                                                    this.remote_history_index = None;
                                                    this.remote_browser_loading = false;
                                                    this.remote_browser_error = None;
                                                    this.ssh_search_open = false;
                                                    clear_input(&this.ssh_filter, window, cx);
                                                    cx.notify();
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_2()
                                        .py_2()
                                        .border_b_1()
                                        .border_color(Palette::border())
                                        .child(remote_nav_button(
                                            "remote-back",
                                            "‹",
                                            remote_can_back,
                                            cx.listener(|this, _, window, cx| {
                                                this.browse_remote_back(window, cx);
                                            }),
                                        ))
                                        .child(remote_nav_button(
                                            "remote-forward",
                                            "›",
                                            remote_can_forward,
                                            cx.listener(|this, _, window, cx| {
                                                this.browse_remote_forward(window, cx);
                                            }),
                                        ))
                                        .child(remote_nav_button(
                                            "remote-up",
                                            "↑",
                                            parent.is_some(),
                                            cx.listener(move |this, _, window, cx| {
                                                if let (Some(host_id), Some(parent)) =
                                                    (remote_browser_host, parent.clone())
                                                {
                                                    this.browse_remote_path(
                                                        host_id, parent, window, cx,
                                                    );
                                                }
                                            }),
                                        ))
                                        .child(remote_nav_button(
                                            "remote-refresh",
                                            "↻",
                                            !remote_browser_loading,
                                            cx.listener(|this, _, window, cx| {
                                                this.refresh_remote_browser(window, cx);
                                            }),
                                        ))
                                        .child(
                                            div()
                                                .ml_1()
                                                .flex_1()
                                                .min_w_0()
                                                .rounded_md()
                                                .border_1()
                                                .border_color(Palette::border())
                                                .bg(Palette::surface_muted())
                                                .px_2()
                                                .py_1()
                                                .text_size(px(9.5))
                                                .text_color(Palette::muted())
                                                .child(path_label),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("sftp-file-drop-target")
                                        .mx_2()
                                        .my_2()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(Palette::border())
                                        .bg(Palette::surface_muted())
                                        .px_3()
                                        .py_2()
                                        .text_size(px(9.2))
                                        .text_color(Palette::muted())
                                        .child(format!(
                                            "Drop files here to upload into {}",
                                            remote_path_display(&drop_destination)
                                        ))
                                        .can_drop(|value, _, _| {
                                            value
                                                .downcast_ref::<ExternalPaths>()
                                                .is_some_and(|paths| !paths.paths().is_empty())
                                        })
                                        .on_drop(cx.listener({
                                            let destination = drop_destination.clone();
                                            move |this, paths: &ExternalPaths, _, cx| {
                                                if this.side_panel_section
                                                    != SidePanelSection::Ssh
                                                {
                                                    return;
                                                }
                                                if let Some(host_id) = remote_browser_host {
                                                    this.queue_dropped_uploads(
                                                        host_id,
                                                        destination.clone(),
                                                        paths.paths(),
                                                        cx,
                                                    );
                                                }
                                            }
                                        })),
                                )
                                .when(remote_browser_loading, |this| {
                                    this.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .px_3()
                                            .py_3()
                                            .text_size(px(10.0))
                                            .text_color(Palette::accent())
                                            .child(Spinner::new())
                                            .child("Reading remote directory…"),
                                    )
                                })
                                .when_some(remote_browser_error, |this, error| {
                                    this.child(
                                        div()
                                            .mx_2()
                                            .my_2()
                                            .rounded_md()
                                            .bg(Palette::surface_muted())
                                            .border_1()
                                            .border_color(Palette::danger())
                                            .px_2()
                                            .py_2()
                                            .text_size(px(9.5))
                                            .text_color(Palette::danger())
                                            .child(error),
                                    )
                                })
                                .when(!remote_browser_loading && remote_entries.is_empty(), |this| {
                                    this.child(
                                        div()
                                            .px_3()
                                            .py_4()
                                            .text_size(px(10.0))
                                            .text_color(Palette::faint())
                                            .child("This directory is empty"),
                                    )
                                })
                                .children(
                                    remote_entries.into_iter().enumerate().map(
                                        |(index, entry)| {
                                            let kind = entry.kind;
                                            let operable = entry.operable;
                                            let browse_path = entry.path.clone();
                                            let download_path = entry.path.clone();
                                            let edit_path = entry.path.clone();
                                            let download_name = entry.name.clone();
                                            let display_name = entry.name.clone();
                                            let size = entry.metadata.size.map(format_bytes);
                                            let file_transfer_state = remote_browser_host.and_then(|host_id| {
                                                transfers_for_files
                                                    .iter()
                                                    .find(|transfer| {
                                                        transfer.host_id == host_id
                                                            && transfer.direction
                                                                == TransferDirection::Download
                                                            && transfer.remote_path == entry.path
                                                    })
                                                    .map(|transfer| transfer.state)
                                            });
                                            let file_transfer_active = file_transfer_state
                                                .is_some_and(transfer_state_is_active);
                                            let icon = match kind {
                                                nexus_ssh::RemoteFileKind::Directory => "DIR",
                                                nexus_ssh::RemoteFileKind::Symlink => "LINK",
                                                nexus_ssh::RemoteFileKind::File => "FILE",
                                                nexus_ssh::RemoteFileKind::Other => "?",
                                            };

                                            div()
                                                .id(("remote-entry", index))
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap_2()
                                                .px_2()
                                                .py_2()
                                                .border_b_1()
                                                .border_color(Palette::border())
                                                .hover(|this| this.bg(Palette::surface()))
                                                .child(
                                                    div()
                                                        .id(("remote-entry-name", index))
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .min_w_0()
                                                        .when(
                                                            operable
                                                                && kind
                                                                    == nexus_ssh::RemoteFileKind::Directory,
                                                            gpui::Styled::cursor_pointer,
                                                        )
                                                        .text_size(px(10.5))
                                                        .text_color(if operable {
                                                            Palette::foreground()
                                                        } else {
                                                            Palette::faint()
                                                        })
                                                        .child(remote_file_kind_badge(icon, kind))
                                                        .child(display_name)
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                if !operable {
                                                                    this.settings_notice = Some(
                                                                        "This remote filename is not a safe UTF-8 path component; it is read-only to avoid addressing the wrong remote object."
                                                                            .to_owned(),
                                                                    );
                                                                    cx.notify();
                                                                    return;
                                                                }
                                                                if kind
                                                                    == nexus_ssh::RemoteFileKind::Directory
                                                                    && let Some(host_id) =
                                                                        remote_browser_host
                                                                    {
                                                                        this.browse_remote_path(
                                                                            host_id,
                                                                            browse_path.clone(),
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    }
                                                            },
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .when_some(size, |this, size| {
                                                            this.child(
                                                                div()
                                                                    .text_size(px(8.5))
                                                                    .text_color(Palette::faint())
                                                                    .child(size),
                                                            )
                                                        })
                                                        .when(file_transfer_active, |this| {
                                                            this.child(
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap_1()
                                                                    .text_size(px(8.5))
                                                                    .text_color(Palette::accent())
                                                                    .child(Spinner::new())
                                                                    .child(file_transfer_state
                                                                        .map_or("working", transfer_state_label)),
                                                            )
                                                        })
                                                        .when(
                                                            operable
                                                                && !file_transfer_active
                                                                && kind
                                                                    == nexus_ssh::RemoteFileKind::File,
                                                            |this| {
                                                                this.child(
                                                                    div()
                                                                        .id(("edit-remote-entry", index))
                                                                        .cursor_pointer()
                                                                        .rounded_md()
                                                                        .px_2()
                                                                        .py_1()
                                                                        .text_size(px(10.0))
                                                                        .text_color(Palette::accent())
                                                                        .hover(|this| {
                                                                            this.bg(
                                                                                Palette::surface_raised(),
                                                                            )
                                                                        })
                                                                        .child("Edit")
                                                                        .on_click(cx.listener(
                                                                            move |this, _, _, cx| {
                                                                                if let Some(host_id) =
                                                                                    remote_browser_host
                                                                                {
                                                                                    this.edit_remote_file(
                                                                                        host_id,
                                                                                        edit_path.clone(),
                                                                                        cx,
                                                                                    );
                                                                                }
                                                                            },
                                                                        )),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .id((
                                                                            "download-remote-entry",
                                                                            index,
                                                                        ))
                                                                        .cursor_pointer()
                                                                        .rounded_md()
                                                                        .px_2()
                                                                        .py_1()
                                                                        .text_size(px(10.0))
                                                                        .text_color(if file_transfer_state
                                                                            == Some(TransferState::Completed)
                                                                        {
                                                                            Palette::success()
                                                                        } else {
                                                                            Palette::accent()
                                                                        })
                                                                        .hover(|this| {
                                                                            this.bg(
                                                                                Palette::surface_raised(),
                                                                            )
                                                                        })
                                                                        .child(if file_transfer_state
                                                                            == Some(TransferState::Completed)
                                                                        {
                                                                            "✓ Saved"
                                                                        } else {
                                                                            "↓ Save"
                                                                        })
                                                                        .on_click(cx.listener(
                                                                            move |this, _, _, cx| {
                                                                                if let Some(host_id) =
                                                                                    remote_browser_host
                                                                                {
                                                                                    this.download_remote_file(
                                                                                        host_id,
                                                                                        download_path
                                                                                            .clone(),
                                                                                        download_name
                                                                                            .clone(),
                                                                                        cx,
                                                                                    );
                                                                                }
                                                                            },
                                                                        )),
                                                                )
                                                            },
                                                        ),
                                                )
                                        },
                                    ),
                                )
                        )
                    })
                    .when(self.remote_browser_path.is_none() && !self.ssh_form_open, |this| {
                        this.children(hosts.into_iter().enumerate().map(|(index, host)| {
                            let host_id = host.id;
                            let edit_host = host.clone();
                            let address = host.display_address();
                            let favorite = host.favorite;
                            let platform = displayed_ssh_host_platform(
                                &host,
                                self.ssh_runtime_platform(host_id, cx),
                            );
                            let platform_color = ssh_host_platform_color(platform);
                            let focus = self
                                .ssh_host_row_focus
                                .entry(host_id)
                                .or_insert_with(|| SshHostRowFocus::new(cx));
                            let (open_focus, favorite_focus, edit_focus) =
                                (focus.open.clone(), focus.favorite.clone(), focus.edit.clone());
                            let key_edit_host = edit_host.clone();
                            let broker_status = self
                                .ssh_status
                                .get(&host_id)
                                .copied()
                                .unwrap_or(ConnectionStatus::Offline);
                            let connecting = self.ssh_connecting == Some(host_id)
                                || matches!(
                                    broker_status,
                                    ConnectionStatus::Resolving
                                        | ConnectionStatus::TrustRequired
                                        | ConnectionStatus::Authenticating
                                        | ConnectionStatus::Reconnecting
                                        | ConnectionStatus::Closing
                                );
                            let presence = self.ssh_tab_presence(host_id, cx);
                            let failed = matches!(
                                broker_status,
                                ConnectionStatus::Failed | ConnectionStatus::Degraded
                            );
                            let connected = presence.has_live_session()
                                && broker_status == ConnectionStatus::Connected;
                            let status_color = if connected {
                                Palette::success()
                            } else if failed {
                                Palette::danger()
                            } else if connecting {
                                Palette::accent()
                            } else {
                                Palette::faint()
                            };
                            let progress_width = match broker_status {
                                ConnectionStatus::Resolving => Some(64.0),
                                ConnectionStatus::TrustRequired => Some(118.0),
                                ConnectionStatus::Authenticating => Some(184.0),
                                ConnectionStatus::Reconnecting => Some(228.0),
                                ConnectionStatus::Connected => Some(320.0),
                                ConnectionStatus::Closing => Some(260.0),
                                ConnectionStatus::Offline
                                | ConnectionStatus::Degraded
                                | ConnectionStatus::Failed => None,
                            };
                            div()
                                .id(("ssh-host", index))
                                .relative()
                                .flex()
                                .items_center()
                                .gap_2()
                                .w_full()
                                .min_h(px(52.0))
                                .mx_2()
                                .mb_1()
                                .rounded_lg()
                                .border_1()
                                .border_color(Palette::border())
                                .bg(Palette::surface_muted())
                                .px_2()
                                .py_2()
                                .cursor_pointer()
                                .track_focus(&open_focus)
                                .tab_index(0)
                                .focus(|this| {
                                    this.border_color(rgba_opacity(Palette::accent(), 0.65))
                                        .bg(Palette::surface_raised())
                                })
                                .hover(|this| {
                                    this.bg(Palette::surface_raised()).border_color(
                                        rgba_opacity(Palette::accent(), 0.45),
                                    )
                                })
                                .on_key_down(cx.listener(
                                    move |this, event: &KeyDownEvent, window, cx| {
                                        if is_activation_key(event) {
                                            cx.stop_propagation();
                                            if presence.has_live_session() {
                                                let _ = this.open_existing_ssh_tab(
                                                    host_id, window, cx,
                                                );
                                            } else {
                                                this.connect_new_ssh_session(host_id, window, cx);
                                            }
                                        }
                                    },
                                ))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if presence.has_live_session() {
                                        let _ = this.open_existing_ssh_tab(host_id, window, cx);
                                    } else {
                                        this.connect_new_ssh_session(host_id, window, cx);
                                    }
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .size(px(26.0))
                                        .flex_shrink_0()
                                        .rounded_md()
                                        .bg(platform_color)
                                        .text_size(px(12.0))
                                        .text_color(Palette::foreground())
                                        .child(ssh_host_platform_icon(platform)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .size(px(6.0))
                                                        .flex_shrink_0()
                                                        .rounded_full()
                                                        .bg(status_color),
                                                )
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .text_size(px(10.5))
                                                        .text_color(Palette::foreground())
                                                        .child(host.label.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .mt(px(2.0))
                                                .text_size(px(8.5))
                                                .text_color(Palette::muted())
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .child(address),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .flex_shrink_0()
                                        .child(
                                            div()
                                                .id(("favorite-ssh-host", index))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .size(px(24.0))
                                                .rounded_md()
                                                .cursor_pointer()
                                                .track_focus(&favorite_focus)
                                                .tab_index(0)
                                                .focus(|this| this.bg(Palette::surface()))
                                                .text_size(px(12.0))
                                                .text_color(if favorite {
                                                    Palette::warning()
                                                } else {
                                                    Palette::faint()
                                                })
                                                .hover(|this| this.bg(Palette::surface()))
                                                .child(if favorite { "★" } else { "☆" })
                                                .on_key_down(cx.listener(
                                                    move |this, event: &KeyDownEvent, window, cx| {
                                                        if is_activation_key(event) {
                                                            cx.stop_propagation();
                                                            this.toggle_ssh_host_favorite(
                                                                host_id, window, cx,
                                                            );
                                                        }
                                                    },
                                                ))
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        cx.stop_propagation();
                                                        this.toggle_ssh_host_favorite(
                                                            host_id, window, cx,
                                                        );
                                                    },
                                                )),
                                        )
                                        .child(
                                            div()
                                                .id(("edit-ssh-host", index))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .size(px(24.0))
                                                .rounded_md()
                                                .cursor_pointer()
                                                .track_focus(&edit_focus)
                                                .tab_index(0)
                                                .focus(|this| this.bg(Palette::surface()))
                                                .text_size(px(11.0))
                                                .text_color(Palette::muted())
                                                .hover(|this| {
                                                    this.bg(Palette::surface())
                                                        .text_color(Palette::foreground())
                                                })
                                                .child("✎")
                                                .on_key_down(cx.listener(
                                                    move |this, event: &KeyDownEvent, window, cx| {
                                                        if is_activation_key(event) {
                                                            cx.stop_propagation();
                                                            this.begin_edit_ssh_host(
                                                                key_edit_host.clone(),
                                                                window,
                                                                cx,
                                                            );
                                                        }
                                                    },
                                                ))
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        cx.stop_propagation();
                                                        this.begin_edit_ssh_host(
                                                            edit_host.clone(),
                                                            window,
                                                            cx,
                                                        );
                                                    },
                                                )),
                                        ),
                                )
                                .when_some(progress_width, |this, width| {
                                    this.child(
                                        div()
                                            .absolute()
                                            .bottom_0()
                                            .left_0()
                                            .h(px(2.0))
                                            .w(gpui::relative((width as f32 / 320.0).clamp(0.05, 1.0)))
                                            .bg(status_color),
                                    )
                                })
                        }))
                    })
            )
            .when(self.remote_browser_path.is_none() && !self.ssh_form_open, |this| {
                this.child(
                    div()
                        .id("add-ssh-server")
                        .mx_3()
                        .mb_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::surface())
                        .px_3()
                        .py_3()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_size(px(10.0))
                        .text_color(Palette::accent())
                        .hover(|this| this.bg(Palette::surface_raised()))
                        .child("+ SSH Server")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.begin_new_ssh_host(window, cx);
                        })),
                )
            })
            .when(!transfers.is_empty(), |this| {
                this.child(
                    div()
                        .border_t_1()
                        .border_color(Palette::border())
                        .px_3()
                        .py_2()
                        .child(
                            div()
                                .mb_2()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(Palette::muted())
                                        .child("Transfers"),
                                )
                                .child(
                                    div()
                                        .text_size(px(9.0))
                                        .text_color(Palette::faint())
                                        .child("SFTP queue"),
                                ),
                        )
                        .children(transfers.into_iter().take(6).enumerate().map(
                            |(index, transfer)| {
                                let state = transfer.state;
                                let active = transfer_state_is_active(state);
                                let name = transfer_display_name(&transfer);
                                let progress = transfer_progress_fraction(&transfer);
                                let progress_width = px((270.0 * progress) as f32);
                                let amount = transfer.bytes_total.map_or_else(
                                    || format_bytes(transfer.bytes_done),
                                    |total| {
                                        format!(
                                            "{} / {}",
                                            format_bytes(transfer.bytes_done),
                                            format_bytes(total)
                                        )
                                    },
                                );
                                let speed = if transfer.bytes_per_second > 0.0 {
                                    format!(" · {}/s", format_bytes(transfer.bytes_per_second as u64))
                                } else {
                                    String::new()
                                };
                                let eta = transfer
                                    .eta
                                    .map(|eta| format!(" · {}s left", eta.as_secs()))
                                    .unwrap_or_default();
                                let error = transfer.error.clone();
                                let transfer_id = transfer.id;
                                let retry = transfer.clone();
                                div()
                                    .id(("transfer-row", index))
                                    .mb_2()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(Palette::border())
                                    .bg(Palette::background())
                                    .p_2()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .size(px(20.0))
                                                            .rounded_full()
                                                            .bg(Palette::surface_raised())
                                                            .when(active, |this| {
                                                                this.child(Spinner::new())
                                                            })
                                                            .when(!active, |this| {
                                                                this.text_size(px(10.0))
                                                                    .text_color(transfer_state_color(state))
                                                                    .child(transfer_state_icon(state))
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .min_w_0()
                                                            .child(
                                                                div()
                                                                    .text_size(px(9.8))
                                                                    .text_color(Palette::foreground())
                                                                    .child(name),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_size(px(8.6))
                                                                    .text_color(Palette::faint())
                                                                    .child(format!(
                                                                        "{} · {}",
                                                                        transfer_direction_label(
                                                                            transfer.direction
                                                                        ),
                                                                        transfer_state_label(state)
                                                                    )),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .when(active, |this| {
                                                        this.child(
                                                            div()
                                                                .id(("cancel-transfer", index))
                                                                .cursor_pointer()
                                                                .rounded_md()
                                                                .px_2()
                                                                .py_1()
                                                                .text_size(px(9.0))
                                                                .text_color(Palette::warning())
                                                                .hover(|this| {
                                                                    this.bg(Palette::surface_raised())
                                                                })
                                                                .child("Cancel")
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        this.cancel_transfer(
                                                                            transfer_id,
                                                                            cx,
                                                                        );
                                                                    },
                                                                )),
                                                        )
                                                    })
                                                    .when(
                                                        matches!(
                                                            state,
                                                            TransferState::Failed
                                                                | TransferState::Cancelled
                                                        ),
                                                        |this| {
                                                            this.child(
                                                                div()
                                                                    .id(("retry-transfer", index))
                                                                    .cursor_pointer()
                                                                    .rounded_md()
                                                                    .px_2()
                                                                    .py_1()
                                                                    .text_size(px(9.0))
                                                                    .text_color(Palette::accent())
                                                                    .hover(|this| {
                                                                        this.bg(
                                                                            Palette::surface_raised(),
                                                                        )
                                                                    })
                                                                    .child("Retry")
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            this.retry_transfer(
                                                                                retry.clone(),
                                                                                cx,
                                                                            );
                                                                        },
                                                                    )),
                                                            )
                                                        },
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .mt_2()
                                            .h(px(3.0))
                                            .w_full()
                                            .rounded_full()
                                            .bg(Palette::surface_raised())
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(progress_width)
                                                    .rounded_full()
                                                    .bg(transfer_state_color(state)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .mt_1()
                                            .flex()
                                            .justify_between()
                                            .text_size(px(8.5))
                                            .text_color(Palette::faint())
                                            .child(format!("{amount}{speed}{eta}"))
                                            .child(format!("attempt {}", transfer.attempts.max(1))),
                                    )
                                    .when_some(error, |this, error| {
                                        this.child(
                                            div()
                                                .mt_1()
                                                .text_size(px(8.5))
                                                .text_color(Palette::danger())
                                                .child(brief_ssh_detail(&error)),
                                        )
                                    })
                            },
                        )),
                )
            })
    }

    fn render_ssh_auth_prompt(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let prompt = self
            .ssh_auth_prompt
            .clone()
            .expect("prompt checked by caller");
        let secret = prompt.kind.is_secret();
        let pane_label = prompt.connection_id.as_ref().and_then(|connection_id| {
            self.ssh_pane_label_for_connection(&connection_id.to_string(), cx)
        });
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x0000_00aa))
            .child(
                div()
                    .w(px(470.0))
                    .rounded_lg()
                    .border_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_raised())
                    .p_5()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(Palette::foreground())
                            .child(auth_prompt_title(prompt.kind)),
                    )
                    .when_some(pane_label, |this, label| {
                        this.child(
                            div()
                                .mt_1()
                                .text_size(px(10.0))
                                .text_color(Palette::accent())
                                .child(format!("Pane · {label}")),
                        )
                    })
                    .child(
                        div()
                            .mt_2()
                            .text_size(px(10.5))
                            .text_color(Palette::muted())
                            .child(prompt.message),
                    )
                    .when(prompt.kind != AuthPromptKind::HostKeyConfirmation, |this| {
                        this.child(
                            div()
                                .mt_4()
                                .rounded_md()
                                .border_1()
                                .border_color(Palette::border())
                                .bg(Palette::background())
                                .px_3()
                                .py_2()
                                .child(Input::new(&self.ssh_auth_response).appearance(false)),
                        )
                    })
                    .when(secret && prompt.kind == AuthPromptKind::Password, |this| {
                        this.child(
                            div()
                                .id("remember-ssh-password")
                                .mt_3()
                                .cursor_pointer()
                                .text_size(px(10.5))
                                .text_color(Palette::muted())
                                .child(if self.ssh_remember_password {
                                    "☑ Remember in system keychain"
                                } else {
                                    "☐ Remember in system keychain"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ssh_remember_password = !this.ssh_remember_password;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        div()
                            .mt_5()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(dialog_button(
                                "cancel-ssh-auth",
                                "Cancel",
                                false,
                                cx.listener(|this, _, window, cx| {
                                    this.answer_ssh_prompt(false, window, cx);
                                }),
                            ))
                            .child(dialog_button(
                                "confirm-ssh-auth",
                                if prompt.kind == AuthPromptKind::HostKeyConfirmation {
                                    "Trust and connect"
                                } else {
                                    "Continue"
                                },
                                false,
                                cx.listener(|this, _, window, cx| {
                                    this.answer_ssh_prompt(true, window, cx);
                                }),
                            )),
                    ),
            )
    }

    fn render_ssh_connection_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return div()
                .id("empty-ssh-connection-overlay")
                .absolute()
                .inset_0();
        };
        let Some(host_id) = tab.ssh_host_id else {
            return div()
                .id("empty-ssh-connection-overlay")
                .absolute()
                .inset_0();
        };
        let pane_status = tab.active_pane().read(cx).status();
        let connection_status = self
            .ssh_status
            .get(&host_id)
            .copied()
            .unwrap_or(ConnectionStatus::Offline);
        let connecting = self.ssh_connecting == Some(host_id)
            || matches!(
                connection_status,
                ConnectionStatus::Resolving
                    | ConnectionStatus::TrustRequired
                    | ConnectionStatus::Authenticating
                    | ConnectionStatus::Reconnecting
            );
        let disconnected = matches!(
            pane_status,
            SessionStatus::Exited | SessionStatus::Disconnected | SessionStatus::Failed
        );
        if !connecting && !disconnected {
            return div().id("empty-ssh-connection-overlay");
        }
        let host_title = self
            .ssh_hosts
            .iter()
            .find(|host| host.id == host_id)
            .map_or_else(
                || "SSH session".to_owned(),
                |host| format!("{} · {}", host.label, host.display_address()),
            );
        let detail = if disconnected && !connecting {
            "Interactive SSH channel exited. Press any key to reconnect.".to_owned()
        } else {
            self.ssh_status_detail
                .get(&host_id)
                .cloned()
                .unwrap_or_else(|| connection_status_stage(connection_status).to_owned())
        };
        div()
            .id("ssh-connection-overlay")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(Palette::background())
            .child(
                div()
                    .id("ssh-reconnect-card")
                    .w(px(500.0))
                    .rounded_lg()
                    .border_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_muted())
                    .shadow_lg()
                    .p_4()
                    .cursor_pointer()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(34.0))
                                    .rounded_full()
                                    .bg(Palette::accent_soft())
                                    .when(connecting, |this| this.child(Spinner::new()))
                                    .when(!connecting, |this| {
                                        this.text_size(px(17.0))
                                            .text_color(Palette::accent())
                                            .child("↻")
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(Palette::foreground())
                                            .child(if connecting {
                                                "Restoring SSH connection"
                                            } else {
                                                "SSH connection closed"
                                            }),
                                    )
                                    .child(
                                        div()
                                            .mt_1()
                                            .text_size(px(10.0))
                                            .text_color(Palette::muted())
                                            .child(host_title),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .mt_3()
                            .rounded_md()
                            .border_1()
                            .border_color(Palette::border())
                            .bg(Palette::background())
                            .px_3()
                            .py_2()
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(if connecting {
                                        Palette::accent()
                                    } else {
                                        Palette::warning()
                                    })
                                    .child(detail),
                            ),
                    )
                    .child(
                        div()
                            .mt_3()
                            .text_size(px(10.5))
                            .text_color(Palette::faint())
                            .child(if connecting {
                                "Keep this tab open; no command will be replayed automatically."
                            } else {
                                "Press any key or click this panel to reconnect in the same tab."
                            }),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if !connecting {
                            this.reconnect_ssh_tab(this.active_tab, window, cx);
                        }
                    })),
            )
    }

    #[cfg(feature = "mascot")]
    fn mascot_summary(&self, cx: &Context<Self>) -> AppActivitySummary {
        let activity = self.services.ai.activity();
        let ai_activity = match activity.state {
            AiActivityState::Idle | AiActivityState::Completed | AiActivityState::Canceled => {
                AiActivity::Idle
            }
            AiActivityState::Requesting => AiActivity::Requesting,
            AiActivityState::Streaming => AiActivity::Streaming,
            AiActivityState::Failed => AiActivity::Failed,
            AiActivityState::Offline => AiActivity::Offline,
        };
        let active_block_count = self
            .tabs
            .iter()
            .filter(|tab| tab.active_pane().read(cx).mascot_active_job())
            .count();
        let ai_outcome = if activity.changed_at.elapsed() <= Duration::from_secs(3) {
            match activity.state {
                AiActivityState::Completed => Some(ActivityOutcome::Success),
                AiActivityState::Canceled => Some(ActivityOutcome::Warning),
                AiActivityState::Failed => Some(ActivityOutcome::Error),
                _ => None,
            }
        } else {
            None
        };
        let terminal_outcome = self.tabs.get(self.active_tab).and_then(|tab| {
            tab.active_pane()
                .read(cx)
                .recent_exit_failed(Duration::from_secs(3))
                .map(|failed| {
                    if failed {
                        ActivityOutcome::Error
                    } else {
                        ActivityOutcome::Success
                    }
                })
        });
        let recent_outcome = ai_outcome.or(terminal_outcome);
        AppActivitySummary {
            ai_activity,
            active_job_count: active_block_count,
            active_block_count,
            pending_approval_count: 0,
            last_outcome: recent_outcome,
            listening: self.side_panel_open && self.side_panel_section == SidePanelSection::Ai,
            provider_online: !self.config.ai.enabled
                || !matches!(activity.state, AiActivityState::Offline),
        }
    }

    #[cfg(feature = "mascot")]
    fn render_mascot(&self, cx: &Context<Self>) -> impl IntoElement {
        let zoom = self.config.appearance.zoom;
        let state = project_mascot_state(self.mascot_summary(cx));
        let frame = frame_for(
            state,
            self.mascot_tick,
            self.config.appearance.reduced_motion || !self.config.mascot.animation,
        );
        let active = self.side_panel_open && self.side_panel_section == SidePanelSection::Ai;
        let state_color = match state {
            MascotState::Success => Palette::success(),
            MascotState::Warning | MascotState::AwaitingApproval => Palette::warning(),
            MascotState::Error => Palette::danger(),
            MascotState::Thinking | MascotState::Working | MascotState::Listening => {
                Palette::accent()
            }
            MascotState::Idle | MascotState::Offline => Palette::pastel_teal(),
        };
        div()
            .id("nexus-mascot")
            .flex()
            .items_center()
            .justify_center()
            .h(px(32.0 * zoom))
            .w(px(66.0 * zoom))
            .min_w(px(66.0 * zoom))
            .max_w(px(66.0 * zoom))
            .mx_1()
            .px_1()
            .flex_shrink_0()
            .cursor_pointer()
            .rounded_lg()
            .border_1()
            .border_color(rgba_opacity(state_color, if active { 0.8 } else { 0.38 }))
            .bg(if active {
                rgba_opacity(state_color, 0.16)
            } else {
                Palette::surface()
            })
            .hover(|this| this.bg(Palette::surface_raised()).border_color(state_color))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(52.0 * zoom))
                    .min_w(px(52.0 * zoom))
                    .max_w(px(52.0 * zoom))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .font_family("Menlo")
                    .text_size(px(12.5 * zoom))
                    .text_color(state_color)
                    .child(frame.face),
            )
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_ai_panel_action(&OpenAiPanel, window, cx);
            }))
    }

    #[cfg(not(feature = "mascot"))]
    #[allow(clippy::unused_self)]
    fn render_mascot(&self, _: &Context<Self>) -> impl IntoElement {
        div()
    }

    #[allow(clippy::cast_possible_truncation)]
    /// Bottom-right transient alerts, matching the Rex connection-failure toast: rounded card,
    /// danger-tinted title, detail line, optional Retry and a close button.
    fn render_toasts(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let toasts = self.toasts.iter().cloned().collect::<Vec<_>>();
        div()
            .id("nexus-toasts")
            .absolute()
            .right(px(18.0))
            .bottom(px(18.0))
            .w(px(390.0))
            .flex()
            .flex_col()
            .gap_2()
            .children(toasts.into_iter().map(|toast| {
                let color = match toast.level {
                    NotificationLevel::Info => Palette::accent(),
                    NotificationLevel::Success => Palette::success(),
                    NotificationLevel::Warning => Palette::warning(),
                    NotificationLevel::Error => Palette::danger(),
                    NotificationLevel::Progress => Palette::muted(),
                };
                let progress = toast.level == NotificationLevel::Progress;
                let border = if progress {
                    Palette::border()
                } else {
                    rgba_opacity(color, 0.38)
                };
                let title_color = if progress {
                    Palette::foreground()
                } else {
                    color
                };
                let icon = if progress { "↻" } else { "!" };
                let id = toast.id;
                let action = toast.action.clone();
                div()
                    .id(("nexus-toast", usize::try_from(id).unwrap_or(usize::MAX)))
                    .flex()
                    .items_start()
                    .gap_3()
                    .p_3()
                    .rounded_xl()
                    .border_1()
                    .border_color(border)
                    .bg(Palette::surface_raised())
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(22.0))
                            .h(px(22.0))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(rgba_opacity(color, 0.18))
                            .text_color(color)
                            .text_size(px(11.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(icon),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(title_color)
                                    .child(toast.title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(Palette::muted())
                                    .child(toast.detail.clone()),
                            ),
                    )
                    .when_some(action, |this, action| {
                        this.child(
                            div()
                                .id((
                                    "nexus-toast-retry",
                                    usize::try_from(id).unwrap_or(usize::MAX),
                                ))
                                .flex_shrink_0()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .cursor_pointer()
                                .bg(rgba_opacity(color, 0.16))
                                .text_color(color)
                                .text_size(px(10.5))
                                .hover(|this| this.bg(rgba_opacity(color, 0.28)))
                                .child("Retry")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.dismiss_toast(id, cx);
                                        this.run_toast_action(action.clone(), window, cx);
                                    }),
                                ),
                        )
                    })
                    .child(
                        div()
                            .id((
                                "nexus-toast-close",
                                usize::try_from(id).unwrap_or(usize::MAX),
                            ))
                            .flex_shrink_0()
                            .cursor_pointer()
                            .px_1()
                            .rounded_md()
                            .text_color(Palette::faint())
                            .text_size(px(13.0))
                            .hover(|this| {
                                this.bg(Palette::surface())
                                    .text_color(Palette::foreground())
                            })
                            .child("×")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.dismiss_toast(id, cx);
                                }),
                            ),
                    )
            }))
    }

    fn render_notifications(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self
            .notifications
            .iter()
            .take(24)
            .cloned()
            .collect::<Vec<_>>();
        div()
            .id("notification-feed")
            .absolute()
            .top(px(42.0))
            .right(px(52.0))
            .w(px(390.0))
            .max_h(px(520.0))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_lg()
            .border_1()
            .border_color(Palette::border())
            .bg(Palette::surface_raised())
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(Palette::border())
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(Palette::foreground())
                            .child("Notifications"),
                    )
                    .when(!items.is_empty(), |this| {
                        this.child(
                            div()
                                .id("clear-notifications")
                                .cursor_pointer()
                                .rounded_md()
                                .px_2()
                                .py_1()
                                .text_size(px(9.5))
                                .text_color(Palette::muted())
                                .hover(|this| this.bg(Palette::surface()))
                                .child("Clear")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.notifications.clear();
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .max_h(px(474.0))
                    .overflow_y_scrollbar()
                    .when(items.is_empty(), |this| {
                        this.child(
                            div()
                                .px_3()
                                .py_5()
                                .text_size(px(10.5))
                                .text_color(Palette::faint())
                                .child("No notifications yet"),
                        )
                    })
                    .children(items.into_iter().map(|item| {
                        let copy_detail = item.detail.clone();
                        let color = match item.level {
                            NotificationLevel::Info => Palette::accent(),
                            NotificationLevel::Success => Palette::success(),
                            NotificationLevel::Warning => Palette::warning(),
                            NotificationLevel::Error => Palette::danger(),
                            NotificationLevel::Progress => Palette::muted(),
                        };
                        div()
                            .id((
                                "notification",
                                usize::try_from(item.id).unwrap_or(usize::MAX),
                            ))
                            .flex()
                            .cursor_pointer()
                            .items_start()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .border_b_1()
                            .border_color(Palette::border())
                            .bg(if item.unread {
                                rgba_opacity(color, 0.08)
                            } else {
                                Palette::surface_raised()
                            })
                            .child(div().mt_1().size(px(7.0)).rounded_full().bg(color))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(Palette::foreground())
                                            .child(item.title),
                                    )
                                    .child(
                                        div()
                                            .mt_1()
                                            .w_full()
                                            .min_w_0()
                                            .flex()
                                            .flex_wrap()
                                            .text_size(px(9.5))
                                            .text_color(Palette::muted())
                                            .child(item.detail),
                                    ),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    copy_detail.clone(),
                                ));
                                this.push_notification(
                                    "Copied to clipboard",
                                    "Notification detail copied",
                                    NotificationLevel::Info,
                                );
                                cx.notify();
                            }))
                    })),
            )
    }

    #[allow(clippy::cast_precision_loss)]
    fn session_pill_width(&self, zoom: f32) -> f32 {
        let label = self
            .sessions
            .get(self.active_session)
            .map_or("Session", |session| session.label.as_str());
        let characters = label.chars().count().min(22) as f32;
        (characters * 7.2 + 74.0).clamp(122.0, 246.0) * zoom
    }

    /// Rex-style session selector: the leftmost pill in the tab strip. Clicking it opens the
    /// switcher; the activity dot summarises sessions that are not currently visible.
    fn render_session_pill(
        &mut self,
        zoom: f32,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let session = self.active_session_record().clone();
        let label = Self::session_label(&session);
        let width = self.session_pill_width(zoom);
        let active_id = session.id;
        let dot = self
            .sessions
            .iter()
            .filter(|candidate| candidate.id != active_id)
            .find_map(|candidate| self.session_activity_level(candidate.id, cx));
        let dot_color = if dot == Some(false) {
            Palette::danger()
        } else {
            Palette::accent()
        };
        div()
            .id("workspace-session-pill")
            .group("workspace-session-pill")
            .flex()
            .items_center()
            .gap_1p5()
            .h(px(30.0 * zoom))
            .w(px(width))
            .max_w(px(width))
            .my(px(5.0 * zoom))
            .mr(px(6.0 * zoom))
            .px(px(9.0 * zoom))
            .flex_shrink_0()
            .rounded_lg()
            .bg(Palette::surface_muted())
            .cursor_pointer()
            .hover(|this| this.bg(Palette::surface()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    native_window::set_titlebar_window_movable(false);
                    if this.session_switcher.is_some() {
                        this.close_session_switcher(window, cx);
                    } else {
                        this.open_session_switcher(event.position, window, cx);
                    }
                }),
            )
            .child(div().flex_shrink_0().child(tab_kind_icon(
                TabKindIcon::Terminal,
                1,
                zoom * 0.92,
            )))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(12.5 * zoom))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(Palette::foreground())
                    .child(label),
            )
            .when_some(dot, |this, _| {
                this.child(
                    div()
                        .flex_shrink_0()
                        .size(px(6.0 * zoom))
                        .rounded_full()
                        .bg(dot_color),
                )
            })
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(10.0 * zoom))
                    .text_color(Palette::faint())
                    .child("⌄"),
            )
            .into_any_element()
    }

    fn render_top_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let active_tab = self.active_tab;
        let zoom = self.config.appearance.zoom;
        let reduce_motion = self.config.appearance.reduced_motion;
        let visible_tabs = self.visible_tab_indices();
        let tab_ids: Vec<TabId> = visible_tabs
            .iter()
            .map(|index| self.tabs[*index].id)
            .collect();
        let mut tab_motion = false;
        let tab_opacities: HashMap<TabId, f32> = tab_ids
            .iter()
            .copied()
            .map(|tab_id| {
                let spring = self
                    .tab_opacity
                    .entry(tab_id)
                    .or_insert_with(|| SpringValue::new(1.0, focus_config()));
                spring.set_target(1.0, reduce_motion);
                tab_motion |= spring.step(reduce_motion);
                (tab_id, spring.position().clamp(0.0, 1.0))
            })
            .collect();
        let mascot_width = if cfg!(feature = "mascot") && self.config.mascot.enabled {
            74.0 * zoom
        } else {
            0.0
        };
        let traffic_inset = traffic_light_inset(window, zoom);
        let side_button_width = 38.0 * zoom;
        let session_pill_width = px(self.session_pill_width(zoom));
        let fixed_width = traffic_inset
            + f32::from(session_pill_width)
            + (38.0 + 38.0 + 34.0 + 34.0) * zoom
            + mascot_width
            + windows_caption_buttons_width(zoom);
        let available_width = pixels_max(window.viewport_size().width - px(fixed_width), px(0.0));
        let visible_tab_count = visible_tabs.len();
        let tab_width = tab_slot_width(visible_tab_count, available_width, zoom);
        let seed_at_target = !self.tab_widths_seeded;
        let mut tab_widths = HashMap::new();
        for tab_id in &tab_ids {
            let target = f32::from(tab_width);
            let spring = self.tab_widths.entry(*tab_id).or_insert_with(|| {
                let start = if seed_at_target { target } else { 0.0 };
                SpringValue::new(start, split_config())
            });
            spring.set_target(target, reduce_motion);
            tab_motion |= spring.step(reduce_motion);
            tab_widths.insert(*tab_id, spring.position().clamp(0.0, target.max(0.0)));
        }
        // Keep only living widths so a long-lived window does not accumulate springs.
        self.tab_widths
            .retain(|tab_id, _| self.tabs.iter().any(|tab| tab.id == *tab_id));
        self.tab_widths_seeded = true;
        if tab_motion {
            window.request_animation_frame();
        }
        let tab_gutter = if tab_width < px(120.0 * zoom) {
            (24.0 * zoom, 26.0 * zoom)
        } else {
            (52.0 * zoom, 48.0 * zoom)
        };
        let tab_drag_active = self.tab_drag.is_some();
        div()
            .id("workspace-tab-list")
            .relative()
            .flex()
            .items_center()
            .h(px(40.0 * zoom))
            .bg(Palette::background())
            .capture_any_mouse_down(cx.listener(|_, event: &MouseDownEvent, _, _| {
                if event.button == MouseButton::Left {
                    // The top bar is inside the transparent native titlebar on macOS.
                    // Default to UI-owned input; the two explicit blank drag surfaces
                    // below opt back into native window movement for this same press.
                    native_window::set_titlebar_window_movable(false);
                }
            }))
            .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, _, cx| {
                if event.button != MouseButton::Left {
                    return;
                }

                native_window::set_titlebar_window_movable(true);
                if this.tab_drag.take().is_some() {
                    tracing::debug!(
                        target: "nexus::tab_drag",
                        "tab drag state cleared on pointer release"
                    );
                    cx.notify();
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    native_window::set_titlebar_window_movable(true);
                    if this.tab_drag.take().is_some() {
                        tracing::debug!(
                            target: "nexus::tab_drag",
                            "tab drag state cleared after pointer release outside tab bar"
                        );
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .id("window-drag-area")
                    .w(px(traffic_inset))
                    .h_full()
                    .flex_shrink_0()
                    .when(!tab_drag_active, |this| {
                        this.window_control_area(WindowControlArea::Drag)
                    })
                    .on_hover(cx.listener(move |_, hovered: &bool, _, _| {
                        // Arm AppKit before mouse-down so a fresh gesture in this
                        // intentionally blank titlebar region still moves the window.
                        if *hovered && !tab_drag_active {
                            native_window::set_titlebar_window_movable(true);
                        }
                    }))
                    .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, _| {
                        native_window::set_titlebar_window_movable(true);
                    }),
            )
            .child(self.render_session_pill(zoom, window, cx))
            .child(
                div()
                    .id("workspace-tab-scroll")
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .max_w(pixels_max(
                        available_width - px(38.0 * zoom),
                        px(0.0),
                    ))
                    .min_w_0()
                    .h(px(30.0 * zoom))
                    .my(px(5.0 * zoom))
                    .p(px(2.0 * zoom))
                    .rounded_lg()
                    .bg(Palette::surface_muted())
                    .border_1()
                    .border_color(Palette::border())
                    .overflow_hidden()
                    .on_drag_move::<TabDragPayload>(cx.listener(
                        move |this, event: &DragMoveEvent<TabDragPayload>, _, cx| {
                            let (dragged_tab_id, dragged_width) = {
                                let dragged = event.drag(cx);
                                (dragged.tab_id, dragged.width)
                            };
                            let Some(current_index) =
                                this.tabs.iter().position(|tab| tab.id == dragged_tab_id)
                            else {
                                this.tab_drag = None;
                                cx.notify();
                                return;
                            };

                            if this.tab_drag.is_none() {
                                this.tab_drag = Some(TabDragState {
                                    tab_id: dragged_tab_id,
                                    origin_index: current_index,
                                    target_index: current_index,
                                });
                                tracing::debug!(
                                    target: "nexus::tab_drag",
                                    tab_id = %dragged_tab_id,
                                    origin_index = current_index,
                                    tab_width = ?dragged_width,
                                    "tab drag entered strip-reorder mode; source slot is now a placeholder"
                                );
                                cx.notify();
                            }

                            let visible = this.visible_tab_indices();
                            if visible.len() < 2 {
                                return;
                            }

                            let pointer_x = event.event.position.x;
                            let strip_left = event.bounds.origin.x;
                            let mut terminal_right = strip_left;
                            for _ in 0..visible.len() {
                                terminal_right += tab_width;
                            }

                            // Clamp to the first/last terminal-tab slot so dragging slightly past
                            // the strip edge still gives the familiar browser-style end insertion.
                            let target_visible = if pointer_x < strip_left {
                                0
                            } else if pointer_x >= terminal_right {
                                visible.len().saturating_sub(1)
                            } else {
                                let mut target_visible = 0usize;
                                let mut boundary = strip_left + tab_width;
                                while target_visible + 1 < visible.len()
                                    && pointer_x >= boundary
                                {
                                    target_visible += 1;
                                    boundary += tab_width;
                                }
                                target_visible
                            };
                            let target_index = visible[target_visible];

                            let from = this.tabs.iter().position(|tab| tab.id == dragged_tab_id);
                            if this.move_tab_to_index(dragged_tab_id, target_index) {
                                if let Some(state) = this.tab_drag.as_mut() {
                                    state.target_index = target_index;
                                }
                                tracing::debug!(
                                    target: "nexus::tab_drag",
                                    tab_id = %dragged_tab_id,
                                    from_index = ?from,
                                    to_index = target_index,
                                    "tab placeholder moved; neighboring tabs reflowed around it"
                                );
                                if let Some(index) =
                                    this.tabs.iter().position(|tab| tab.id == dragged_tab_id)
                                {
                                    this.scroll_tab_into_view(index);
                                }
                                cx.notify();
                            }
                        },
                    ))
                    .on_drop::<TabDragPayload>(cx.listener(
                        |this, dragged: &TabDragPayload, _, cx| {
                            native_window::set_titlebar_window_movable(true);
                            let final_index = this
                                .tabs
                                .iter()
                                .position(|tab| tab.id == dragged.tab_id);
                            let drag_state = this.tab_drag.take();
                            tracing::info!(
                                target: "nexus::tab_drag",
                                tab_id = %dragged.tab_id,
                                origin_index = ?drag_state.map(|state| state.origin_index),
                                target_index = ?drag_state.map(|state| state.target_index),
                                final_index = ?final_index,
                                "tab drag completed in the tab strip"
                            );
                            cx.notify();
                        },
                    ))
                    .children({
                        let mut tab_slots: Vec<AnyElement> = Vec::new();
                        let session_id = self.active_session_id();
                        for index in self.visible_tab_indices() {
                            let tab = &self.tabs[index];
                            for ghost in self.closing_tabs.iter().filter(|ghost| {
                                ghost.index == index && ghost.session_id == session_id
                            }) {
                                tab_slots.push(closing_tab_slot(ghost, zoom));
                            }
                            tab_slots.push({
                        let selected =
                            self.screen == WorkspaceScreen::Terminal && index == active_tab;
                        let pane = tab.active_pane().read(cx);
                        let running_command = pane.active_command_name();
                        let command_running = running_command.is_some();
                        // The label always names the tab after its focused pane: a split moves
                        // focus between panes without changing the tab, so a cached title would
                        // keep naming the pane that happened to be active when the tab opened.
                        let title_source = focused_pane_tab_title(
                            running_command,
                            tab.ssh_host_id.is_some(),
                            tab.ssh_host_id.and_then(|host_id| {
                                tab.ssh_title.clone().or_else(|| {
                                    self.ssh_hosts
                                        .iter()
                                        .find(|host| host.id == host_id)
                                        .map(ssh_host_tab_title)
                                })
                            }),
                            pane.tab_directory_name(),
                        );
                        // Ellipsize against the settled slot width, never the spring position.
                        // Recomputing the label from the animated width changed the string and
                        // re-shaped its text runs on every frame of an open/close; the pill
                        // clips red at its own overflow edge while it moves, and the label is
                        // already correct when the strip settles. This keeps the text layout
                        // stable (and cacheable) during motion.
                        let title = ellipsize_tab_title(
                            &title_source,
                            tab_width,
                            11.0 * zoom,
                            tab_gutter.0 + tab_gutter.1,
                        );
                        let animated_width = px(tab_widths
                            .get(&tab.id)
                            .copied()
                            .unwrap_or(f32::from(tab_width)));
                        let tooltip_cwd = pane.current_cwd().display().to_string();
                        let tooltip_command = pane.active_command_line();
                        let status = pane.status();
                        let dormant = pane.is_dormant();
                        let draft = pane.has_draft(cx);
                        let background_completion_failed = pane.background_completion_failed();
                        let remote = tab.ssh_host_id.is_some();
                        let icon_kind = if remote {
                            TabKindIcon::Ssh
                        } else if tab.project_workspace_id.is_some() {
                            TabKindIcon::Project
                        } else {
                            TabKindIcon::Terminal
                        };
                        let leaf_count = tab.group.leaf_count();
                        let connection_status = tab
                            .ssh_host_id
                            .and_then(|host_id| self.ssh_status.get(&host_id).copied())
                            .unwrap_or(ConnectionStatus::Offline);
                        let connection_busy = !dormant
                            && (status == SessionStatus::Starting
                                || tab.ssh_host_id.is_some_and(|host_id| {
                                    self.ssh_connecting == Some(host_id)
                                        || matches!(
                                            connection_status,
                                            ConnectionStatus::Resolving
                                                | ConnectionStatus::TrustRequired
                                                | ConnectionStatus::Authenticating
                                                | ConnectionStatus::Reconnecting
                                        )
                                }));
                        let tab_group: SharedString = format!("tab-hover-{index}").into();
                        let tab_color = tab.color;
                        let tab_id = tab.id;
                        let dragging_source = self
                            .tab_drag
                            .is_some_and(|state| state.tab_id == tab_id);

                        div()
                            .id(SharedString::from(tab.id.to_string()))
                            .group(tab_group.clone())
                            .relative()
                            .flex()
                            .items_center()
                            .w(animated_width)
                            .max_w(px(244.0 * zoom))
                            .h_full()
                            .min_h(px(0.0))
                            .flex_shrink_0()
                            // The strip no longer uses `gap`: each child owns its trailing gap so a
                            // closing ghost can fade that gap to zero in step with its width.
                            .mr(px(2.0 * zoom))
                            .overflow_hidden()
                            .rounded_md()
                            .cursor_pointer()
                            .text_size(px(11.0 * zoom))
                            .text_color(if selected {
                                Palette::foreground()
                            } else {
                                Palette::muted()
                            })
                            .when(selected, |this| {
                                this.bg(Palette::surface())
                                    .border_1()
                                    .border_color(rgba_opacity(Palette::foreground(), 0.10))
                            })
                            .opacity(*tab_opacities.get(&tab.id).unwrap_or(&1.0))
                            .when(dragging_source, |this| this.opacity(0.0))
                            .hover(|this| this.bg(rgba_opacity(Palette::foreground(), 0.06)))
                            .on_hover(cx.listener(|_, hovered: &bool, _, _| {
                                if *hovered {
                                    // Pre-arm UI ownership before AppKit sees mouseDown.
                                    // mouseDown capture below repeats this defensively, but
                                    // hover is what closes the native-titlebar timing window.
                                    native_window::set_titlebar_window_movable(false);
                                }
                            }))
                            .tooltip({
                                let cwd = tooltip_cwd.clone();
                                let command = tooltip_command.clone();
                                move |window, cx| {
                                    let cwd = cwd.clone();
                                    let command = command.clone();
                                    gpui_component::tooltip::Tooltip::element(move |_, _| {
                                        tab_tooltip_content(cwd.clone(), command.clone(), remote)
                                    })
                                    .build(window, cx)
                                }
                            })
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.tab_menu = Some(TabMenuState {
                                        tab_id,
                                        anchor: event.position,
                                        color_submenu_open: false,
                                    });
                                    cx.notify();
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    // Select on press like native browser tabs. Do not stop
                                    // propagation: GPUI's own on_drag listener needs this gesture.
                                    // The top-bar capture handler has already disabled native
                                    // AppKit window movement for this press.
                                    let Some(index) =
                                        this.tabs.iter().position(|tab| tab.id == tab_id)
                                    else {
                                        return;
                                    };
                                    this.activate_tab_index(index);
                                    this.screen = WorkspaceScreen::Terminal;
                                    this.command_palette_open = false;
                                    this.tab_menu = None;
                                    this.scroll_tab_into_view(index);
                                    this.activate_persisted_tab(index, window, cx);
                                    this.focus_active(window, cx);
                                    cx.notify();
                                }),
                            )
                            .on_drag(
                                TabDragPayload {
                                    tab_id,
                                    title: title.clone(),
                                    color: tab_color,
                                    width: tab_width,
                                },
                                |dragged, cursor_offset, _, cx| {
                                    tracing::debug!(
                                        target: "nexus::tab_drag",
                                        tab_id = %dragged.tab_id,
                                        cursor_offset_x = ?cursor_offset.x,
                                        cursor_offset_y = ?cursor_offset.y,
                                        tab_width = ?dragged.width,
                                        "GPUI native tab drag started with source-relative cursor offset"
                                    );
                                    cx.new(|_| TabDragPreview {
                                        title: dragged.title.clone(),
                                        color: dragged.color,
                                        width: dragged.width,
                                    })
                                },
                            )
                            .child(
                                div()
                                    .id(("select-tab", index))
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    // Narrow tabs keep the title from sliding under the close
                                    // button: the reserved gutters shrink first, then the title
                                    // gets a real, shrinkable box.
                                    .pl(px(tab_gutter.0))
                                    .pr(px(tab_gutter.1))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(title),
                                    ),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(0.0))
                                    .top_0()
                                    .bottom_0()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .w(px(tab_gutter.0))
                                    .px_1()
                                    .when(tab.pinned, |this| this.child("⌖"))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .w(px(16.0 * zoom))
                                            .when(connection_busy, |this| {
                                                this.child(Spinner::new())
                                            })
                                            .when(!connection_busy, |this| {
                                                this.child(tab_kind_icon(
                                                    icon_kind,
                                                    leaf_count,
                                                    zoom,
                                                ))
                                            }),
                                    )
                                    .when(!command_running && !connection_busy, |this| {
                                        this.when_some(
                                            background_completion_failed,
                                            |this, failed| {
                                                this.child(div().size(px(6.0 * zoom)).rounded_full().bg(
                                                    if failed {
                                                        Palette::danger()
                                                    } else {
                                                        Palette::success()
                                                    },
                                                ))
                                            },
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .right_0()
                                    .top_0()
                                    .bottom_0()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_1()
                                    .min_w(px(tab_gutter.1))
                                    .pl(px(2.0 * zoom))
                                    .pr(px(2.0 * zoom))
                                    .when(draft, |this| this.child("✎"))
                                    .child(
                                        div()
                                            .id(("close-tab-button", index))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .size(px(22.0 * zoom))
                                            .rounded_md()
                                            .text_size(px(15.0 * zoom))
                                            .text_color(Palette::faint())
                                            .opacity(if selected { 0.72 } else { 0.0 })
                                            .group_hover(tab_group, |this| {
                                                this.opacity(1.0).text_color(Palette::foreground())
                                            })
                                            .hover(|this| {
                                                this.bg(rgba_opacity(Palette::background(), 0.65))
                                            })
                                            .child("×")
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|_, _, _, cx| {
                                                    // Do not let the press reach the tab's activation
                                                    // handler: closing a background tab must evaluate the
                                                    // guard on the tab the user clicked, not rehydrate it
                                                    // into a fresh shell first.
                                                    cx.stop_propagation();
                                                }),
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.request_close_tab(tab_id, cx);
                                            })),
                                    ),
                            )
                            .when_some(tab_color.strip(), |this, strip| {
                                // Custom colour is a bottom accent, never the pill background.
                                this.child(
                                    div()
                                        .absolute()
                                        .left(px(7.0 * zoom))
                                        .right(px(7.0 * zoom))
                                        .bottom(px(2.0 * zoom))
                                        .h(px(2.0 * zoom))
                                        .rounded_full()
                                        .bg(strip),
                                )
                            })
                            }
                            .into_any_element());
                        }
                        for ghost in self
                            .closing_tabs
                            .iter()
                            .filter(|ghost| ghost.index >= self.tabs.len())
                        {
                            tab_slots.push(closing_tab_slot(ghost, zoom));
                        }
                        tab_slots
                    })
            )
            .child(
                div()
                    .id("new-tab-button")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(30.0 * zoom))
                    .h(px(26.0 * zoom))
                    .mx(px(4.0 * zoom))
                    .flex_shrink_0()
                    .rounded_md()
                    .cursor_pointer()
                    .text_size(px(17.0 * zoom))
                    .text_color(Palette::muted())
                    .hover(|this| {
                        this.bg(Palette::surface_raised())
                            .text_color(Palette::foreground())
                    })
                    .child("+")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.create_tab(
                            this.active_tab.saturating_add(1),
                            false,
                            window,
                            cx,
                        );
                        this.scroll_active_tab_into_view();
                    })),
            )
            .child(
                div()
                    .id("workspace-tab-gap")
                    .flex_1()
                    .min_w(px(24.0 * zoom))
                    .h_full()
                    .when(!tab_drag_active, |this| {
                        this.window_control_area(WindowControlArea::Drag)
                    })
                    .on_hover(cx.listener(move |_, hovered: &bool, _, _| {
                        // Re-enable native movement before a new press in the
                        // intentionally blank gap, never while a tab drag is active.
                        if *hovered && !tab_drag_active {
                            native_window::set_titlebar_window_movable(true);
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            native_window::set_titlebar_window_movable(true);
                            let now = Instant::now();
                            let double_click =
                                this.last_tab_gap_click.is_some_and(|previous| {
                                    now.duration_since(previous)
                                        <= Duration::from_millis(420)
                                });
                            this.last_tab_gap_click =
                                if double_click { None } else { Some(now) };
                            if double_click {
                                cx.stop_propagation();
                                this.create_tab(
                                    this.active_tab.saturating_add(1),
                                    false,
                                    window,
                                    cx,
                                );
                                this.scroll_active_tab_into_view();
                            }
                        }),
                    ),
            )
            .child(
                div()
                    .id("open-hosts-manager")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(side_button_width))
                    .h_full()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .bg(if self.screen == WorkspaceScreen::Hosts {
                        Palette::surface()
                    } else {
                        Palette::background()
                    })
                    .hover(|this| this.bg(Palette::surface_raised()))
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::element(|_, _| "Hosts / SSH")
                            .build(window, cx)
                    })
                    .child(ssh_icon(self.screen == WorkspaceScreen::Hosts))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_hosts_manager(window, cx);
                    })),
            )
            .when(cfg!(feature = "mascot") && self.config.mascot.enabled, |this| {
                this.child(self.render_mascot(cx))
            })
            .child(
                div()
                    .id("open-command-palette")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(42.0 * zoom))
                    .h_full()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_size(px(14.0 * zoom))
                    .text_color(if self.command_palette_open {
                        Palette::accent()
                    } else {
                        Palette::muted()
                    })
                    .hover(|this| {
                        this.bg(Palette::surface_raised())
                            .text_color(Palette::foreground())
                    })
                    .child("⌘")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_command_palette_action(window, cx);
                    })),
            )
            // Windows has no native caption to host system buttons: the app draws them itself,
            // hard right. macOS never renders them (AppKit owns the traffic lights on the left).
            .children(windows_caption_buttons(zoom))
            .into_any_element()
    }

    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    fn render_vertical_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let zoom = self.config.appearance.zoom;
        // AppKit draws the traffic lights over the window; in vertical mode the only place they
        // can live is above the rail, so reserve a top band only while the window is windowed.
        let rail_top_inset = if cfg!(target_os = "macos") && !window.is_fullscreen() {
            28.0 * zoom
        } else {
            6.0 * zoom
        };
        let width = self
            .config
            .appearance
            .vertical_tabs_width
            .clamp(140.0, 360.0);
        let rows = self
            .visible_tab_indices()
            .into_iter()
            .map(|index| {
                let tab = &self.tabs[index];
                let pane = tab.active_pane().read(cx);
                let running_command = pane.active_command_name();
                // Same contract as the horizontal strip: the rail row names the focused pane.
                let title_source = focused_pane_tab_title(
                    running_command,
                    tab.ssh_host_id.is_some(),
                    tab.ssh_host_id.and_then(|host_id| {
                        tab.ssh_title.clone().or_else(|| {
                            self.ssh_hosts
                                .iter()
                                .find(|host| host.id == host_id)
                                .map(ssh_host_tab_title)
                        })
                    }),
                    pane.tab_directory_name(),
                );
                let title =
                    ellipsize_tab_title(&title_source, px((width - 58.0) * zoom), 11.0 * zoom, 0.0);
                let remote = tab.ssh_host_id.is_some();
                let icon_kind = if remote {
                    TabKindIcon::Ssh
                } else if tab.project_workspace_id.is_some() {
                    TabKindIcon::Project
                } else {
                    TabKindIcon::Terminal
                };
                let leaf_count = tab.group.leaf_count();
                (
                    index, tab.id, title, tab.color, tab.pinned, icon_kind, leaf_count,
                )
            })
            .collect::<Vec<_>>();
        let session_pill = self.render_session_pill(zoom, window, cx);
        let mut list = div()
            .id("vertical-tab-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_1()
            .p_2()
            .overflow_y_scrollbar()
            .on_drag_move::<TabDragPayload>(cx.listener(
                move |this, event: &DragMoveEvent<TabDragPayload>, _, cx| {
                    // Same principle as the horizontal strip: the row under the pointer wins.
                    // Row pitch = 28 px row + 4 px gap; the list has 8 px padding.
                    let pitch = 32.0 * zoom;
                    let top = event.bounds.origin.y + px(8.0 * zoom);
                    let offset = f32::from(event.event.position.y - top);
                    let visible = this.visible_tab_indices();
                    let index = vertical_tab_drop_index(offset, pitch, visible.len());
                    let target = visible
                        .get(index)
                        .copied()
                        .unwrap_or_else(|| visible.last().copied().unwrap_or(0));
                    let dragged = event.drag(cx).tab_id;
                    if this.move_tab_to_index(dragged, target) {
                        if let Some(index) = this.tabs.iter().position(|tab| tab.id == dragged) {
                            this.scroll_tab_into_view(index);
                        }
                        cx.notify();
                    }
                },
            ))
            .on_drop::<TabDragPayload>(cx.listener(|this, dragged: &TabDragPayload, _, cx| {
                if let Some(index) = this.tabs.iter().position(|tab| tab.id == dragged.tab_id) {
                    this.scroll_tab_into_view(index);
                }
                cx.notify();
            }))
            .child(session_pill);
        let session_id = self.active_session_id();
        for (index, tab_id, title, color, pinned, icon_kind, leaf_count) in rows {
            for ghost in self
                .closing_tabs
                .iter()
                .filter(|ghost| ghost.index == index && ghost.session_id == session_id)
            {
                list = list.child(closing_tab_row(ghost, zoom));
            }
            let selected = index == self.active_tab && self.screen == WorkspaceScreen::Terminal;
            list = list.child(
                div()
                    .id(SharedString::from(format!("vertical-tab-{tab_id}")))
                    .group(format!("vertical-tab-group-{index}"))
                    .relative()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(28.0 * zoom))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .overflow_hidden()
                    .text_size(px(11.0 * zoom))
                    .text_color(if selected {
                        Palette::foreground()
                    } else {
                        Palette::muted()
                    })
                    .when(selected, |this| {
                        this.bg(Palette::surface())
                            .border_1()
                            .border_color(rgba_opacity(Palette::foreground(), 0.10))
                    })
                    .hover(|this| this.bg(rgba_opacity(Palette::foreground(), 0.06)))
                    .when_some(color.strip(), |this, strip| {
                        this.child(
                            div()
                                .absolute()
                                .left(px(1.0 * zoom))
                                .top(px(5.0 * zoom))
                                .bottom(px(5.0 * zoom))
                                .w(px(2.0 * zoom))
                                .rounded_full()
                                .bg(strip),
                        )
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .child(tab_kind_icon(icon_kind, leaf_count, zoom)),
                    )
                    .when(pinned, |this| this.child("⌖"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title.clone()),
                    )
                    .child(
                        div()
                            .id(("vertical-close-tab", index))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(18.0 * zoom))
                            .rounded_sm()
                            .text_size(px(13.0 * zoom))
                            .text_color(Palette::faint())
                            .opacity(if selected { 0.72 } else { 0.0 })
                            .group_hover(format!("vertical-tab-group-{index}"), |this| {
                                this.opacity(1.0).text_color(Palette::foreground())
                            })
                            .hover(|this| this.bg(Palette::surface_raised()))
                            .child("×")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|_, _, _, cx| {
                                    cx.stop_propagation();
                                }),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.request_close_tab(tab_id, cx);
                            })),
                    )
                    .on_drag(
                        TabDragPayload {
                            tab_id,
                            title: title.clone(),
                            color,
                            width: px(28.0 * zoom),
                        },
                        |dragged, _, _, cx| {
                            cx.new(|_| TabDragPreview {
                                title: dragged.title.clone(),
                                color: dragged.color,
                                width: dragged.width,
                            })
                        },
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.activate_tab_index(index);
                        this.screen = WorkspaceScreen::Terminal;
                        this.command_palette_open = false;
                        this.tab_menu = None;
                        this.activate_persisted_tab(index, window, cx);
                        this.focus_active(window, cx);
                        cx.notify();
                    })),
            );
        }
        for ghost in self
            .closing_tabs
            .iter()
            .filter(|ghost| ghost.index >= self.tabs.len())
        {
            list = list.child(closing_tab_row(ghost, zoom));
        }
        #[cfg(feature = "side-panel")]
        let vertical_session_launcher: AnyElement = div()
            .id("vertical-session-launcher")
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.0 * zoom))
            .rounded_md()
            .cursor_pointer()
            .hover(|this| this.bg(Palette::surface_raised()))
            .tooltip(|window, cx| {
                gpui_component::tooltip::Tooltip::element(|_, _| "Session launcher")
                    .build(window, cx)
            })
            .child(action_icon(
                include_bytes!("../assets/icons/session.svg"),
                14.0 * zoom,
            ))
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_session_launcher_action(&OpenSessionLauncher, window, cx);
            }))
            .into_any_element();
        #[cfg(not(feature = "side-panel"))]
        let vertical_session_launcher: AnyElement = div().into_any_element();
        let divider = div()
            .id("vertical-tabs-resizer")
            .w(px(4.0))
            .h_full()
            .flex_shrink_0()
            .cursor_col_resize()
            .bg(Palette::border())
            .hover(|this| this.bg(Palette::accent()))
            .on_drag(VerticalTabsDragPayload, |_, _, _, cx| {
                cx.new(|_| VerticalTabsDragPreview)
            });
        div()
            .id("vertical-tabs-rail")
            .flex()
            .flex_row()
            .h_full()
            .pt(px(rail_top_inset))
            .w(px(width * zoom))
            .flex_shrink_0()
            .bg(Palette::surface_muted())
            .on_drag_move::<VerticalTabsDragPayload>(cx.listener(
                |this, event: &DragMoveEvent<VerticalTabsDragPayload>, _, cx| {
                    let raw = f32::from(event.event.position.x - event.bounds.origin.x) + 2.0;
                    this.config.appearance.vertical_tabs_width = raw.clamp(140.0, 360.0);
                    cx.notify();
                },
            ))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.save_config(window, cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.save_config(window, cx);
                }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        // The rail header is the first tab row: session launcher, hosts,
                        // action palette and new tab, with no separate title strip above.
                        div()
                            .flex()
                            .items_center()
                            .gap(px(1.0 * zoom))
                            .h(px(34.0 * zoom))
                            .px(px(5.0 * zoom))
                            .border_b_1()
                            .border_color(Palette::border())
                            .child(vertical_session_launcher)
                            .child(
                                div()
                                    .id("vertical-hosts-manager")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(24.0 * zoom))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(|this| this.bg(Palette::surface_raised()))
                                    .tooltip(|window, cx| {
                                        gpui_component::tooltip::Tooltip::element(
                                            |_, _| "Hosts / SSH",
                                        )
                                        .build(window, cx)
                                    })
                                    .child(ssh_icon(self.screen == WorkspaceScreen::Hosts))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_hosts_manager(window, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .id("vertical-command-palette")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(24.0 * zoom))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(|this| this.bg(Palette::surface_raised()))
                                    .tooltip(|window, cx| {
                                        gpui_component::tooltip::Tooltip::element(
                                            |_, _| "Command palette (⌘P)",
                                        )
                                        .build(window, cx)
                                    })
                                    .child(action_icon(
                                        include_bytes!("../assets/icons/palette.svg"),
                                        14.0 * zoom,
                                    ))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_command_palette_action(window, cx);
                                    })),
                            )
                            .child(div().flex_1())
                            .child(
                                div()
                                    .id("vertical-new-tab")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(24.0 * zoom))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .text_size(px(16.0 * zoom))
                                    .text_color(Palette::muted())
                                    .hover(|this| {
                                        this.bg(Palette::surface_raised())
                                            .text_color(Palette::foreground())
                                    })
                                    .child("+")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.create_tab(
                                            this.active_tab.saturating_add(1),
                                            false,
                                            window,
                                            cx,
                                        );
                                    })),
                            ),
                    )
                    .child(list),
            )
            .child(divider)
            .into_any_element()
    }

    fn render_tab_group(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(index) = self.tabs.get(self.active_tab).map(|_| self.active_tab) else {
            return div().into_any_element();
        };
        let (root, focused, maximized, chrome) = {
            let tab = &self.tabs[index];
            (
                tab.group.root().clone(),
                tab.group.focused(),
                tab.maximized,
                true,
            )
        };
        let body = self.render_split_node(&root, focused, maximized, chrome, window, cx);
        if !self.pending_pane_closes.is_empty() {
            window.request_animation_frame();
        }
        div()
            .relative()
            .flex()
            .flex_1()
            .w_full()
            .h_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(body)
            .into_any_element()
    }

    fn render_split_node(
        &mut self,
        node: &SplitNode,
        focused: PaneId,
        maximized: Option<PaneId>,
        chrome: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(maximized) = maximized
            && !split_node_contains(node, maximized)
        {
            return div().flex_1().min_w_0().min_h_0().into_any_element();
        }
        match node {
            SplitNode::Leaf { pane_id, pane } => self.render_pane_card(
                *pane_id,
                pane.clone(),
                *pane_id == focused,
                chrome,
                window,
                cx,
            ),
            SplitNode::Axis {
                id,
                axis,
                children,
                flexes,
            } => {
                let reduce_motion = self.config.appearance.reduced_motion;
                let config = split_config();
                let closing_axis = self
                    .pending_pane_closes
                    .iter()
                    .find(|transition| transition.split_id == *id)
                    .copied();
                let mut moving = false;
                let weights: Vec<f32> = flexes
                    .iter()
                    .enumerate()
                    .map(|(index, flex)| {
                        let spring = self
                            .split_motion
                            .entry((*id, index))
                            .or_insert_with(|| SpringValue::new(*flex, config));
                        spring.set_target(*flex, reduce_motion);
                        moving |= spring.step(reduce_motion);
                        // The closing slot must be allowed to reach a true zero: a 0.001 floor
                        // leaves a ~2 px empty sliver that disappears in one step at removal.
                        let floor =
                            if closing_axis.is_some_and(|transition| transition.index == index) {
                                0.0
                            } else {
                                0.001
                            };
                        spring.position().max(floor)
                    })
                    .collect();
                // Layout gets normalized factors, never the raw spring positions: two springs that
                // sum to `0.99999994` make taffy double-subtract the gaps and leave a 12 px hole at
                // the end of the row (the split-completion flicker at the scrollbar edge).
                let grows = split_grow_factors(&weights);
                if moving {
                    window.request_animation_frame();
                }
                let settle_epsilon = if self.pending_pane_closes.is_empty() {
                    0.004
                } else {
                    0.0005
                };
                if self.split_layout_animating
                    && self
                        .split_motion
                        .values()
                        .all(|spring| spring.near_target(settle_epsilon))
                    && self.pending_pane_closes.iter().all(|transition| {
                        self.pane_close_opacity
                            .get(&transition.pane_id)
                            .is_none_or(|opacity| opacity.near_target(0.01))
                    })
                {
                    // Flush PTY geometry while the divider still has a few pixels to travel.
                    // Flushing exactly on the settled frame made the deferred reflow land after
                    // the motion stopped, which is the visible completion jerk from 148.
                    self.finish_pane_layout_animation(cx);
                }
                let mut container = div()
                    .flex()
                    .flex_1()
                    .w_full()
                    .h_full()
                    .min_w_0()
                    .min_h_0()
                    .when(axis.is_horizontal(), gpui::Styled::flex_row)
                    .when(!axis.is_horizontal(), gpui::Styled::flex_col);
                let close_remaining = closing_axis.map_or(1.0, |transition| {
                    weights.get(transition.index).map_or(0.0, |weight| {
                        (weight / transition.start_flex).clamp(0.0, 1.0)
                    })
                });
                let visible_total = children
                    .iter()
                    .filter(|child| maximized.is_none_or(|pane| split_node_contains(child, pane)))
                    .count();
                let mut visible_children = 0usize;
                for (index, child) in children.iter().enumerate() {
                    if maximized.is_some_and(|pane| !split_node_contains(child, pane)) {
                        continue;
                    }
                    visible_children += 1;
                    let weight = if visible_total == 1 {
                        SPLIT_GROW_TOTAL
                    } else {
                        grows.get(index).copied().unwrap_or(SPLIT_GROW_TOTAL)
                    };
                    if visible_children > 1 {
                        let divider_factor = closing_axis.map_or(1.0, |transition| {
                            closing_divider_factor(index, transition.index, close_remaining)
                        });
                        container = container.child(Self::render_split_divider(
                            *id,
                            index,
                            *axis,
                            divider_factor,
                        ));
                    }
                    container =
                        container.child(
                            div()
                                .flex_grow(weight)
                                .flex_basis(px(0.0))
                                .min_w_0()
                                .min_h_0()
                                .overflow_hidden()
                                .child(self.render_split_node(
                                    child, focused, maximized, chrome, window, cx,
                                )),
                        );
                }
                let axis_id = *id;
                container = container.on_drag_move::<SplitDragPayload>(cx.listener(
                    move |this, event: &DragMoveEvent<SplitDragPayload>, _, cx| {
                        let payload = event.drag(cx).clone();
                        if payload.split_id != axis_id {
                            return;
                        }
                        let pointer = event.event.position;
                        let origin = event.bounds.origin;
                        let size = event.bounds.size;
                        let fraction = if payload.axis.is_horizontal() {
                            if size.width > px(0.0) {
                                (pointer.x - origin.x) / size.width
                            } else {
                                0.5
                            }
                        } else if size.height > px(0.0) {
                            (pointer.y - origin.y) / size.height
                        } else {
                            0.5
                        };
                        let Some(tab) = this.tabs.get_mut(this.active_tab) else {
                            return;
                        };
                        tab.group.resize_from_axis_position(
                            payload.split_id,
                            payload.index,
                            fraction.clamp(0.0, 1.0),
                        );
                        this.split_motion
                            .retain(|(id, _), _| *id != payload.split_id);
                        this.sync_tab_activity(cx);
                        cx.notify();
                    },
                ));
                container.into_any_element()
            }
        }
    }

    fn render_split_divider(
        split_id: SplitId,
        index: usize,
        axis: SplitAxis,
        factor: f32,
    ) -> AnyElement {
        let divider_id = usize::try_from(split_id.0)
            .unwrap_or(usize::MAX / 16)
            .saturating_mul(16)
            .saturating_add(index);
        let factor = factor.clamp(0.0, 1.0);
        let line = 3.0 * factor;
        let span = line + 14.0 * factor;
        let mut divider = div()
            .id(("split-divider", divider_id))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .when(axis.is_horizontal(), |this| {
                this.w(px(span)).h_full().cursor_col_resize()
            })
            .when(!axis.is_horizontal(), |this| {
                this.h(px(span)).w_full().cursor_row_resize()
            });
        let mut line_element = div()
            .id(("split-divider-handle", divider_id))
            .flex_shrink_0()
            .when(axis.is_horizontal(), |this| this.w(px(line)).h_full())
            .when(!axis.is_horizontal(), |this| this.h(px(line)).w_full())
            .bg(Palette::background())
            .hover(|this| this.bg(Palette::accent()))
            .on_drag(
                SplitDragPayload {
                    split_id,
                    index,
                    axis,
                },
                |_, _, _, cx| cx.new(|_| SplitDragPreview),
            );
        if factor <= 0.0 {
            // A zero-width flex item still leaves the two gaps that taffy would otherwise draw
            // around it; make it truly absent so removal is not a jump.
            line_element = line_element.w(px(0.0)).h(px(0.0));
        }
        divider = divider.child(line_element);
        divider.into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_pane_card(
        &mut self,
        pane_id: PaneId,
        pane: Entity<PaneView>,
        active: bool,
        chrome: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let reduce_motion = self.config.appearance.reduced_motion;
        let closing = self
            .pending_pane_closes
            .iter()
            .find(|transition| transition.pane_id == pane_id)
            .copied();
        let target_opacity = if active { 1.0 } else { 0.58 };
        let opacity = self
            .pane_opacity
            .entry(pane_id)
            .or_insert_with(|| SpringValue::new(target_opacity, focus_config()));
        opacity.set_target(target_opacity, reduce_motion);
        let mut moving = opacity.step(reduce_motion);
        let content_opacity = opacity.position().clamp(0.0, 1.0);
        let mut card_opacity = 1.0;
        if closing.is_some() {
            let close = self
                .pane_close_opacity
                .entry(pane_id)
                .or_insert_with(|| SpringValue::new(1.0, close_config()));
            close.set_target(0.0, reduce_motion);
            moving |= close.step(reduce_motion);
            card_opacity = close.position().clamp(0.0, 1.0);
        }
        if moving {
            window.request_animation_frame();
        }
        // The command palette lives outside this pane, so a running TUI must be told to stop
        // re-asserting focus while the palette owns the keyboard.
        let chrome_overlay_open = self.command_palette_open;
        pane.update(cx, |pane, cx| {
            pane.set_chrome_overlay_focus(chrome_overlay_open, cx);
        });
        let zoom = self.config.appearance.zoom;
        let index = self.active_tab;
        let bounds_map = Rc::clone(&self.pane_bounds);
        let hovered = self.hovered_pane == Some(pane_id);
        // The header slot always exists, so revealing the controls on hover never reflows the
        // terminal (a height change here would resize the PTY on every pointer move). The left
        // title is always present and dimmed with the inactive content; the right-side controls
        // stay hidden on an inactive, non-hovered pane and while the card is closing.
        let frozen_size = closing.and_then(|transition| transition.content_size);
        let frozen_width = closing
            .filter(|transition| transition.axis.is_horizontal())
            .and(frozen_size)
            .map(|size| size.width);
        let header = if chrome {
            Some(self.render_pane_header(
                pane_id,
                &pane,
                active,
                (active || hovered) && closing.is_none(),
                if closing.is_some() {
                    1.0
                } else {
                    content_opacity
                },
                frozen_width,
                zoom,
                cx,
            ))
        } else {
            None
        };
        let mut card = div()
            .id((
                "pane-card",
                usize::try_from(pane_id.0).unwrap_or(usize::MAX),
            ))
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .h_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let next = if *hovered {
                    Some(pane_id)
                } else if this.hovered_pane == Some(pane_id) {
                    None
                } else {
                    this.hovered_pane
                };
                if next != this.hovered_pane {
                    this.hovered_pane = next;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.focus_pane_in_tab(index, pane_id, window, cx);
                }),
            );
        if chrome {
            card = card
                .rounded(px(10.0 * zoom))
                .border_1()
                .border_color(if active {
                    Palette::active_border()
                } else {
                    Palette::border()
                })
                .bg(Palette::surface());
        }
        if closing.is_some() {
            // Fade the border, background and header together. Without this, the shrinking card
            // ends as an opaque empty frame on the right/bottom edge after its content is clipped.
            card = card.opacity(card_opacity);
        }
        if let Some(header) = header {
            card = card.child(header);
        }
        // Freeze the terminal at its pre-close size while the card shrinks. The card clips the
        // overflow, so the terminal neither reflows mid-animation nor paints over a neighbour.
        let mut content = div()
            .relative()
            .flex()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .opacity(if closing.is_some() {
                1.0
            } else {
                content_opacity
            });
        if let Some(size) = frozen_size {
            content = content.flex_none().w(size.width).h(size.height);
        } else {
            content = content.flex_1().w_full();
        }
        card.child(
            content.child(pane).child(
                canvas(
                    move |bounds, _, _| {
                        bounds_map.borrow_mut().insert(pane_id, bounds);
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            ),
        )
        .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_pane_header(
        &mut self,
        pane_id: PaneId,
        pane: &Entity<PaneView>,
        active: bool,
        show_controls: bool,
        content_opacity: f32,
        frozen_width: Option<Pixels>,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let remote = self
            .tabs
            .get(self.active_tab)
            .is_some_and(|tab| tab.ssh_host_id.is_some());
        let (
            title,
            cwd,
            cwd_path,
            git_changes,
            running,
            force_classic,
            connection_id,
            restored_context,
        ) = {
            let pane = pane.read(cx);
            (
                pane.active_command_name()
                    .unwrap_or_else(|| pane.tab_directory_name()),
                pane.current_cwd().display().to_string(),
                pane.current_cwd(),
                pane.git_changes_summary(),
                pane.has_running_job(),
                pane.force_classic_mode(),
                match pane.pane_kind() {
                    PaneKind::Ssh { connection_id, .. } => Some(connection_id),
                    PaneKind::LocalShell => None,
                },
                pane.restored_session().cloned(),
            )
        };
        let leaf_status = connection_id
            .as_deref()
            .and_then(|connection_id| self.ssh_connection_status.get(connection_id).copied());
        let (title, _) = tail_tab_title(&title, 28);
        let (cwd, _) = tail_tab_title(&cwd, 40);
        let index = self.active_tab;
        let tab_id = self.tabs.get(index).map(|tab| tab.id);
        // Width cascade. The same thresholds drive active, hovered and inactive headers, so a
        // narrow pane never gains a chip or button on hover and never loses the close button off
        // the right edge. Values are scaled with the interface zoom.
        let pane_width = frozen_width
            .or_else(|| {
                self.pane_bounds
                    .borrow()
                    .get(&pane_id)
                    .map(|bounds| bounds.size.width)
            })
            .map_or(0.0, f32::from);
        let fit = pane_header_fit(pane_width, zoom);
        let show_prompt = fit.prompt;
        let show_path = fit.path;
        let show_git = fit.git;
        let show_status = fit.status;
        let show_restored = fit.restored && restored_context.is_some();
        let show_blocks = fit.blocks;
        let show_duplicate = fit.duplicate;
        let show_maximize = fit.maximize;
        let show_splits = fit.splits;
        let git_changes = if show_git { git_changes } else { None };
        let running = running && show_status;
        let button_opacity = if active { 0.82 } else { 0.52 };
        let icon = |data: &'static [u8],
                    id: (&'static str, usize),
                    action: PaneHeaderAction,
                    cx: &mut Context<Self>| {
            let mut button = div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .size(px(22.0 * zoom))
                .rounded_md()
                .cursor_pointer()
                .opacity(button_opacity)
                .hover(|this| this.bg(Palette::surface_raised()).opacity(1.0))
                .child(action_icon(data, 13.0 * zoom))
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::element(move |_, _| action.tooltip())
                        .build(window, cx)
                });
            button = button.on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                match action {
                    PaneHeaderAction::SplitRight => {
                        this.split_focused_pane(SplitAxis::Horizontal, window, cx);
                    }
                    PaneHeaderAction::SplitDown => {
                        this.split_focused_pane(SplitAxis::Vertical, window, cx);
                    }
                    PaneHeaderAction::Duplicate => {
                        this.duplicate_focused_pane(window, cx);
                    }
                    PaneHeaderAction::Maximize => {
                        this.toggle_maximize_pane(&ToggleMaximizePane, window, cx);
                    }
                    PaneHeaderAction::Close => {
                        this.focus_pane_in_tab(index, pane_id, window, cx);
                        this.close_focused_pane(window, cx);
                    }
                }
            }));
            button
        };
        div()
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .when(frozen_width.is_none(), gpui::Styled::w_full)
            .when_some(frozen_width, gpui::Styled::w)
            .h(px(28.0 * zoom))
            .flex_shrink_0()
            .overflow_hidden()
            .gap_2()
            .bg(Palette::terminal_background())
            .pl_2()
            .pr_1()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(10.0 * zoom))
                    .text_color(if active {
                        Palette::foreground()
                    } else {
                        Palette::muted()
                    })
                    .opacity(if active { 1.0 } else { content_opacity })
                    .when(show_prompt, |this| {
                        this.child(
                            div()
                                .flex_shrink_0()
                                .text_color(Palette::accent())
                                .child(">_"),
                        )
                    })
                    .when_some(
                        leaf_status
                            .filter(|status| show_prompt && *status != ConnectionStatus::Connected),
                        |this, status| {
                            let label = connection_status_label(status).to_owned();
                            this.child(
                                div()
                                    .id((
                                        "pane-ssh-leaf-status",
                                        usize::try_from(pane_id.0).unwrap_or(usize::MAX),
                                    ))
                                    .flex_shrink_0()
                                    .size(px(8.0 * zoom))
                                    .rounded_full()
                                    .cursor_pointer()
                                    .bg(status_color(status))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        let Some(tab_id) = tab_id else {
                                            return;
                                        };
                                        this.reconnect_ssh_pane(tab_id, pane_id, window, cx);
                                    }))
                                    .tooltip(move |window, cx| {
                                        let label = label.clone();
                                        gpui_component::tooltip::Tooltip::element(move |_, _| {
                                            label.clone()
                                        })
                                        .build(window, cx)
                                    }),
                            )
                        },
                    )
                    .child(
                        div()
                            .flex_shrink(1.0)
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(title),
                    )
                    .when(show_path, |this| {
                        this.child(
                            div()
                                .id(("pane-cwd", usize::try_from(pane_id.0).unwrap_or(usize::MAX)))
                                .flex_shrink(1.0)
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .text_color(Palette::faint())
                                .when(!remote, |this| {
                                    this.cursor_pointer()
                                        .rounded_sm()
                                        .hover(|this| {
                                            this.text_color(Palette::foreground())
                                                .bg(rgba_opacity(Palette::foreground(), 0.06))
                                        })
                                        .tooltip(|window, cx| {
                                            gpui_component::tooltip::Tooltip::element(
                                                |_, _| {
                                                    "Open this folder in the system file manager"
                                                },
                                            )
                                            .build(window, cx)
                                        })
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            cx.stop_propagation();
                                            if let Err(error) = reveal_in_file_manager(&cwd_path) {
                                                tracing::warn!(
                                                    %error,
                                                    path = %cwd_path.display(),
                                                    "could not open the pane folder in the file manager"
                                                );
                                            }
                                        }))
                                })
                                .child(cwd),
                        )
                    }),
            )
            .when(show_controls, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .flex_shrink_0()
                        .justify_end()
                        .when_some(git_changes, |this, (files, additions, deletions)| {
                            this.child(
                                div()
                                    .id((
                                        "pane-git-changes",
                                        usize::try_from(pane_id.0).unwrap_or(usize::MAX),
                                    ))
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .rounded_sm()
                                    .px_1()
                                    .text_size(px(9.5 * zoom))
                                    .cursor_pointer()
                                    .hover(|this| this.bg(Palette::surface_raised()))
                                    .child(
                                        div().text_color(Palette::muted()).child(files.to_string()),
                                    )
                                    .child(div().text_color(Palette::faint()).child("•"))
                                    .child(
                                        div()
                                            .text_color(Palette::success())
                                            .child(format!("+{additions}")),
                                    )
                                    .child(
                                        div()
                                            .text_color(Palette::danger())
                                            .child(format!("-{deletions}")),
                                    )
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.open_git_review_split(window, cx);
                                    })),
                            )
                        })
                        .when(running, |this| {
                            let pane = pane.clone();
                            this.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(Palette::border())
                                    .bg(Palette::surface_raised())
                                    .px_2()
                                    .py(px(1.0))
                                    .text_size(px(9.5 * zoom))
                                    .text_color(Palette::muted())
                                    .child(
                                        div()
                                            .size(px(6.0 * zoom))
                                            .rounded_full()
                                            .bg(Palette::success()),
                                    )
                                    .child("Running")
                                    .child(
                                        div()
                                            .id((
                                                "pane-interrupt",
                                                usize::try_from(pane_id.0).unwrap_or(usize::MAX),
                                            ))
                                            .cursor_pointer()
                                            .rounded_sm()
                                            .px_1()
                                            .text_color(Palette::danger())
                                            .hover(|this| this.bg(Palette::danger_soft()))
                                            .child("Interrupt")
                                            .on_click(cx.listener(move |_, _, window, cx| {
                                                cx.stop_propagation();
                                                pane.update(cx, |pane, cx| {
                                                    pane.interrupt_running(window, cx);
                                                });
                                            })),
                                    ),
                            )
                        })
                        .when(show_restored, |this| {
                            let restored = restored_context.clone();
                            let badge_id = usize::try_from(pane_id.0).unwrap_or(usize::MAX);
                            this.child(
                                div()
                                    .id(("pane-restored-badge", badge_id))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .h(px(18.0 * zoom))
                                    .min_w(px(18.0 * zoom))
                                    .px_1()
                                    .rounded_sm()
                                    .text_size(px(9.5 * zoom))
                                    .text_color(Palette::accent())
                                    .bg(rgba_opacity(Palette::accent(), 0.14))
                                    .child("R")
                                    .tooltip(move |window, cx| {
                                        let previous_cwd = restored
                                            .as_ref()
                                            .and_then(|restored| restored.previous_cwd.as_ref())
                                            .map_or_else(
                                                || "not available".to_owned(),
                                                |path| path.display().to_string(),
                                            );
                                        let command_count =
                                            restored.as_ref().map_or(0, |restored| restored.command_count);
                                        let text = format!(
                                            "Restored session\nPrevious CWD: {previous_cwd}\n{command_count} commands · previous process not restored"
                                        );
                                        gpui_component::tooltip::Tooltip::element(move |_, _| text.clone())
                                            .build(window, cx)
                                    }),
                            )
                        })
                        .when(show_blocks, |this| this.child({
                            let pane = pane.clone();
                            div()
                                .id((
                                    "pane-mode-toggle",
                                    usize::try_from(pane_id.0).unwrap_or(usize::MAX),
                                ))
                                .flex()
                                .items_center()
                                .justify_center()
                                .h(px(20.0 * zoom))
                                .px_2()
                                .rounded_md()
                                .cursor_pointer()
                                .text_size(px(9.5 * zoom))
                                .text_color(Palette::muted())
                                .hover(|this| {
                                    this.bg(Palette::surface_raised())
                                        .text_color(Palette::foreground())
                                })
                                .child(if force_classic { "Classic" } else { "Blocks" })
                                .on_click(cx.listener(move |_, _, window, cx| {
                                    cx.stop_propagation();
                                    pane.update(cx, |pane, cx| {
                                        pane.toggle_classic_terminal(window, cx);
                                    });
                                }))
                        }))
                        .when(show_splits, |this| this.child(icon(
                            include_bytes!("../assets/icons/split-right.svg"),
                            (
                                "pane-split-right",
                                usize::try_from(pane_id.0).unwrap_or(usize::MAX),
                            ),
                            PaneHeaderAction::SplitRight,
                            cx,
                        )))
                        .when(show_splits, |this| this.child(icon(
                            include_bytes!("../assets/icons/split-down.svg"),
                            (
                                "pane-split-down",
                                usize::try_from(pane_id.0).unwrap_or(usize::MAX),
                            ),
                            PaneHeaderAction::SplitDown,
                            cx,
                        )))
                        .when(show_duplicate, |this| this.child(icon(
                            include_bytes!("../assets/icons/duplicate.svg"),
                            (
                                "pane-duplicate",
                                usize::try_from(pane_id.0).unwrap_or(usize::MAX),
                            ),
                            PaneHeaderAction::Duplicate,
                            cx,
                        )))
                        .when(show_maximize, |this| this.child(icon(
                            include_bytes!("../assets/icons/maximize.svg"),
                            (
                                "pane-maximize",
                                usize::try_from(pane_id.0).unwrap_or(usize::MAX),
                            ),
                            PaneHeaderAction::Maximize,
                            cx,
                        )))
                        // The close button is pinned last and never shrinks, so it stays visible
                        // at every width while the left block and the other icons degrade.
                        .child(icon(
                            include_bytes!("../assets/icons/close.svg"),
                            (
                                "pane-close",
                                usize::try_from(pane_id.0).unwrap_or(usize::MAX),
                            ),
                            PaneHeaderAction::Close,
                            cx,
                        )),
                )
            })
            .into_any_element()
    }

    fn focus_pane_in_tab(
        &mut self,
        tab_index: usize,
        pane_id: PaneId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .pending_pane_closes
            .iter()
            .any(|transition| transition.pane_id == pane_id)
        {
            return;
        }
        let Some(tab) = self.tabs.get_mut(tab_index) else {
            return;
        };
        // Do not return when the split tree already points at this leaf. The previously focused
        // sibling can still own the real keyboard focus (its composer or a TUI), so a click on
        // this card must always route focus to the clicked pane.
        let _ = tab.group.set_focused(pane_id);
        self.sync_tab_activity(cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    fn duplicate_focused_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.tabs.get(self.active_tab).map(|_| self.active_tab) else {
            return;
        };
        if self.tabs[index].dormant.is_some() {
            self.settings_notice = Some("Restore this tab before duplicating it.".to_owned());
            cx.notify();
            return;
        }
        let tab_id = self.tabs[index].id;
        let target = self.tabs[index].group.focused();
        let source = self.tabs[index].active_pane().clone();
        let kind = source.read(cx).pane_kind();
        if let PaneKind::Ssh { host_id, .. } = kind {
            self.begin_async_ssh_split(tab_id, target, SplitAxis::Horizontal, &host_id, window, cx);
            return;
        }
        let pane = self.new_pane_like(&source, window, cx);
        let Some(outcome) =
            self.tabs[index]
                .group
                .split_at(target, SplitAxis::Horizontal, pane, [1.0, 1.0])
        else {
            return;
        };
        self.apply_split_outcome(index, &outcome, window, cx);
    }

    fn session_shortcut_label(index: usize) -> Option<String> {
        (index < 8).then(|| format!("⌘{}", index + 1))
    }

    /// The anchored session dropdown: filter, `This Mac` group, rows, then New Session and the
    /// remote-host seam. Layout follows the supplied Rex screenshots.
    fn render_session_switcher(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(switcher) = self.session_switcher else {
            return div().into_any_element();
        };
        let viewport = window.viewport_size();
        let width = px(238.0);
        let estimated_height = px(420.0);
        let left = clamp_pixels(
            switcher.anchor.x - px(14.0),
            px(8.0),
            pixels_max(px(8.0), viewport.width - width - px(8.0)),
        );
        let top = clamp_pixels(
            switcher.anchor.y + px(8.0),
            px(42.0),
            pixels_max(px(42.0), viewport.height - estimated_height - px(8.0)),
        );
        let filtered = self.filtered_session_indices(cx);
        let highlighted = self
            .session_switcher_index
            .min(filtered.len().saturating_sub(1));
        let query = self.session_filter.read(cx).value().trim().to_owned();
        let renaming = self.session_rename_target;
        let active_id = self.active_session_id();

        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(target) = renaming {
            rows.push(
                div()
                    .px_2()
                    .py_1()
                    .text_size(px(10.0))
                    .text_color(Palette::accent())
                    .child(format!(
                        "Renaming “{}” — Enter saves, Esc cancels",
                        self.sessions
                            .iter()
                            .find(|session| session.id == target)
                            .map_or("session", |session| session.label.as_str())
                    ))
                    .into_any_element(),
            );
        }
        if filtered.is_empty() {
            let label = if query.is_empty() {
                "No local session matches".to_owned()
            } else {
                format!("Create session “{query}”")
            };
            rows.push(
                div()
                    .id("session-switcher-create")
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(34.0))
                    .px_2()
                    .rounded_md()
                    .when(!query.is_empty(), |this| {
                        this.cursor_pointer()
                            .hover(|this| this.bg(Palette::surface()))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.accept_session_switcher(window, cx);
                                }),
                            )
                    })
                    .child(label)
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(Palette::faint())
                            .child("⌘N"),
                    )
                    .into_any_element(),
            );
        }
        for (position, index) in filtered.iter().copied().enumerate() {
            let session = self.sessions[index].clone();
            let label = Self::session_label(&session);
            let is_active = session.id == active_id;
            let selected = position == highlighted;
            let shortcut = Self::session_shortcut_label(index);
            let session_id = session.id;
            let endpoint_remote = !session.endpoint.is_local();
            rows.push(
                div()
                    .id(("session-switcher-row", index))
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(34.0))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(selected || is_active, |this| {
                        this.bg(rgba_opacity(
                            Palette::accent(),
                            if selected { 0.22 } else { 0.10 },
                        ))
                    })
                    .hover(|this| this.bg(rgba_opacity(Palette::accent(), 0.18)))
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if this.session_switcher.is_some()
                            && this.session_switcher_index != position
                        {
                            this.session_switcher_index = position;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            if let Some(index) = this.session_index_of(session_id) {
                                this.switch_session(index, window, cx);
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.session_context_menu = Some(SessionContextMenuState {
                                session_id,
                                anchor: event.position,
                            });
                            cx.notify();
                        }),
                    )
                    .text_size(px(12.5))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(div().flex_shrink_0().child(if endpoint_remote {
                        tab_kind_icon(TabKindIcon::Ssh, 1, 1.0)
                    } else {
                        tab_kind_icon(TabKindIcon::Terminal, 1, 1.0)
                    }))
                    .child(
                        div()
                            .flex_shrink_0()
                            .w(px(14.0))
                            .text_color(Palette::accent())
                            .child(if is_active { "✓" } else { "" }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(label),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_shrink_0()
                            .when_some(shortcut, |this, shortcut| {
                                this.child(
                                    div()
                                        .w(px(26.0))
                                        .text_right()
                                        .text_size(px(10.0))
                                        .text_color(Palette::faint())
                                        .child(shortcut),
                                )
                            }),
                    )
                    .into_any_element(),
            );
        }

        let mut remote_rows: Vec<AnyElement> = Vec::new();
        if self.remote_add_open {
            remote_rows.push(
                div()
                    .id("session-switcher-remote-add")
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .bg(Palette::surface())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        Input::new(&self.remote_add_label)
                            .appearance(false)
                            .text_size(px(11.5)),
                    )
                    .child(
                        Input::new(&self.remote_add_endpoint)
                            .appearance(false)
                            .text_size(px(11.5)),
                    )
                    .child(div().text_size(px(9.5)).text_color(Palette::faint()).child(
                        "ssh:// user@host, a local socket path, or https:// \
                                 (TLS arrives after 157)",
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .id("remote-add-cancel")
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .text_color(Palette::muted())
                                    .hover(|this| this.bg(Palette::background()))
                                    .child("Cancel")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.close_remote_add(cx);
                                        }),
                                    ),
                            )
                            .child(
                                div()
                                    .id("remote-add-submit")
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .bg(rgba_opacity(Palette::accent(), 0.22))
                                    .text_color(Palette::accent())
                                    .hover(|this| this.bg(rgba_opacity(Palette::accent(), 0.32)))
                                    .child("Add host")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.accept_remote_add(window, cx);
                                        }),
                                    ),
                            ),
                    )
                    .into_any_element(),
            );
        } else {
            for (position, host) in self.remote_hosts.clone().into_iter().enumerate() {
                let host_id = host.id.clone();
                let connecting = self.remote_connecting.as_deref() == Some(host.id.as_str());
                remote_rows.push(
                    div()
                        .id(("remote-host-row", position))
                        .flex()
                        .items_center()
                        .gap_2()
                        .h(px(34.0))
                        .px_2()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|this| this.bg(rgba_opacity(Palette::accent(), 0.14)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.open_remote_session(&host_id, window, cx);
                            }),
                        )
                        .child(tab_kind_icon(TabKindIcon::Ssh, 1, 1.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(host.label.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(9.5))
                                .text_color(if connecting {
                                    Palette::accent()
                                } else {
                                    Palette::faint()
                                })
                                .child(if connecting {
                                    "Connecting…".to_owned()
                                } else {
                                    host.endpoint().unwrap_or("no endpoint").to_owned()
                                }),
                        )
                        .into_any_element(),
                );
            }
        }

        let remote_section = if remote_rows.is_empty() {
            div().into_any_element()
        } else {
            div()
                .child(
                    div()
                        .mt_2()
                        .px_2()
                        .pb_1()
                        .text_size(px(9.5))
                        .text_color(Palette::faint())
                        .child("Remote"),
                )
                .child(div().flex().flex_col().children(remote_rows))
                .into_any_element()
        };

        let separator = div()
            .h(px(1.0))
            .my_1()
            .mx_1()
            .bg(rgba_opacity(Palette::foreground(), 0.08));
        div()
            .id("session-switcher")
            .absolute()
            .left(left)
            .top(top)
            .w(width)
            .max_h(px(460.0))
            .rounded_xl()
            .overflow_hidden()
            .border_1()
            .border_color(rgba_opacity(Palette::foreground(), 0.12))
            .bg(Palette::background())
            .shadow_lg()
            .p_1()
            .occlude()
            .text_size(px(11.5))
            .text_color(Palette::foreground())
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "up" => {
                        cx.stop_propagation();
                        this.session_switcher_index = this.session_switcher_index.saturating_sub(1);
                        cx.notify();
                    }
                    "down" => {
                        cx.stop_propagation();
                        this.session_switcher_index = this.session_switcher_index.saturating_add(1);
                        cx.notify();
                    }
                    "escape" => {
                        cx.stop_propagation();
                        this.close_session_switcher(window, cx);
                    }
                    _ => {}
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .h(px(30.0))
                    .rounded_md()
                    .bg(Palette::surface())
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(Palette::muted())
                            .child("⌕"),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.session_filter)
                                .appearance(false)
                                .text_size(px(11.5)),
                        ),
                    ),
            )
            .child(
                div()
                    .mt_2()
                    .px_2()
                    .pb_1()
                    .text_size(px(9.5))
                    .text_color(Palette::faint())
                    .child("This Mac"),
            )
            .child(
                div()
                    .id("session-switcher-rows")
                    .flex()
                    .flex_col()
                    .h(px(
                        f32::from(u16::try_from(rows.len().min(9)).unwrap_or(9)) * 34.0
                    ))
                    .overflow_y_scrollbar()
                    .children(rows),
            )
            .child(remote_section)
            .child(separator)
            .child(
                div()
                    .id("session-switcher-new")
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(32.0))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|this| this.bg(Palette::surface()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(tab_kind_icon(TabKindIcon::Terminal, 1, 0.92))
                            .child("New Session"),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(Palette::faint())
                            .child("⌘N"),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.create_generated_session(window, cx);
                        }),
                    ),
            )
            .child(
                div()
                    .id("session-switcher-remote")
                    .when(self.remote_add_open, |this| this.opacity(0.45))
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(32.0))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|this| this.bg(Palette::surface()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(tab_kind_icon(TabKindIcon::Ssh, 1, 0.92))
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child("Add Remote Host…"),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_remote_add(window, cx);
                        }),
                    ),
            )
            .into_any_element()
    }

    fn close_session_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.session_switcher = None;
        self.session_context_menu = None;
        self.session_rename_target = None;
        self.session_filter
            .update(cx, |input, cx| input.set_value("", window, cx));
        if self.screen == WorkspaceScreen::Terminal {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    fn session_menu_row(
        id: &'static str,
        text: &'static str,
        enabled: bool,
        hint: Option<&'static str>,
        cx: &mut Context<Self>,
        handler: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let mut row = div()
            .id(id)
            .flex()
            .items_center()
            .justify_between()
            .h(px(32.0))
            .px_2()
            .rounded_md()
            .child(text)
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(Palette::faint())
                    .child(hint.unwrap_or("")),
            );
        if enabled {
            row = row
                .cursor_pointer()
                .hover(|this| this.bg(Palette::surface()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        handler(this, window, cx);
                    }),
                );
        } else {
            row = row.text_color(Palette::faint());
        }
        row.into_any_element()
    }

    fn render_session_context_menu(
        &mut self,
        menu: SessionContextMenuState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let viewport = window.viewport_size();
        let width = px(214.0);
        let height = px(196.0);
        let left = clamp_pixels(
            menu.anchor.x,
            px(8.0),
            pixels_max(px(8.0), viewport.width - width - px(8.0)),
        );
        let top = clamp_pixels(
            menu.anchor.y,
            px(42.0),
            pixels_max(px(42.0), viewport.height - height - px(8.0)),
        );
        let Some(index) = self.session_index_of(menu.session_id) else {
            self.session_context_menu = None;
            return div().into_any_element();
        };
        let label = Self::session_label(&self.sessions[index]);
        let can_move_up = index > 0;
        let can_move_down = index + 1 < self.sessions.len();
        let can_close = self.sessions.len() > 1;
        let session_id = menu.session_id;

        div()
            .id("session-context-menu")
            .absolute()
            .left(left)
            .top(top)
            .w(width)
            .rounded_lg()
            .border_1()
            .border_color(Palette::border())
            .bg(Palette::surface_raised())
            .shadow_lg()
            .p_1()
            .occlude()
            .text_size(px(11.5))
            .text_color(Palette::foreground())
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .px_2()
                    .pb_1()
                    .text_size(px(9.5))
                    .text_color(Palette::faint())
                    .child(label),
            )
            .child(Self::session_menu_row(
                "session-context-new-tab",
                "New Tab in Session",
                true,
                Some("⌥⌘N"),
                cx,
                move |this, window, cx| {
                    this.session_context_menu = None;
                    if let Some(index) = this.session_index_of(session_id) {
                        this.switch_session(index, window, cx);
                        this.create_tab(this.active_tab.saturating_add(1), false, window, cx);
                    }
                },
            ))
            .child(Self::session_menu_row(
                "session-context-rename",
                "Rename Session…",
                true,
                None,
                cx,
                move |this, window, cx| {
                    this.begin_session_rename(session_id, window, cx);
                },
            ))
            .child(Self::session_menu_row(
                "session-context-move-up",
                "Move Session Up",
                can_move_up,
                None,
                cx,
                move |this, _, cx| {
                    this.move_session(session_id, -1, cx);
                },
            ))
            .child(Self::session_menu_row(
                "session-context-move-down",
                "Move Session Down",
                can_move_down,
                None,
                cx,
                move |this, _, cx| {
                    this.move_session(session_id, 1, cx);
                },
            ))
            .child(
                div()
                    .h(px(1.0))
                    .my_1()
                    .mx_1()
                    .bg(rgba_opacity(Palette::foreground(), 0.08)),
            )
            .child(Self::session_menu_row(
                "session-context-close",
                "Close Session",
                can_close,
                None,
                cx,
                move |this, _, cx| {
                    this.request_close_session(session_id, cx);
                },
            ))
            .into_any_element()
    }

    fn render_session_close_confirmation(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let session_id = self.session_close_confirmation.or_else(|| {
            self.sessions
                .get(self.active_session)
                .map(|session| session.id)
        });
        let mut affected = Vec::new();
        let mut label = "Session".to_owned();
        if let Some(session) = self
            .sessions
            .iter()
            .find(|session| Some(session.id) == session_id)
        {
            label.clone_from(&session.label);
            for tab in self.tabs.iter().filter(|tab| tab.session_id == session.id) {
                for (_, pane) in tab.panes() {
                    let pane = pane.read(cx);
                    if pane.requires_close_confirmation() {
                        let title = pane.title();
                        if !affected.contains(&title) {
                            affected.push(title);
                        }
                    }
                }
            }
        }
        let affected = affected.into_iter().take(4).collect::<Vec<_>>().join(", ");
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x0000_0099))
            .child(
                div()
                    .w(px(440.0))
                    .rounded_lg()
                    .border_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_raised())
                    .p_5()
                    .child(
                        div()
                            .text_size(px(15.0))
                            .text_color(Palette::foreground())
                            .child(format!("Close session “{label}”?")),
                    )
                    .child(
                        div()
                            .mt_2()
                            .text_size(px(11.0))
                            .text_color(Palette::muted())
                            .child(
                                "Every tab and PTY in this session will be terminated. Other sessions keep running.",
                            ),
                    )
                    .when(!affected.is_empty(), |this| {
                        this.child(
                            div()
                                .mt_2()
                                .text_size(px(10.5))
                                .text_color(Palette::accent())
                                .child(format!("Affected: {affected}")),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .mt_5()
                            .child(dialog_button(
                                "cancel-close-session",
                                "Cancel",
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.session_close_confirmation = None;
                                    cx.notify();
                                }),
                            ))
                            .child(dialog_button(
                                "confirm-close-session",
                                "Terminate and close",
                                true,
                                cx.listener(move |this, _, _, cx| {
                                    if let Some(session_id) = session_id {
                                        this.close_session(session_id, cx);
                                    }
                                    this.session_close_confirmation = None;
                                    cx.notify();
                                }),
                            )),
                    ),
            )
    }

    fn render_command_palette(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(palette) = self.command_palette.clone() else {
            return div().into_any_element();
        };
        let workspace = cx.entity();
        let mut command = Command::new(&palette)
            .placeholder("Search commands, tabs and settings…")
            .max_h(px(380.0))
            .bg(Palette::surface())
            .text_color(Palette::foreground())
            .border_color(Palette::border());
        for spec in crate::actions::COMMANDS {
            command = command.item(
                CommandItem::new()
                    .label(spec.label)
                    .keywords(spec.keywords.iter().copied())
                    .action(spec.action()),
            );
        }
        let workspace_for_confirm = workspace.clone();
        let workspace_for_cancel = workspace;
        let command = command
            .on_confirm(move |_, window, cx| {
                workspace_for_confirm.update(cx, |this, cx| {
                    this.command_palette_open = false;
                    if this.screen == WorkspaceScreen::Terminal {
                        this.focus_active(window, cx);
                    }
                    cx.notify();
                });
            })
            .on_cancel(move |window, cx| {
                workspace_for_cancel.update(cx, |this, cx| {
                    this.command_palette_open = false;
                    if this.screen == WorkspaceScreen::Terminal {
                        this.focus_active(window, cx);
                    }
                    cx.notify();
                });
            });
        self.palette_opacity
            .set_target(1.0, self.config.appearance.reduced_motion);
        let moving = self
            .palette_opacity
            .step(self.config.appearance.reduced_motion);
        if moving {
            window.request_animation_frame();
        }
        div()
            .id("command-palette-layer")
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(110.0))
            .opacity(self.palette_opacity.position().clamp(0.0, 1.0))
            .bg(rgba_opacity(Palette::background(), 0.42))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.command_palette_open = false;
                    this.focus_active(window, cx);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w(px(540.0))
                    .max_w_full()
                    .rounded_lg()
                    .border_1()
                    .border_color(rgba_opacity(Palette::foreground(), 0.12))
                    .bg(rgba_opacity(Palette::surface(), 0.97))
                    .shadow_lg()
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(command),
            )
            .into_any_element()
    }

    fn render_tab_menu_overlay(
        &mut self,
        menu: TabMenuState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let viewport = window.viewport_size();
        let (left, top, _, _) = tab_menu_positions(menu.anchor, viewport.width, viewport.height);
        let menu_width = px(212.0);
        let Some(tab_index) = self.tabs.iter().position(|tab| tab.id == menu.tab_id) else {
            self.tab_menu = None;
            return div().into_any_element();
        };
        let current_color = self
            .tabs
            .get(tab_index)
            .map_or(TabColor::Standard, |tab| tab.color);

        div()
            .id("tab-context-menu")
            .absolute()
            .left(left)
            .top(top)
            .w(menu_width)
            .rounded_lg()
            .border_1()
            .border_color(Palette::border())
            .bg(Palette::surface_raised())
            .shadow_lg()
            .p_1()
            .occlude()
            .text_size(px(11.5))
            .text_color(Palette::foreground())
            .child(
                div()
                    .id("tab-context-new")
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(32.0))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|this| this.bg(Palette::surface()))
                    .child("New Tab in Session")
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(Palette::faint())
                            .child("⌥⌘N"),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.tab_menu = None;
                            this.create_tab(tab_index.saturating_add(1), false, window, cx);
                            this.scroll_active_tab_into_view();
                        }),
                    ),
            )
            .child(self.administrator_tab_menu_item(tab_index, cx))
            .child(
                div()
                    .id("tab-context-close")
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(32.0))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|this| this.bg(Palette::surface()))
                    .child("Close Tab")
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(Palette::faint())
                            .child("⌘W"),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.tab_menu = None;
                            if let Some(index) =
                                this.tabs.iter().position(|tab| tab.id == menu.tab_id)
                            {
                                this.request_close_at(index, cx);
                            }
                        }),
                    ),
            )
            .child(
                div()
                    .id("tab-context-close-others")
                    .flex()
                    .items_center()
                    .h(px(32.0))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|this| this.bg(Palette::surface()))
                    .child("Close other tabs")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.tab_menu = None;
                            this.close_other_tabs(menu.tab_id, cx);
                        }),
                    ),
            )
            .child(
                div()
                    .id("tab-context-close-right")
                    .flex()
                    .items_center()
                    .h(px(32.0))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|this| this.bg(Palette::surface()))
                    .child("Close tabs to the right")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.tab_menu = None;
                            this.close_tabs_to_right(menu.tab_id, cx);
                        }),
                    ),
            )
            .child(
                div()
                    .id("tab-context-color")
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(32.0))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|this| this.bg(Palette::surface()))
                    .child("Color")
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .size(px(9.0))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(rgba_opacity(Palette::foreground(), 0.28))
                                    .bg(current_color.swatch()),
                            )
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(Palette::muted())
                                    .child("›"),
                            ),
                    )
                    .on_mouse_move(cx.listener(|this, _, _, cx| {
                        if let Some(menu) = this.tab_menu.as_mut()
                            && !menu.color_submenu_open
                        {
                            menu.color_submenu_open = true;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(menu) = this.tab_menu.as_mut()
                                && !menu.color_submenu_open
                            {
                                menu.color_submenu_open = true;
                                cx.notify();
                            }
                        }),
                    ),
            )
            .into_any_element()
    }

    fn render_tab_color_submenu_overlay(
        &mut self,
        menu: TabMenuState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let viewport = window.viewport_size();
        let (_, _, left, top) = tab_menu_positions(menu.anchor, viewport.width, viewport.height);
        let submenu_width = px(180.0);
        let Some(tab_index) = self.tabs.iter().position(|tab| tab.id == menu.tab_id) else {
            self.tab_menu = None;
            return div().into_any_element();
        };
        let tab_id = menu.tab_id;
        let current_color = self
            .tabs
            .get(tab_index)
            .map_or(TabColor::Standard, |tab| tab.color);

        div()
            .id("tab-color-submenu")
            .absolute()
            .left(left)
            .top(top)
            .w(submenu_width)
            .rounded_lg()
            .border_1()
            .border_color(Palette::border())
            .bg(Palette::surface_raised())
            .shadow_lg()
            .p_1()
            .occlude()
            .text_size(px(11.5))
            .text_color(Palette::foreground())
            .children(
                TabColor::ALL
                    .into_iter()
                    .enumerate()
                    .map(move |(index, color)| {
                        let selected = current_color == color;
                        div()
                            .id(("tab-color-option", index))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .h(px(32.0))
                            .px_2()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|this| this.bg(Palette::surface()))
                            .when(selected, |this| this.bg(rgba_opacity(color.swatch(), 0.22)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .size(px(10.0))
                                            .rounded_full()
                                            .border_1()
                                            .border_color(rgba_opacity(Palette::foreground(), 0.28))
                                            .bg(color.swatch()),
                                    )
                                    .child(color.label()),
                            )
                            .when(selected, |this| {
                                this.child(div().text_color(Palette::accent()).child("✓"))
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let changed = this.set_tab_color(tab_id, color);
                                    this.tab_menu = None;
                                    if changed {
                                        tracing::debug!(
                                            %tab_id,
                                            color = color.label(),
                                            "updated tab color"
                                        );
                                    }
                                    cx.notify();
                                }),
                            )
                    }),
            )
            .into_any_element()
    }

    fn render_hosts_manager(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = self
            .ssh_form_open
            .then(|| self.render_ssh_host_editor_drawer(cx).into_any_element());
        div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(Palette::background())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.render_hosts_manager_hosts(cx)),
            )
            .when_some(editor, gpui::ParentElement::child)
    }

    fn render_hosts_manager_hosts(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.hosts_manager_filter.read(cx).value().clone();
        let hosts = self
            .ssh_hosts
            .iter()
            .filter(|host| ssh_host_matches_query(host, &query))
            .cloned()
            .collect::<Vec<_>>();
        let filtered_count = hosts.len();
        let total_count = self.ssh_hosts.len();
        let empty = hosts.is_empty();
        let notice = self.settings_notice.clone();

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_5()
                    .py_3()
                    .border_b_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_muted())
                    .child(
                        div()
                            .id("hosts-manager-back")
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap_1()
                            .h(px(34.0))
                            .flex_shrink_0()
                            .rounded_md()
                            .border_1()
                            .border_color(Palette::border())
                            .px_3()
                            .cursor_pointer()
                            .text_size(px(9.5))
                            .text_color(Palette::muted())
                            .hover(|this| {
                                this.bg(Palette::surface_raised())
                                    .text_color(Palette::foreground())
                            })
                            .child("←")
                            .child("Terminal")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.show_terminal(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_1()
                            .min_w(px(260.0))
                            .max_w(px(720.0))
                            .h(px(34.0))
                            .rounded_md()
                            .border_1()
                            .border_color(Palette::border())
                            .bg(Palette::background())
                            .px_3()
                            .child(Input::new(&self.hosts_manager_filter).appearance(false)),
                    )
                    .child(
                        div()
                            .id("hosts-manager-import")
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(34.0))
                            .rounded_md()
                            .border_1()
                            .border_color(Palette::border())
                            .px_3()
                            .cursor_pointer()
                            .text_size(px(9.5))
                            .text_color(Palette::muted())
                            .hover(|this| {
                                this.bg(Palette::surface_raised())
                                    .text_color(Palette::foreground())
                            })
                            .child("Import SSH config")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.import_ssh_config(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("hosts-manager-config-folder")
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(34.0))
                            .rounded_md()
                            .border_1()
                            .border_color(Palette::border())
                            .px_3()
                            .cursor_pointer()
                            .text_size(px(9.5))
                            .text_color(Palette::muted())
                            .hover(|this| {
                                this.bg(Palette::surface_raised())
                                    .text_color(Palette::foreground())
                            })
                            .child("Config folder")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_ssh_configuration_folder(cx);
                            })),
                    )
                    .child(
                        div()
                            .id("hosts-manager-new-host")
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap_1()
                            .h(px(34.0))
                            .rounded_md()
                            .bg(Palette::accent())
                            .px_3()
                            .cursor_pointer()
                            .text_size(px(9.5))
                            .text_color(Palette::background())
                            .hover(|this| this.opacity(0.9))
                            .child("+")
                            .child("New host")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.begin_new_ssh_host(window, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_5()
                    .pt_5()
                    .pb_2()
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .text_color(Palette::foreground())
                                    .child("Hosts"),
                            )
                            .child(
                                div()
                                    .pb(px(1.0))
                                    .text_size(px(9.0))
                                    .text_color(Palette::faint())
                                    .child(if query.trim().is_empty() {
                                        format!("{total_count} saved")
                                    } else {
                                        format!("{filtered_count} of {total_count}")
                                    }),
                            ),
                    )
                    .when_some(notice, |this, notice| {
                        this.child(
                            div()
                                .max_w(px(520.0))
                                .text_size(px(8.5))
                                .text_color(Palette::muted())
                                .child(ellipsize_middle(&notice, 76)),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .px_5()
                    .pb_5()
                    .when(empty, |this| {
                        this.child(
                            div()
                                .mt_8()
                                .w_full()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_2()
                                .text_color(Palette::muted())
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(Palette::foreground())
                                        .child(if total_count == 0 {
                                            "No saved hosts yet"
                                        } else {
                                            "No hosts match this search"
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(9.5))
                                        .child(if total_count == 0 {
                                            "Create a managed host or import aliases from ~/.ssh/config."
                                        } else {
                                            "Search by display name, address, user, folder, tag, or operating system."
                                        }),
                                ),
                        )
                    })
                    .when(!empty, |this| {
                        this.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .children(hosts.into_iter().enumerate().map(|(index, host)| {
                                    let host_id = host.id;
                                    let edit_host = host.clone();
                                    let favorite = host.favorite;
                                    let address = host.display_address();
                                    let folder = host.folder.clone();
                                    let tags = host.tags.clone();
                                    let platform = displayed_ssh_host_platform(
                                        &host,
                                        self.ssh_runtime_platform(host_id, cx),
                                    );
                                    let platform_color = ssh_host_platform_color(platform);
                                    let broker_status = self
                                        .ssh_status
                                        .get(&host_id)
                                        .copied()
                                        .unwrap_or(ConnectionStatus::Offline);
                                    let connecting = self.ssh_connecting == Some(host_id)
                                        || matches!(
                                            broker_status,
                                            ConnectionStatus::Resolving
                                                | ConnectionStatus::TrustRequired
                                                | ConnectionStatus::Authenticating
                                                | ConnectionStatus::Reconnecting
                                                | ConnectionStatus::Closing
                                        );
                                    let presence = self.ssh_tab_presence(host_id, cx);
                                    let (status_label, connection_color) =
                                        ssh_presence_status(presence, broker_status, connecting);
                                    let tab_summary = if presence.live_count > 0 {
                                        Some(format!(
                                            "{} live {}",
                                            presence.live_count,
                                            if presence.live_count == 1 { "tab" } else { "tabs" }
                                        ))
                                    } else if presence.dormant_count > 0 {
                                        Some(format!("{} archived", presence.dormant_count))
                                    } else if presence.ended_count > 0 {
                                        Some(format!("{} ended", presence.ended_count))
                                    } else {
                                        None
                                    };
                                    let meta = folder
                                        .clone()
                                        .map(|folder| format!("⌂ {folder}"))
                                        .or_else(|| tags.first().cloned());

                                    div()
                                        .id(("hosts-manager-row", index))
                                        .flex()
                                        .items_center()
                                        .gap_3()
                                        .w_full()
                                        .min_h(px(58.0))
                                        .rounded_lg()
                                        .border_1()
                                        .border_color(Palette::border())
                                        .bg(Palette::surface_muted())
                                        .px_3()
                                        .py_2()
                                        .cursor_pointer()
                                        .hover(|this| {
                                            this.bg(Palette::surface_raised())
                                                .border_color(rgba_opacity(
                                                    Palette::accent(),
                                                    0.45,
                                                ))
                                        })
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if presence.has_live_session() {
                                                let _ = this.open_existing_ssh_tab(host_id, window, cx);
                                            } else {
                                                this.connect_new_ssh_session(host_id, window, cx);
                                            }
                                        }))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .size(px(34.0))
                                                .flex_shrink_0()
                                                .rounded_lg()
                                                .bg(platform_color)
                                                .text_size(px(14.0))
                                                .text_color(Palette::foreground())
                                                .child(ssh_host_platform_icon(platform)),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .flex_1()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(Palette::foreground())
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .child(host.label.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .mt(px(2.0))
                                                        .text_size(px(9.0))
                                                        .text_color(Palette::muted())
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .child(address),
                                                ),
                                        )
                                        .when_some(meta, |this, meta| {
                                            this.child(host_meta_chip(meta))
                                        })
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_size(px(8.5))
                                                .text_color(platform_color)
                                                .child(ssh_host_platform_card_label(platform)),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .flex_shrink_0()
                                                .child(
                                                    div()
                                                        .size(px(6.0))
                                                        .rounded_full()
                                                        .bg(connection_color),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(8.5))
                                                        .text_color(Palette::muted())
                                                        .child(status_label),
                                                ),
                                        )
                                        .when_some(tab_summary, |this, summary| {
                                            this.child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_size(px(8.0))
                                                    .text_color(Palette::faint())
                                                    .child(summary),
                                            )
                                        })
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .flex_shrink_0()
                                                .child(
                                                    div()
                                                        .id(("favorite-ssh-host", index))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .size(px(26.0))
                                                        .rounded_md()
                                                        .cursor_pointer()
                                                        .text_size(px(13.0))
                                                        .text_color(if favorite {
                                                            Palette::warning()
                                                        } else {
                                                            Palette::faint()
                                                        })
                                                        .hover(|this| this.bg(Palette::surface()))
                                                        .child(if favorite { "★" } else { "☆" })
                                                        .on_click(cx.listener(move |this, _, window, cx| {
                                                            cx.stop_propagation();
                                                            this.toggle_ssh_host_favorite(host_id, window, cx);
                                                        })),
                                                )
                                                .child(
                                                    div()
                                                        .id(("edit-hosts-manager-host", index))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .size(px(26.0))
                                                        .rounded_md()
                                                        .cursor_pointer()
                                                        .text_size(px(11.0))
                                                        .text_color(Palette::muted())
                                                        .hover(|this| {
                                                            this.bg(Palette::surface())
                                                                .text_color(Palette::foreground())
                                                        })
                                                        .child("✎")
                                                        .on_click(cx.listener(move |this, _, window, cx| {
                                                            cx.stop_propagation();
                                                            this.begin_edit_ssh_host(edit_host.clone(), window, cx);
                                                        })),
                                                ),
                                        )
                                })),
                        )
                    }),
            )
    }

    fn render_ssh_host_editor_drawer(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let editing_host = self.ssh_editing_host;
        let title = if editing_host.is_some() {
            "Edit SSH host"
        } else {
            "New SSH host"
        };
        let platform = self.ssh_platform;
        let favorite = self.ssh_favorite;
        let enhanced = self.ssh_enhanced_integration;
        let confirming_delete = editing_host.is_some_and(|id| self.ssh_delete_pending == Some(id));

        div()
            .id("ssh-host-editor-drawer")
            .absolute()
            .top_0()
            .right_0()
            .bottom_0()
            .w(px(404.0))
            .min_w(px(404.0))
            .max_w(px(404.0))
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(Palette::border())
            .bg(Palette::surface_muted())
            .shadow_lg()
            .occlude()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(Palette::border())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(Palette::foreground())
                                    .child(title),
                            )
                            .child(
                                div()
                                    .mt_1()
                                    .text_size(px(8.5))
                                    .text_color(Palette::faint())
                                    .child("Saved locally in the infrastructure workspace"),
                            ),
                    )
                    .child(
                        div()
                            .id("close-ssh-host-editor-drawer")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(28.0))
                            .rounded_md()
                            .cursor_pointer()
                            .text_size(px(14.0))
                            .text_color(Palette::muted())
                            .hover(|this| {
                                this.bg(Palette::surface_raised())
                                    .text_color(Palette::foreground())
                            })
                            .child("×")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cancel_ssh_host_form(window, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .p_4()
                    .gap_3()
                    .child(form_input("Label", &self.ssh_label))
                    .child(form_input("Hostname", &self.ssh_hostname))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(form_input("Port", &self.ssh_port)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(form_input("Username", &self.ssh_username)),
                            ),
                    )
                    .child(form_input("Folder", &self.ssh_folder))
                    .child(form_input("Tags (comma separated)", &self.ssh_tags))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(9.0))
                                    .text_color(Palette::faint())
                                    .child("Operating system"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_1()
                                    .children(
                                        SSH_HOST_PLATFORM_OPTIONS
                                            .into_iter()
                                            .enumerate()
                                            .map(|(index, option)| {
                                                let selected = option == platform;
                                                div()
                                                    .id(("ssh-platform-option", index))
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .rounded_md()
                                                    .border_1()
                                                    .border_color(if selected {
                                                        ssh_host_platform_color(option)
                                                    } else {
                                                        Palette::border()
                                                    })
                                                    .bg(if selected {
                                                        rgba_opacity(
                                                            ssh_host_platform_color(option),
                                                            0.18,
                                                        )
                                                    } else {
                                                        Palette::background()
                                                    })
                                                    .px_2()
                                                    .py_1()
                                                    .cursor_pointer()
                                                    .text_size(px(8.5))
                                                    .text_color(if selected {
                                                        Palette::foreground()
                                                    } else {
                                                        Palette::muted()
                                                    })
                                                    .child(ssh_host_platform_icon(option))
                                                    .child(ssh_host_platform_editor_label(option))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.ssh_platform = option;
                                                        cx.notify();
                                                    }))
                                            }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("ssh-host-editor-favorite")
                            .flex()
                            .items_center()
                            .justify_between()
                            .rounded_md()
                            .border_1()
                            .border_color(if favorite {
                                rgba_opacity(Palette::warning(), 0.65)
                            } else {
                                Palette::border()
                            })
                            .bg(Palette::background())
                            .px_3()
                            .py_2()
                            .cursor_pointer()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(9.5))
                                            .text_color(Palette::foreground())
                                            .child("Favorite host"),
                                    )
                                    .child(
                                        div()
                                            .mt_1()
                                            .text_size(px(8.0))
                                            .text_color(Palette::faint())
                                            .child("Favorites stay at the top of the host inventory."),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .text_color(if favorite {
                                        Palette::warning()
                                    } else {
                                        Palette::faint()
                                    })
                                    .child(if favorite { "★" } else { "☆" }),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.ssh_favorite = !this.ssh_favorite;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("ssh-host-editor-enhanced")
                            .flex()
                            .items_start()
                            .gap_2()
                            .rounded_md()
                            .border_1()
                            .border_color(if enhanced {
                                Palette::accent()
                            } else {
                                Palette::border()
                            })
                            .bg(if enhanced {
                                rgba_opacity(Palette::accent(), 0.08)
                            } else {
                                Palette::background()
                            })
                            .p_3()
                            .cursor_pointer()
                            .child(
                                div()
                                    .w(px(18.0))
                                    .text_color(if enhanced {
                                        Palette::accent()
                                    } else {
                                        Palette::faint()
                                    })
                                    .child(if enhanced { "✓" } else { "○" }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_size(px(9.5))
                                            .text_color(Palette::foreground())
                                            .child("Enhanced Bash blocks"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(8.0))
                                            .line_height(px(13.0))
                                            .text_color(Palette::muted())
                                            .child(
                                                "Use the ephemeral remote integration for native composer and semantic blocks; unsupported hosts fall back to classic SSH.",
                                            ),
                                    ),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.ssh_enhanced_integration = !this.ssh_enhanced_integration;
                                cx.notify();
                            })),
                    )
                    .when_some(editing_host, |this, host_id| {
                        this.child(
                            div()
                                .id("ssh-host-editor-delete")
                                .mt_2()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_md()
                                .border_1()
                                .border_color(Palette::danger())
                                .bg(if confirming_delete {
                                    Palette::danger()
                                } else {
                                    Palette::danger_soft()
                                })
                                .px_3()
                                .py_2()
                                .cursor_pointer()
                                .text_size(px(9.0))
                                .text_color(if confirming_delete {
                                    Palette::background()
                                } else {
                                    Palette::danger()
                                })
                                .child(if confirming_delete {
                                    "Confirm delete host"
                                } else {
                                    "Delete host"
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.delete_ssh_host(host_id, window, cx);
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(Palette::border())
                    .child(
                        div()
                            .id("cancel-ssh-host-editor")
                            .rounded_md()
                            .border_1()
                            .border_color(Palette::border())
                            .px_3()
                            .py_2()
                            .cursor_pointer()
                            .text_size(px(9.0))
                            .text_color(Palette::muted())
                            .hover(|this| this.bg(Palette::surface_raised()))
                            .child("Cancel")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cancel_ssh_host_form(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("save-ssh-host-editor")
                            .rounded_md()
                            .bg(Palette::accent())
                            .px_4()
                            .py_2()
                            .cursor_pointer()
                            .text_size(px(9.0))
                            .text_color(Palette::background())
                            .hover(|this| this.opacity(0.9))
                            .child(if editing_host.is_some() {
                                "Save changes"
                            } else {
                                "Add host"
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_ssh_host(window, cx);
                            })),
                    ),
            )
    }

    fn render_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.settings_section;
        let search = self.settings_search.read(cx).value().trim().to_lowercase();
        let sections = SettingsSection::ALL
            .into_iter()
            .filter(|(section, label)| {
                search.is_empty() || settings_section_matches(*section, label, &search)
            })
            .collect::<Vec<_>>();
        let content = if search.is_empty() {
            self.render_settings_content(cx)
        } else {
            Self::render_settings_search_results(&search, cx)
        };

        div()
            .flex()
            .flex_1()
            .min_h_0()
            .bg(Palette::background())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(252.0))
                    .h_full()
                    .border_r_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_muted())
                    .p_3()
                    .child(
                        div()
                            .rounded_lg()
                            .bg(Palette::surface())
                            .border_1()
                            .border_color(Palette::border())
                            .px_2()
                            .py_1()
                            .child(Input::new(&self.settings_search).appearance(false)),
                    )
                    .child(
                        div().flex().flex_col().mt_4().gap_1().children(
                            sections
                                .into_iter()
                                .enumerate()
                                .map(|(index, (section, label))| {
                                    let active = section == selected;
                                    div()
                                        .id(("settings-nav", index))
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .h(px(32.0))
                                        .px_2()
                                        .rounded_lg()
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .text_color(if active {
                                            Palette::foreground()
                                        } else {
                                            Palette::muted()
                                        })
                                        .when(active, |this| this.bg(Palette::surface_raised()))
                                        .hover(|this| {
                                            if active {
                                                this
                                            } else {
                                                this.bg(Palette::surface_raised())
                                                    .text_color(Palette::foreground())
                                            }
                                        })
                                        .child(settings_section_icon(section))
                                        .child(label)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.settings_section = section;
                                            this.settings_notice = None;
                                            cx.notify();
                                        }))
                                }),
                        ),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("save-settings-file")
                            .flex()
                            .items_center()
                            .gap_2()
                            .rounded_lg()
                            .px_2()
                            .py_2()
                            .cursor_pointer()
                            .text_size(px(10.5))
                            .text_color(Palette::muted())
                            .hover(|this| {
                                this.bg(Palette::surface_raised())
                                    .text_color(Palette::foreground())
                            })
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(Palette::accent())
                                    .child("</>"),
                            )
                            .child("Save settings file")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_config(window, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_w_0()
                    .overflow_y_scroll()
                    .px_10()
                    .py_8()
                    .child(div().w_full().max_w(px(720.0)).mx_auto().child(content)),
            )
    }

    /// Slim title bar used while Settings owns the window. It keeps the native drag region and
    /// the traffic-light inset but drops the terminal tab pills, so the screen reads as a
    /// dedicated settings page rather than a tab.
    fn render_settings_titlebar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let zoom = self.config.appearance.zoom;
        let inset = traffic_light_inset(window, zoom);
        div()
            .id("settings-titlebar")
            .flex()
            .items_center()
            .w_full()
            .h(px(40.0 * zoom))
            .flex_shrink_0()
            .bg(Palette::background())
            .child(
                div()
                    .id("settings-titlebar-drag")
                    .w(px(inset))
                    .h_full()
                    .flex_shrink_0()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                div()
                    .id("settings-back")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.0 * zoom))
                    .rounded_md()
                    .cursor_pointer()
                    .text_size(px(16.0 * zoom))
                    .text_color(Palette::muted())
                    .hover(|this| {
                        this.bg(Palette::surface_raised())
                            .text_color(Palette::foreground())
                    })
                    .child("‹")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_settings(window, cx);
                    })),
            )
            .child(
                div()
                    .ml_2()
                    .text_size(px(13.0 * zoom))
                    .text_color(Palette::foreground())
                    .child("Settings"),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("settings-titlebar-done")
                    .mr_3()
                    .rounded_md()
                    .bg(Palette::surface_raised())
                    .px_3()
                    .py_1()
                    .cursor_pointer()
                    .text_size(px(10.5 * zoom))
                    .text_color(Palette::muted())
                    .hover(|this| {
                        this.text_color(Palette::foreground())
                            .bg(Palette::surface())
                    })
                    .child("Done")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_settings(window, cx);
                    })),
            )
            .into_any_element()
    }

    /// Rex-style typography block: font chooser, the four compact controls and a live terminal
    /// preview drawn with the active theme and the configured monospace face.
    fn render_terminal_typography(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let family = self.config.terminal.resolved_font_family().to_owned();
        div()
            .flex()
            .flex_col()
            .w_full()
            .child(
                div()
                    .px_4()
                    .pt_3()
                    .pb_1()
                    .text_size(px(10.0))
                    .text_color(Palette::muted())
                    .child("Typography"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(Palette::border())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.5))
                            .text_color(Palette::foreground())
                            .child("Terminal font"),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(11.0))
                            .text_color(Palette::muted())
                            .child(family),
                    )
                    .child(settings_action_button(
                        "terminal-font-family-picker",
                        "Choose…",
                        false,
                        cx.listener(|this, _, window, cx| {
                            this.terminal_font_picker_open = !this.terminal_font_picker_open;
                            this.terminal_font_picker_index = 0;
                            if this.terminal_font_picker_open {
                                this.terminal_font_search
                                    .update(cx, |input, cx| input.focus(window, cx));
                            }
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(Palette::border())
                    .child(typography_column(
                        "Font style",
                        div()
                            .text_size(px(10.5))
                            .text_color(Palette::foreground())
                            .child("Regular")
                            .into_any_element(),
                    ))
                    .child(typography_column(
                        "Font size",
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(9.0))
                                    .text_color(Palette::muted())
                                    .child("Aa"),
                            )
                            .child(tiny_step_button(
                                "terminal-font-size-minus",
                                "−",
                                cx.listener(|this, _, window, cx| {
                                    this.config.terminal.font_size =
                                        (this.config.terminal.font_size - 1.0).clamp(8.0, 24.0);
                                    this.config.appearance.typography_customized = true;
                                    this.save_config(window, cx);
                                }),
                            ))
                            .child(
                                div()
                                    .min_w(px(34.0))
                                    .text_size(px(10.5))
                                    .text_color(Palette::foreground())
                                    .child(format!("{:.0}", self.config.terminal.font_size)),
                            )
                            .child(tiny_step_button(
                                "terminal-font-size-plus",
                                "+",
                                cx.listener(|this, _, window, cx| {
                                    this.config.terminal.font_size =
                                        (this.config.terminal.font_size + 1.0).clamp(8.0, 24.0);
                                    this.config.appearance.typography_customized = true;
                                    this.save_config(window, cx);
                                }),
                            ))
                            .into_any_element(),
                    ))
                    .child(typography_column(
                        "Weight",
                        div()
                            .text_size(px(10.5))
                            .text_color(Palette::muted())
                            .child("400")
                            .into_any_element(),
                    ))
                    .child(typography_column(
                        "Line height",
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(tiny_step_button(
                                "terminal-line-height-minus",
                                "−",
                                cx.listener(|this, _, window, cx| {
                                    let value = step_terminal_line_height(
                                        this.config.terminal.line_height,
                                        -1,
                                    );
                                    this.config.terminal.line_height = value;
                                    set_input_value(
                                        &this.terminal_line_height_input,
                                        format!("{value:.2}"),
                                        window,
                                        cx,
                                    );
                                    this.save_config(window, cx);
                                }),
                            ))
                            .child(
                                div()
                                    .w(px(52.0))
                                    .capture_key_down(cx.listener(
                                        |this, event: &KeyDownEvent, window, cx| {
                                            if event.keystroke.key.eq_ignore_ascii_case("escape") {
                                                set_input_value(
                                                    &this.terminal_line_height_input,
                                                    format!(
                                                        "{:.2}",
                                                        this.config.terminal.line_height
                                                    ),
                                                    window,
                                                    cx,
                                                );
                                                this.settings_notice = None;
                                                cx.stop_propagation();
                                                cx.notify();
                                            }
                                        },
                                    ))
                                    .child(Input::new(&self.terminal_line_height_input)),
                            )
                            .child(tiny_step_button(
                                "terminal-line-height-plus",
                                "+",
                                cx.listener(|this, _, window, cx| {
                                    let value = step_terminal_line_height(
                                        this.config.terminal.line_height,
                                        1,
                                    );
                                    this.config.terminal.line_height = value;
                                    set_input_value(
                                        &this.terminal_line_height_input,
                                        format!("{value:.2}"),
                                        window,
                                        cx,
                                    );
                                    this.save_config(window, cx);
                                }),
                            ))
                            .child(
                                div()
                                    .id("terminal-line-height-reset")
                                    .cursor_pointer()
                                    .rounded_sm()
                                    .px_1()
                                    .text_size(px(12.0))
                                    .text_color(Palette::faint())
                                    .hover(|this| this.text_color(Palette::foreground()))
                                    .child("↺")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.config.terminal.line_height =
                                            TERMINAL_LINE_HEIGHT_DEFAULT;
                                        set_input_value(
                                            &this.terminal_line_height_input,
                                            format!("{TERMINAL_LINE_HEIGHT_DEFAULT:.2}"),
                                            window,
                                            cx,
                                        );
                                        this.save_config(window, cx);
                                    })),
                            )
                            .into_any_element(),
                    )),
            )
            .child(terminal_text_preview(&self.config))
            .into_any_element()
    }

    /// One horizontal theme rail, modelled on Rex's Themes page: large live preview cards,
    /// the active theme ringed in the accent colour, a name under each card and a horizontal
    /// scrollbar. Selecting a card writes the matching Dark/Light slot and applies it when it is
    /// the resolved appearance.
    fn render_theme_rail(&mut self, dark: bool, cx: &mut Context<Self>) -> AnyElement {
        let appearance = if dark {
            nexus_domain::theme::ThemeAppearance::Dark
        } else {
            nexus_domain::theme::ThemeAppearance::Light
        };
        let current = if dark {
            self.config.appearance.dark_theme.clone()
        } else {
            self.config.appearance.light_theme.clone()
        };
        let active = nexus_domain::theme::active_theme_appearance() == appearance;
        let scroll = if dark {
            self.theme_dark_scroll.clone()
        } else {
            self.theme_light_scroll.clone()
        };
        let default_key = if dark {
            nexus_domain::theme::DEFAULT_DARK_THEME
        } else {
            nexus_domain::theme::DEFAULT_LIGHT_THEME
        };
        let mut themes = nexus_domain::theme::theme_list()
            .iter()
            .copied()
            .filter(|theme| theme.appearance == appearance)
            .collect::<Vec<_>>();
        // Default first (Rex shows Merino as the first card), Rex themes alphabetically, then
        // the three compatibility palettes at the end of the rail.
        themes.sort_by(|a, b| {
            let rank = |theme: &nexus_domain::theme::Theme| {
                if theme.key == default_key {
                    0
                } else if matches!(theme.key, "nexus-eva-dim" | "horizon" | "horizon-bright") {
                    2
                } else {
                    1
                }
            };
            rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(b.name))
        });
        let cards = themes.into_iter().map(|theme| {
            let key = theme.key;
            let selected = key == current;
            let background = crate::theme::domain_color(theme.terminal_background);
            let border = crate::theme::domain_color(theme.ui.border);
            let foreground = crate::theme::domain_color(theme.terminal_foreground);
            let accent = crate::theme::domain_color(theme.terminal_cursor);
            let thumbnail = crate::theme::domain_color(theme.ui.surface);
            div()
                .id(SharedString::from(format!(
                    "theme-card-{}-{key}",
                    if dark { "dark" } else { "light" }
                )))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .w(px(148.0))
                .gap_1()
                .cursor_pointer()
                .child(
                    div()
                        .rounded(px(12.0))
                        .p(px(1.5))
                        .bg(if selected {
                            Palette::accent()
                        } else {
                            gpui::rgba(0x0000_0000)
                        })
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .rounded(px(10.0))
                                .border_1()
                                .border_color(border)
                                .bg(background)
                                .p_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_size(px(20.0))
                                                .text_color(foreground)
                                                .child("Aa"),
                                        )
                                        .child(div().flex_1())
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .w(px(46.0))
                                                .h(px(24.0))
                                                .px_1()
                                                .rounded(px(5.0))
                                                .border_1()
                                                .border_color(border)
                                                .bg(thumbnail)
                                                .child(
                                                    div()
                                                        .text_size(px(6.5))
                                                        .text_color(foreground)
                                                        .child("~/ "),
                                                )
                                                .child(
                                                    div()
                                                        .w(px(2.0))
                                                        .h(px(10.0))
                                                        .rounded_full()
                                                        .bg(accent),
                                                ),
                                        ),
                                )
                                .child(div().mt_2().flex().gap(px(2.0)).children(
                                    (0usize..10).map(|index| {
                                        div()
                                            .size(px(6.0))
                                            .rounded_full()
                                            .bg(crate::theme::domain_color(theme.ansi[index]))
                                    }),
                                )),
                        ),
                )
                .child(
                    div()
                        .px_1()
                        .text_size(px(9.5))
                        .text_color(if selected {
                            Palette::accent()
                        } else {
                            Palette::muted()
                        })
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(theme.name),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select_theme_key(key, window, cx);
                }))
        });
        div()
            .flex()
            .flex_col()
            .w_full()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(Palette::border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .mb_2()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(Palette::foreground())
                            .child(if dark { "Dark Mode" } else { "Light Mode" }),
                    )
                    .when(active, |this| {
                        this.child(
                            div()
                                .text_size(px(9.5))
                                .text_color(Palette::accent())
                                .child("— Active"),
                        )
                    }),
            )
            .child(
                div()
                    .id(if dark {
                        "theme-rail-dark"
                    } else {
                        "theme-rail-light"
                    })
                    .flex()
                    .gap_3()
                    .pb_2()
                    .track_scroll(&scroll)
                    .overflow_x_scrollbar()
                    .children(cards),
            )
            .child(
                Scrollbar::horizontal(&scroll)
                    .id(if dark {
                        "theme-rail-dark-scrollbar"
                    } else {
                        "theme-rail-light-scrollbar"
                    })
                    .mode(ScrollbarMode::Always),
            )
            .into_any_element()
    }

    fn render_settings_search_results(search: &str, cx: &mut Context<Self>) -> AnyElement {
        let results = SETTINGS_SEARCH_ENTRIES
            .iter()
            .copied()
            .filter(|entry| settings_entry_matches(*entry, search))
            .collect::<Vec<_>>();
        let count = results.len();
        div()
            .flex()
            .flex_col()
            .child(section_title("Search settings"))
            .child(
                div()
                    .mt_2()
                    .mb_5()
                    .text_size(px(10.5))
                    .text_color(Palette::faint())
                    .child(format!(
                        "{count} matching setting{} across all sections",
                        if count == 1 { "" } else { "s" }
                    )),
            )
            .when(results.is_empty(), |this| {
                this.child(
                    div()
                        .rounded_lg()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::surface())
                        .p_5()
                        .text_size(px(11.0))
                        .text_color(Palette::muted())
                        .child("No setting name or description matches this query."),
                )
            })
            .children(results.into_iter().enumerate().map(|(index, entry)| {
                div()
                    .id(("settings-search-result", index))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .mb_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(Palette::accent())
                    .bg(Palette::accent_soft())
                    .px_4()
                    .py_3()
                    .cursor_pointer()
                    .hover(|this| this.bg(Palette::surface_raised()))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(Palette::accent())
                                    .child(entry.title),
                            )
                            .child(
                                div()
                                    .mt_1()
                                    .text_size(px(9.5))
                                    .text_color(Palette::muted())
                                    .child(entry.keywords),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .rounded_md()
                            .bg(Palette::surface())
                            .px_2()
                            .py_1()
                            .text_size(px(9.5))
                            .text_color(Palette::foreground())
                            .child(entry.section.title()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_section = entry.section;
                        this.settings_notice = Some(format!(
                            "Selected {} · clear the search field to edit it in context.",
                            entry.title
                        ));
                        cx.notify();
                    }))
            }))
            .into_any_element()
    }

    fn render_settings_content(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let section = self.settings_section;
        let heading = div().child(section_title(section.title())).child(
            div()
                .mt_1()
                .mb_5()
                .max_w(px(620.0))
                .text_size(px(11.0))
                .text_color(Palette::muted())
                .child(settings_section_description(section)),
        );
        // Rows are appended to this card by every section below, so the existing 11 sections
        // share one Rex-style grouped surface without repeating the container in each arm.
        let header = div()
            .flex()
            .flex_col()
            .w_full()
            .rounded_xl()
            .border_1()
            .border_color(Palette::border())
            .bg(Palette::surface())
            .p_1();

        let ai_profiles = self.config.ai.providers.clone();
        let chat_provider_label =
            ai_provider_selection_label(self.config.ai.chat_provider_id.as_deref(), &ai_profiles);
        let cactus_provider_label = ai_provider_selection_label(
            self.config.ai.cactus_fallback_provider_id.as_deref(),
            &ai_profiles,
        );
        let chat_provider_id = self.config.ai.chat_provider_id.clone();
        let cactus_provider_id = self.config.ai.cactus_fallback_provider_id.clone();

        let page = match section {
            SettingsSection::General => header
                .when(cfg!(feature = "mascot"), |this| {
                    this.child(toggle_row(
                        "Show Nexus mascot",
                        "Display the compact assistant status projection in the title bar.",
                        self.config.mascot.enabled,
                        "general-mascot-toggle",
                        cx.listener(|this, _, window, cx| {
                            this.config.mascot.enabled = !this.config.mascot.enabled;
                            this.ensure_mascot_clock(window, cx);
                            this.save_config(window, cx);
                        }),
                    ))
                    .child(toggle_row(
                        "Animate mascot",
                        "Use the bounded TOML frame sequence with a low refresh budget.",
                        self.config.mascot.animation,
                        "general-mascot-animation-toggle",
                        cx.listener(|this, _, window, cx| {
                            this.config.mascot.animation = !this.config.mascot.animation;
                            this.ensure_mascot_clock(window, cx);
                            this.save_config(window, cx);
                        }),
                    ))
                })
                .child(toggle_row(
                    "Reduced motion",
                    "Keep status poses static and disable decorative animation.",
                    self.config.appearance.reduced_motion,
                    "general-reduced-motion-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.appearance.reduced_motion =
                            !this.config.appearance.reduced_motion;
                        this.ensure_mascot_clock(window, cx);
                        this.save_config(window, cx);
                    }),
                ))
                .child(setting_value_row(
                    "Update channel",
                    format!(
                        "{} · {}",
                        self.config.updates.channel,
                        match self.config.updates.policy {
                            UpdatePolicy::Manual => "manual checks",
                            UpdatePolicy::Notify => "notify only",
                        }
                    ),
                ))
                .child(setting_value_row(
                    "Install mode",
                    update_install_mode_label(self.install_mode),
                ))
                .child(setting_value_row(
                    "Updater foundation",
                    if self.config.updates.manifest_url.is_empty() {
                        "No signed release endpoint configured · self-update disabled".to_owned()
                    } else {
                        "Release endpoint configured · apply still requires verified installer".to_owned()
                    },
                ))
                .child(running_command_layout_row(
                    self.config.terminal.running_command_presentation,
                    cx.listener(|this, _, window, cx| {
                        this.config.terminal.running_command_presentation =
                            RunningCommandPresentation::PersistentComposer;
                        this.save_config(window, cx);
                    }),
                    cx.listener(|this, _, window, cx| {
                        this.config.terminal.running_command_presentation =
                            RunningCommandPresentation::WarpLike;
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "Context Omnibox",
                    "Keep Shell and Workspace Search as explicit modes with separate drafts.",
                    self.config.omnibox.enabled,
                    "general-omnibox-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.omnibox.enabled = !this.config.omnibox.enabled;
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "Workspace Search",
                    "Enable bounded live project search with ripgrep and a Rust fallback.",
                    self.config.workspace_search.enabled,
                    "general-workspace-search-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.workspace_search.enabled = !this.config.workspace_search.enabled;
                        this.save_config(window, cx);
                    }),
                ))
                .when(cfg!(feature = "skills"), |this| {
                    this.child(toggle_row(
                        "Skills and mini-apps",
                        "Enable trusted-local Luau packages and the /skill launcher.",
                        self.config.skills.enabled,
                        "general-skills-toggle",
                        cx.listener(|this, _, window, cx| {
                            this.config.skills.enabled = !this.config.skills.enabled;
                            this.settings_notice = Some(
                                "Skills setting saved; new and reopened terminal tabs use the updated runtime state."
                                    .to_owned(),
                            );
                            this.save_config(window, cx);
                        }),
                    ))
                    .child(toggle_row(
                        "Mini-app completion blocks",
                        "After /skill finishes, keep its panel and also append stdout, logs, warnings, and headings as a completed block in the active terminal timeline.",
                        self.config.skills.emit_completion_block,
                        "general-skill-result-block-toggle",
                        cx.listener(|this, _, window, cx| {
                            this.config.skills.emit_completion_block =
                                !this.config.skills.emit_completion_block;
                            this.settings_notice = Some(
                                "Mini-app completion block preference saved and applied to open terminal tabs."
                                    .to_owned(),
                            );
                            this.save_config(window, cx);
                        }),
                    ))
                })
                .child(toggle_row(
                    "Reopen closed sessions",
                    "Keep bounded session metadata for Cmd+Shift+T; processes are always recreated.",
                    self.config.session_archive.enabled,
                    "general-session-archive-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.session_archive.enabled = !this.config.session_archive.enabled;
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "Read-only MCP server",
                    "Expose only explicitly granted local context through the stdio bridge. Restart Nexus after changing this setting.",
                    self.config.mcp.server.enabled,
                    "general-mcp-server-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.mcp.server.enabled = !this.config.mcp.server.enabled;
                        this.settings_notice = Some("MCP server setting saved; restart Nexus to apply it.".to_owned());
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "MCP command history",
                    "Grant the local MCP profile read-only access to redacted user command history.",
                    self.config.mcp.server.allow_command_history,
                    "general-mcp-history-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.mcp.server.allow_command_history =
                            !this.config.mcp.server.allow_command_history;
                        this.settings_notice = Some(
                            "MCP data-class grant saved; restart Nexus to apply it.".to_owned(),
                        );
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "MCP workspace search",
                    "Grant bounded read-only search inside the active Project Workspace.",
                    self.config.mcp.server.allow_workspace_search,
                    "general-mcp-search-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.mcp.server.allow_workspace_search =
                            !this.config.mcp.server.allow_workspace_search;
                        this.settings_notice = Some(
                            "MCP data-class grant saved; restart Nexus to apply it.".to_owned(),
                        );
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "MCP failure summaries",
                    "Grant access to the latest failed user command metadata; raw scrollback remains unavailable.",
                    self.config.mcp.server.allow_failure_summary,
                    "general-mcp-failure-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.mcp.server.allow_failure_summary =
                            !this.config.mcp.server.allow_failure_summary;
                        this.settings_notice = Some(
                            "MCP data-class grant saved; restart Nexus to apply it.".to_owned(),
                        );
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "MCP absolute paths",
                    "Expose absolute local paths instead of workspace-relative or basename-only context.",
                    self.config.mcp.server.disclose_absolute_paths,
                    "general-mcp-absolute-paths-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.mcp.server.disclose_absolute_paths =
                            !this.config.mcp.server.disclose_absolute_paths;
                        this.settings_notice = Some(
                            "MCP path disclosure grant saved; restart Nexus to apply it.".to_owned(),
                        );
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "MCP host labels",
                    "Expose SSH host identifiers in active-context metadata. Disabled keeps host and connection identifiers redacted.",
                    self.config.mcp.server.disclose_host_labels,
                    "general-mcp-host-labels-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.mcp.server.disclose_host_labels =
                            !this.config.mcp.server.disclose_host_labels;
                        this.settings_notice = Some(
                            "MCP host-label disclosure grant saved; restart Nexus to apply it."
                                .to_owned(),
                        );
                        this.save_config(window, cx);
                    }),
                ))
                .child(setting_value_row(
                    "MCP protocol baseline",
                    format!("{} · local stdio · read-only", self.config.mcp.server.protocol_baseline),
                ))
                .child(setting_value_row(
                    "Mascot frame asset",
                    "assets/mascot/nexus-mascot.toml".to_owned(),
                )),
            SettingsSection::Terminal => header
                .child(self.render_terminal_typography(cx))
                .child(toggle_row(
                    "Smooth scrolling",
                    "Move through terminal history by pixels instead of whole lines. Off keeps Rex-style line scrolling with momentum.",
                    self.config.terminal.scroll_mode == nexus_domain::config::ScrollMode::Smooth,
                    "terminal-smooth-scroll-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.terminal.scroll_mode =
                            if this.config.terminal.scroll_mode
                                == nexus_domain::config::ScrollMode::Smooth
                            {
                                nexus_domain::config::ScrollMode::Line
                            } else {
                                nexus_domain::config::ScrollMode::Smooth
                            };
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "libghostty-vt engine",
                    "Use the libghostty-vt backend for new panes. This build reports whether the C library was linked; NEXUS_VT_ENGINE=alacritty is the support kill switch. Existing panes keep their engine.",
                    self.config.terminal.vt_engine == VtEngineKind::Ghostty,
                    "terminal-vt-engine-toggle",
                    cx.listener(|this, _, window, cx| {
                        if !cfg!(feature = "vt-ghostty") {
                            this.settings_notice = Some(
                                "This build did not link libghostty-vt; rebuild with the vt-ghostty feature."
                                    .to_owned(),
                            );
                            cx.notify();
                            return;
                        }
                        this.config.terminal.vt_engine =
                            if this.config.terminal.vt_engine == VtEngineKind::Ghostty {
                                VtEngineKind::Alacritty
                            } else {
                                VtEngineKind::Ghostty
                            };
                        this.config.terminal.vt_engine_explicit = true;
                        this.save_config(window, cx);
                    }),
                ))
                .child(setting_value_row(
                    "Scrollback",
                    format!(
                        "{} logical lines · {} MiB estimated ceiling",
                        self.config.terminal.scrollback_lines,
                        self.config.terminal.scrollback_max_estimated_mib
                    ),
                ))
                .child(setting_value_row("TERM", self.config.terminal.term.clone()))
                .child(toggle_row(
                    "Blink cursor",
                    "Animate the terminal cursor while the pane owns keyboard focus.",
                    self.config.terminal.cursor_blink,
                    "terminal-cursor-blink-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.terminal.cursor_blink = !this.config.terminal.cursor_blink;
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "Block syntax selector",
                    "Show the optional text/Bash/Python presentation selector in block headers. Disabled keeps the virtualized hot path compact.",
                    self.config.blocks.show_syntax_selector,
                    "terminal-block-syntax-selector-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.blocks.show_syntax_selector =
                            !this.config.blocks.show_syntax_selector;
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "Restore SSH welcome",
                    "Replay the captured SSH login banner as a forced welcome block on connect. Disabled keeps classic blocks without welcome restoration.",
                    self.config.ssh.restore_welcome_blocks,
                    "terminal-ssh-welcome-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.ssh.restore_welcome_blocks =
                            !this.config.ssh.restore_welcome_blocks;
                        this.settings_notice = Some(
                            "SSH welcome setting saved; new connections use the updated behavior."
                                .to_owned(),
                        );
                        this.save_config(window, cx);
                    }),
                )),
            SettingsSection::ShellIntegration => {
                let integration_pending = self.pending_integration_plan.is_some();
                header
                    .child(toggle_row(
                        "Enable semantic blocks",
                        "Use the versioned OSC 133/7/633 integration for command boundaries and CWD.",
                        self.config.shell.integration_enabled,
                        "integration-toggle",
                        cx.listener(|this, _, window, cx| {
                            this.config.shell.integration_enabled =
                                !this.config.shell.integration_enabled;
                            this.save_config(window, cx);
                        }),
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .mt_4()
                            .child(settings_action_button(
                                "install-integration",
                                if integration_pending {
                                    "Confirm installation"
                                } else {
                                    "Preview installation"
                                },
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.install_shell_integration(cx);
                                }),
                            ))
                            .when(integration_pending, |this| {
                                this.child(settings_action_button(
                                    "cancel-integration",
                                    "Cancel",
                                    false,
                                    cx.listener(|this, _, _, cx| {
                                        this.cancel_shell_integration(cx);
                                    }),
                                ))
                            })
                            .child(settings_action_button(
                                "uninstall-integration",
                                "Uninstall",
                                true,
                                cx.listener(|this, _, _, cx| {
                                    this.uninstall_shell_integration(cx);
                                }),
                            )),
                    )
            }
            SettingsSection::Appearance => header
                .child(appearance_mode_row(
                    self.config.appearance.appearance_mode,
                    cx.listener(|this, _, window, cx| {
                        this.set_appearance_mode(
                            nexus_domain::config::AppearanceMode::System,
                            window,
                            cx,
                        );
                    }),
                    cx.listener(|this, _, window, cx| {
                        this.set_appearance_mode(
                            nexus_domain::config::AppearanceMode::Light,
                            window,
                            cx,
                        );
                    }),
                    cx.listener(|this, _, window, cx| {
                        this.set_appearance_mode(
                            nexus_domain::config::AppearanceMode::Dark,
                            window,
                            cx,
                        );
                    }),
                ))
                .child(setting_choice_row(
                    "Interface font",
                    self.config.appearance.resolved_ui_font_family().to_owned(),
                    "ui-font-family-cycle",
                    cx.listener(|this, _, window, cx| {
                        this.config.appearance.ui_font_family = next_font_family(
                            this.config.appearance.resolved_ui_font_family(),
                            UI_FONT_CHOICES,
                        );
                        this.config.appearance.typography_customized = true;
                        this.save_config(window, cx);
                    }),
                ))
                .child(setting_stepper_row(
                    "Interface font size",
                    format!("{:.1} px", self.config.appearance.ui_font_size),
                    "ui-font-size-minus",
                    "ui-font-size-plus",
                    cx.listener(|this, _, window, cx| {
                        this.config.appearance.ui_font_size =
                            (this.config.appearance.ui_font_size - 1.0).clamp(8.0, 24.0);
                        this.config.appearance.typography_customized = true;
                        this.save_config(window, cx);
                    }),
                    cx.listener(|this, _, window, cx| {
                        this.config.appearance.ui_font_size =
                            (this.config.appearance.ui_font_size + 1.0).clamp(8.0, 24.0);
                        this.config.appearance.typography_customized = true;
                        this.save_config(window, cx);
                    }),
                ))
                .child(setting_stepper_row(
                    "Window zoom",
                    format!("{:.0}%", self.config.appearance.zoom * 100.0),
                    "window-zoom-minus",
                    "window-zoom-plus",
                    cx.listener(|this, _, window, cx| {
                        this.adjust_text_size(-0.05, window, cx);
                    }),
                    cx.listener(|this, _, window, cx| {
                        this.adjust_text_size(0.05, window, cx);
                    }),
                ))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .px_4()
                        .py_2()
                        .border_b_1()
                        .border_color(Palette::border())
                        .child(settings_action_button(
                            "window-zoom-reset",
                            "Reset zoom",
                            false,
                            cx.listener(|this, _, window, cx| {
                                this.config.appearance.zoom = 1.0;
                                this.save_config(window, cx);
                            }),
                        )),
                )
                .child(toggle_row(
                    "Vertical tabs",
                    "Use a resizable left tab rail. The terminal and composers shrink to make room.",
                    self.config.appearance.vertical_tabs,
                    "vertical-tabs-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.appearance.vertical_tabs =
                            !this.config.appearance.vertical_tabs;
                        this.save_config(window, cx);
                    }),
                ))
                .child(setting_value_row(
                    "Window close behavior",
                    "Keep in Dock; reopen on Dock click".to_owned(),
                )),
            SettingsSection::Themes => header
                .child(self.render_theme_rail(false, cx))
                .child(self.render_theme_rail(true, cx)),
            SettingsSection::Ergonomics => header
                .child(toggle_row(
                    "Enable ergonomics layer",
                    "Native history, completion, file picker, syntax and Git context.",
                    self.config.ergonomics.enabled,
                    "ergonomics-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.ergonomics.enabled = !this.config.ergonomics.enabled;
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "Inline suggestions",
                    "Use local history and completion results as non-executing ghost text.",
                    self.config.ergonomics.autosuggestions.enabled,
                    "suggestions-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.ergonomics.autosuggestions.enabled =
                            !this.config.ergonomics.autosuggestions.enabled;
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "Contextual next command",
                    "Predict the next command locally from matching command transitions; no server AI is used.",
                    self.config.ergonomics.autosuggestions.contextual_next_command,
                    "contextual-next-command-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.ergonomics.autosuggestions.contextual_next_command =
                            !this.config.ergonomics.autosuggestions.contextual_next_command;
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "Git context",
                    "Show repository branch and dirty counts above the command editor.",
                    self.config.ergonomics.git.enabled,
                    "git-context-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.ergonomics.git.enabled = !this.config.ergonomics.git.enabled;
                        this.save_config(window, cx);
                    }),
                )),
            SettingsSection::ReviewSearch => header
                .child(toggle_row(
                    "Git Diff Viewer",
                    "Open local staged, unstaged and untracked changes from the +− chip.",
                    self.config.git_review.enabled,
                    "git-review-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.git_review.enabled = !this.config.git_review.enabled;
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "Word-level differences",
                    "Highlight bounded intra-line edits in addition to line-level colors.",
                    self.config.git_review.word_diff,
                    "git-word-diff-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.git_review.word_diff = !this.config.git_review.word_diff;
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "Search file preview",
                    "Show the bounded file preview pane after choosing a Workspace Search result.",
                    self.config.workspace_search.show_preview,
                    "workspace-search-preview-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.workspace_search.show_preview =
                            !this.config.workspace_search.show_preview;
                        this.save_config(window, cx);
                    }),
                )),
            SettingsSection::Ai => header
                .child(toggle_row(
                    "AI assistance",
                    "Enable the native Ask/Analyze panel. Provider requests are still explicit.",
                    self.config.ai.enabled,
                    "ai-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.ai.enabled = !this.config.ai.enabled;
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "Cactus command tips",
                    "Use the bundled local Cactus/Needle pipeline for non-executing command recommendations.",
                    self.config.ergonomics.autosuggestions.intent_tip.enabled,
                    "cactus-tips-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.ergonomics.autosuggestions.intent_tip.enabled =
                            !this.config.ergonomics.autosuggestions.intent_tip.enabled;
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "Show Ctrl+Y Cactus hint",
                    "Show the explicit Cactus shortcut in the command editor footer.",
                    self.config.ergonomics.autosuggestions.intent_tip.show_shortcut_hint,
                    "cactus-shortcut-hint-toggle",
                    cx.listener(|this, _, window, cx| {
                        let setting = &mut this.config.ergonomics.autosuggestions.intent_tip;
                        setting.show_shortcut_hint = !setting.show_shortcut_hint;
                        this.save_config(window, cx);
                    }),
                ))
                .child(toggle_row(
                    "Cactus online fallback",
                    "Only an explicit Ctrl+Y request may use the selected LLM when the local pipeline has no confident command. Automatic tips remain local-only.",
                    self.config.ergonomics.autosuggestions.intent_tip.online_fallback_enabled,
                    "cactus-online-fallback-toggle",
                    cx.listener(|this, _, window, cx| {
                        let setting = &mut this.config.ergonomics.autosuggestions.intent_tip;
                        setting.online_fallback_enabled = !setting.online_fallback_enabled;
                        this.save_config(window, cx);
                    }),
                ))
                .child(
                    div()
                        .mt_4()
                        .rounded_lg()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::surface())
                        .p_5()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(Palette::foreground())
                                        .child("LLM providers"),
                                )
                                .child(settings_action_button(
                                    "settings-add-ai-provider",
                                    if self.ai_provider_form_open {
                                        "Cancel"
                                    } else {
                                        "Add provider"
                                    },
                                    false,
                                    cx.listener(|this, _, window, cx| {
                                        this.open_ai_provider_form(window, cx);
                                    }),
                                )),
                        )
                        .when(ai_profiles.is_empty(), |this| {
                            this.child(
                                div()
                                    .rounded_md()
                                    .bg(Palette::background())
                                    .px_3()
                                    .py_2()
                                    .text_size(px(9.5))
                                    .text_color(Palette::muted())
                                    .child("No providers added. Main chat and online Cactus fallback can remain unselected."),
                            )
                        })
                        .children(ai_profiles.into_iter().enumerate().map(|(index, profile)| {
                            let provider_id = profile.id.clone();
                            let provider_id_for_chat = provider_id.clone();
                            let provider_id_for_cactus = provider_id.clone();
                            let provider_id_for_remove = provider_id.clone();
                            let used_for_chat = chat_provider_id.as_deref() == Some(provider_id.as_str());
                            let used_for_cactus =
                                cactus_provider_id.as_deref() == Some(provider_id.as_str());
                            div()
                                .id(("ai-provider-row", index))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .rounded_md()
                                .border_1()
                                .border_color(Palette::border())
                                .bg(Palette::background())
                                .px_3()
                                .py_2()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(Palette::foreground())
                                                .child(profile.name),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(8.5))
                                                .text_color(Palette::muted())
                                                .child(format!(
                                                    "{} · {}",
                                                    profile.kind.label(),
                                                    profile.model
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(settings_action_button(
                                            ("assign-chat-provider", index),
                                            if used_for_chat { "Main ✓" } else { "Use for Main" },
                                            false,
                                            cx.listener(move |this, _, window, cx| {
                                                this.set_chat_provider(
                                                    Some(provider_id_for_chat.clone()),
                                                    window,
                                                    cx,
                                                );
                                            }),
                                        ))
                                        .child(settings_action_button(
                                            ("assign-cactus-provider", index),
                                            if used_for_cactus {
                                                "Cactus ✓"
                                            } else {
                                                "Use for Cactus"
                                            },
                                            false,
                                            cx.listener(move |this, _, window, cx| {
                                                this.set_cactus_provider(
                                                    Some(provider_id_for_cactus.clone()),
                                                    window,
                                                    cx,
                                                );
                                            }),
                                        ))
                                        .child(settings_action_button(
                                            ("remove-ai-provider", index),
                                            "Remove",
                                            false,
                                            cx.listener(move |this, _, window, cx| {
                                                this.remove_ai_provider(
                                                    &provider_id_for_remove,
                                                    window,
                                                    cx,
                                                );
                                            }),
                                        )),
                                )
                        }))
                        .when(self.ai_provider_form_open, |this| {
                            this.child(
                                div()
                                    .mt_2()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(Palette::accent())
                                    .bg(Palette::accent_soft())
                                    .p_3()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .text_color(Palette::foreground())
                                                    .child("New provider"),
                                            )
                                            .child(settings_action_button(
                                                "settings-cycle-ai-provider-kind",
                                                self.ai_provider_kind.label(),
                                                false,
                                                cx.listener(|this, _, window, cx| {
                                                    this.cycle_ai_provider_form_kind(window, cx);
                                                }),
                                            )),
                                    )
                                    .child(form_input("Name", &self.ai_provider_name))
                                    .child(form_input("Model ID", &self.ai_model))
                                    .when(
                                        self.ai_provider_kind
                                            == AiProviderProfileKind::OpenAiCompatible,
                                        |this| {
                                            this.child(form_input(
                                                "Base endpoint",
                                                &self.ai_endpoint,
                                            ))
                                        },
                                    )
                                    .child(form_input(
                                        "API key · encrypted local store",
                                        &self.ai_api_key,
                                    ))
                                    .child(
                                        div()
                                            .text_size(px(8.5))
                                            .text_color(Palette::muted())
                                            .child("Stored outside config with app-local encryption and private file permissions; no macOS Keychain prompt."),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .justify_end()
                                            .child(settings_action_button(
                                                "settings-save-ai-provider",
                                                "Save provider",
                                                false,
                                                cx.listener(|this, _, window, cx| {
                                                    this.save_ai_provider(window, cx);
                                                }),
                                            )),
                                    ),
                            )
                        })
                        .child(
                            div()
                                .mt_2()
                                .rounded_md()
                                .bg(Palette::surface_muted())
                                .px_3()
                                .py_2()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child("Provider routing")
                                        .child(
                                            div()
                                                .text_size(px(8.5))
                                                .text_color(Palette::muted())
                                                .child(format!(
                                                    "Main: {chat_provider_label} · Cactus: {cactus_provider_label}"
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .when(self.config.ai.chat_provider_id.is_some(), |this| {
                                            this.child(settings_action_button(
                                                "clear-chat-provider",
                                                "Clear Main",
                                                false,
                                                cx.listener(|this, _, window, cx| {
                                                    this.set_chat_provider(None, window, cx);
                                                }),
                                            ))
                                        })
                                        .when(
                                            self.config.ai.cactus_fallback_provider_id.is_some(),
                                            |this| {
                                                this.child(settings_action_button(
                                                    "clear-cactus-provider",
                                                    "Clear Cactus",
                                                    false,
                                                    cx.listener(|this, _, window, cx| {
                                                        this.set_cactus_provider(None, window, cx);
                                                    }),
                                                ))
                                            },
                                        ),
                                ),
                        )
                        .child(form_textarea(
                            "System prompt · main assistant only",
                            &self.ai_system_prompt,
                        ))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .child(settings_action_button(
                                    "settings-save-ai-system-prompt",
                                    "Save system prompt",
                                    false,
                                    cx.listener(|this, _, window, cx| {
                                        this.save_ai_system_prompt(window, cx);
                                    }),
                                )),
                        ),
                ),
            SettingsSection::HistoryPrivacy => header
                .child(toggle_row(
                    "Local command history",
                    "Persist command metadata locally for history search and suggestions.",
                    self.config.ergonomics.history.enabled,
                    "history-toggle",
                    cx.listener(|this, _, window, cx| {
                        this.config.ergonomics.history.enabled =
                            !this.config.ergonomics.history.enabled;
                        let _ = this
                            .services
                            .history
                            .set_paused(!this.config.ergonomics.history.enabled);
                        this.save_config(window, cx);
                    }),
                ))
                .child(setting_value_row(
                    "History database cap",
                    format!("{} MiB", self.config.ergonomics.history.max_database_mib),
                ))
                .child(setting_value_row(
                    "History status",
                    format!("{:?}", self.services.history.status()),
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .mt_4()
                        .child(settings_action_button(
                            "clear-cwd-history",
                            "Clear current directory",
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.clear_history_current_directory(cx);
                            }),
                        ))
                        .child(settings_action_button(
                            "clear-repo-history",
                            "Clear current repository",
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.clear_history_repository(cx);
                            }),
                        ))
                        .child(settings_action_button(
                            "clear-all-history",
                            if self.history_clear_pending {
                                "Confirm clear Nexus history"
                            } else {
                                "Clear Nexus history only"
                            },
                            true,
                            cx.listener(|this, _, _, cx| {
                                this.clear_history_all(cx);
                            }),
                        )),
                ),
            SettingsSection::Debug => header
                .child(
                    div()
                        .mt_3()
                        .rounded_md()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::surface())
                        .px_3()
                        .py_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(Palette::foreground())
                                .child("Diagnostics snapshot"),
                        )
                        .child(
                            div()
                                .text_size(px(8.5))
                                .text_color(Palette::muted())
                                .child("Writes a JSON snapshot of the running application: every tab's session phase, interaction mode, bounded pipeline queue depths, timeline cache occupancy, block counts and process memory. Take it while the problem is happening — restarting the application is what destroys this evidence. The file path is shown below after saving."),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .justify_end()
                                .child(settings_action_button(
                                    "debug-write-diagnostics-snapshot",
                                    if self.diagnostics_running {
                                        "Writing snapshot…"
                                    } else {
                                        "Save diagnostics snapshot"
                                    },
                                    false,
                                    cx.listener(|this, _, _, cx| {
                                        this.write_diagnostics_snapshot(cx);
                                    }),
                                )),
                        ),
                )
                .child(self.render_logging_settings_card(cx))
                .child(
                    div()
                        .mt_3()
                        .rounded_md()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::surface())
                        .px_3()
                        .py_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(Palette::foreground())
                                .child("History integrity repair"),
                        )
                        .child(
                            div()
                                .text_size(px(8.5))
                                .text_color(Palette::muted())
                                .child("Scans the full Nexus SQLite history and local bash/zsh history files. Only high-confidence no-space concatenations are removed; ambiguous commands are retained. Shell files are never followed through symlinks and are rewritten only if unchanged during the scan."),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .justify_end()
                                .child(settings_action_button(
                                    "debug-clear-nexus-history",
                                    if self.history_clear_pending {
                                        "Confirm clear Nexus history"
                                    } else {
                                        "Clear Nexus history only"
                                    },
                                    true,
                                    cx.listener(|this, _, _, cx| {
                                        this.clear_history_all(cx);
                                    }),
                                ))
                                .child(settings_action_button(
                                    "repair-glued-history",
                                    if self.history_repair_running {
                                        "Repairing history…"
                                    } else if self.history_repair_pending {
                                        "Confirm repair glued history"
                                    } else {
                                        "Repair glued history"
                                    },
                                    false,
                                    cx.listener(|this, _, window, cx| {
                                        this.repair_likely_glued_history(window, cx);
                                    }),
                                )),
                        ),
                ),
            SettingsSection::KeyboardShortcuts => header
                .child(shortcut_row("Command palette", "⌘P"))
                .child(shortcut_row("Quick open (files/folders)", "⌘T"))
                .child(shortcut_row("New tab", "⌘N"))
                .child(shortcut_row("Close pane / tab", "⌘W"))
                .child(shortcut_row("Split right", "⌘D"))
                .child(shortcut_row("Split down", "⇧⌘D"))
                .child(shortcut_row("Maximize pane", "⇧⌘↩"))
                .child(shortcut_row("Reopen closed tab", "⇧⌘T"))
                .child(shortcut_row("Switch tab", "Ctrl+Tab"))
                .child(shortcut_row("History search", "⌘R"))
                .child(shortcut_row("Accept suggestion", "Tab / →")),
            SettingsSection::About => header
                .child(setting_value_row("Application", "Nexus Terminal".to_owned()))
                .child(setting_value_row("Version", env!("CARGO_PKG_VERSION").to_owned()))
                .child(setting_value_row("UI runtime", "Rust + GPUI".to_owned()))
                .child(setting_value_row(
                    "VT engine",
                    format!(
                        "{} · libghostty-vt {}",
                        self.config.terminal.vt_engine.label(),
                        if cfg!(feature = "vt-ghostty") {
                            "linked"
                        } else {
                            "not in this build"
                        }
                    ),
                ))
                .child(
                    div()
                        .mt_5()
                        .rounded_lg()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::surface())
                        .p_4()
                        .text_size(px(10.5))
                        .text_color(Palette::muted())
                        .child("Local-first terminal UI. Git Review stays useful when AI is disabled."),
                ),
        };

        div()
            .flex()
            .flex_col()
            .child(heading)
            .child(page)
            .when_some(self.settings_notice.clone(), |this, notice| {
                this.child(
                    div()
                        .mt_5()
                        .rounded_md()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::surface_muted())
                        .px_3()
                        .py_2()
                        .text_size(px(10.5))
                        .text_color(Palette::muted())
                        .child(notice),
                )
            })
            .into_any_element()
    }

    fn begin_edit_project_workspace(
        &mut self,
        workspace: ProjectWorkspaceSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.project_workspace_form_open = true;
        self.project_workspace_editing = Some(workspace.id);
        self.project_workspace_delete_pending = None;
        set_input_value(
            &self.project_workspace_path,
            workspace.root.display().to_string(),
            window,
            cx,
        );
        set_input_value(&self.project_workspace_name, workspace.name, window, cx);
        self.project_workspace_name
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn submit_project_workspace_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(workspace_id) = self.project_workspace_editing {
            let name = self
                .project_workspace_name
                .read(cx)
                .value()
                .trim()
                .to_owned();
            if name.is_empty() {
                self.project_workspace_notice = Some("Workspace name is required.".to_owned());
                cx.notify();
                return;
            }
            if self.project_workspace_loading {
                return;
            }
            self.project_workspace_loading = true;
            self.project_workspace_notice = Some("Saving workspace definition…".to_owned());
            let service = self.services.project_workspaces.clone();
            let (sender, receiver) = flume::bounded(1);
            let spawn = std::thread::Builder::new()
                .name("nexus-project-workspace-rename".to_owned())
                .spawn(move || {
                    let _ = sender.send(
                        service
                            .rename(workspace_id, &name)
                            .map_err(|error| error.to_string()),
                    );
                });
            if let Err(error) = spawn {
                self.project_workspace_loading = false;
                self.project_workspace_notice =
                    Some(format!("Could not start workspace update: {error}"));
                cx.notify();
                return;
            }
            let task = cx.spawn_in(window, async move |this, cx| {
                let result = receiver.recv_async().await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.project_workspace_loading = false;
                    match result {
                        Ok(Ok(definition)) => {
                            this.project_workspace_form_open = false;
                            this.project_workspace_editing = None;
                            this.project_workspace_delete_pending = None;
                            clear_input(&this.project_workspace_path, window, cx);
                            clear_input(&this.project_workspace_name, window, cx);
                            this.project_workspace_notice =
                                Some(format!("Saved workspace {}.", definition.name));
                            this.refresh_project_workspaces(window, cx);
                        }
                        Ok(Err(error)) => this.project_workspace_notice = Some(error),
                        Err(_) => {
                            this.project_workspace_notice =
                                Some("Workspace update worker stopped unexpectedly.".to_owned());
                        }
                    }
                    cx.notify();
                });
            });
            self.tasks.push(task);
            return;
        }

        let raw = self
            .project_workspace_path
            .read(cx)
            .value()
            .trim()
            .to_owned();
        let expanded = if let Some(rest) = raw.strip_prefix("~/") {
            std::env::var_os("HOME")
                .map_or_else(|| PathBuf::from("/"), PathBuf::from)
                .join(rest)
        } else {
            PathBuf::from(raw)
        };
        let create_if_missing = !expanded.join(".nexus/workspace.toml").exists();
        self.request_workspace_path(create_if_missing, window, cx);
    }

    fn delete_project_workspace_definition(
        &mut self,
        workspace_id: ProjectWorkspaceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .tabs
            .iter()
            .any(|tab| tab.project_workspace_id == Some(workspace_id))
        {
            self.project_workspace_notice = Some(
                "Close all tabs for this workspace before deleting its definition.".to_owned(),
            );
            cx.notify();
            return;
        }
        if self.project_workspace_delete_pending != Some(workspace_id) {
            self.project_workspace_delete_pending = Some(workspace_id);
            self.project_workspace_notice = Some(
                "Press Delete workspace again to remove .nexus/workspace.toml and its local registry record."
                    .to_owned(),
            );
            cx.notify();
            return;
        }
        if self.project_workspace_loading {
            return;
        }
        self.project_workspace_delete_pending = None;
        self.project_workspace_loading = true;
        self.project_workspace_notice = Some("Deleting workspace definition…".to_owned());
        let service = self.services.project_workspaces.clone();
        let (sender, receiver) = flume::bounded(1);
        let spawn = std::thread::Builder::new()
            .name("nexus-project-workspace-delete".to_owned())
            .spawn(move || {
                let _ = sender.send(
                    service
                        .delete_definition(workspace_id)
                        .map_err(|error| error.to_string()),
                );
            });
        if let Err(error) = spawn {
            self.project_workspace_loading = false;
            self.project_workspace_notice =
                Some(format!("Could not start workspace deletion: {error}"));
            cx.notify();
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.project_workspace_loading = false;
                match result {
                    Ok(Ok(true)) => {
                        this.project_workspace_form_open = false;
                        this.project_workspace_editing = None;
                        clear_input(&this.project_workspace_path, window, cx);
                        clear_input(&this.project_workspace_name, window, cx);
                        this.project_workspace_notice = Some(
                            "Workspace definition and local registry record deleted.".to_owned(),
                        );
                        this.refresh_project_workspaces(window, cx);
                    }
                    Ok(Ok(false)) => {
                        this.project_workspace_notice =
                            Some("Workspace definition was already absent.".to_owned());
                    }
                    Ok(Err(error)) => this.project_workspace_notice = Some(error),
                    Err(_) => {
                        this.project_workspace_notice =
                            Some("Workspace deletion worker stopped unexpectedly.".to_owned());
                    }
                }
                cx.notify();
            });
        });
        self.tasks.push(task);
    }

    #[cfg(feature = "side-panel")]
    fn render_project_workspace_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self
            .project_workspace_filter
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let workspaces = self
            .project_workspaces
            .iter()
            .filter(|workspace| {
                query.is_empty()
                    || workspace.name.to_lowercase().contains(&query)
                    || workspace
                        .root
                        .to_string_lossy()
                        .to_lowercase()
                        .contains(&query)
            })
            .cloned()
            .collect::<Vec<_>>();
        let loading = self.project_workspace_loading;
        let notice = self.project_workspace_notice.clone();
        let editing_workspace_id = self.project_workspace_editing;
        let editing_workspace = editing_workspace_id.and_then(|workspace_id| {
            self.project_workspaces
                .iter()
                .find(|workspace| workspace.id == workspace_id)
                .cloned()
        });
        let edit_config_path = editing_workspace
            .as_ref()
            .map(|workspace| workspace.config_path.clone());
        let edit_root_label = editing_workspace
            .as_ref()
            .map(|workspace| workspace.root.display().to_string());

        div()
            .id("project-workspace-side-panel-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .h_full()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .when(self.project_workspace_form_open, |this| {
                        this.child(
                            div()
                                .id("cancel-project-workspace-form")
                                .cursor_pointer()
                                .rounded_md()
                                .px_2()
                                .py_1()
                                .text_color(Palette::muted())
                                .hover(|this| this.bg(Palette::surface_raised()))
                                .child("←")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.project_workspace_form_open = false;
                                    this.project_workspace_editing = None;
                                    this.project_workspace_delete_pending = None;
                                    clear_input(&this.project_workspace_path, window, cx);
                                    clear_input(&this.project_workspace_name, window, cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(Palette::foreground())
                                .child(if editing_workspace_id.is_some() {
                                    "Edit project workspace"
                                } else {
                                    "Add project workspace"
                                }),
                        )
                        .child(
                            div()
                                .id("save-project-workspace")
                                .cursor_pointer()
                                .rounded_md()
                                .px_2()
                                .py_1()
                                .text_color(Palette::success())
                                .hover(|this| this.bg(Palette::surface_raised()))
                                .child("✓")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_project_workspace_form(window, cx);
                                })),
                        )
                    })
                    .when(!self.project_workspace_form_open, |this| {
                        this.when(self.project_workspace_search_open, |this| {
                            this.child(
                                div()
                                    .flex_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(Palette::border())
                                    .bg(Palette::background())
                                    .px_2()
                                    .py_1()
                                    .child(
                                        Input::new(&self.project_workspace_filter)
                                            .appearance(false),
                                    ),
                            )
                        })
                        .child(
                            div()
                                .ml_auto()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(side_panel_icon_button(
                                    "toggle-project-workspace-search",
                                    "⌕",
                                    "Search",
                                    self.project_workspace_search_open,
                                    cx.listener(|this, _, window, cx| {
                                        this.project_workspace_search_open =
                                            !this.project_workspace_search_open;
                                        if this.project_workspace_search_open {
                                            this.project_workspace_filter.update(
                                                cx,
                                                |input, cx| input.focus(window, cx),
                                            );
                                        } else {
                                            clear_input(
                                                &this.project_workspace_filter,
                                                window,
                                                cx,
                                            );
                                        }
                                        cx.notify();
                                    }),
                                ))
                                .child(side_panel_icon_button(
                                    "refresh-project-workspaces",
                                    "↻",
                                    "Refresh",
                                    loading,
                                    cx.listener(|this, _, window, cx| {
                                        this.refresh_project_workspaces(window, cx);
                                    }),
                                )),
                        )
                    }),
            )
            .when(self.project_workspace_form_open, |this| {
                this.child(
                    div()
                        .mx_3()
                        .mb_3()
                        .rounded_lg()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::background())
                        .p_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .when(editing_workspace_id.is_none(), |this| {
                            this.child(form_input(
                                "Project folder",
                                &self.project_workspace_path,
                            ))
                        })
                        .when_some(edit_root_label, |this, root| {
                            this.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_size(px(8.5))
                                            .text_color(Palette::muted())
                                            .child("Project folder"),
                                    )
                                    .child(
                                        div()
                                            .rounded_md()
                                            .border_1()
                                            .border_color(Palette::border())
                                            .bg(Palette::surface_muted())
                                            .px_2()
                                            .py_2()
                                            .text_size(px(9.0))
                                            .text_color(Palette::faint())
                                            .child(ellipsize_middle(&root, 44)),
                                    ),
                            )
                        })
                        .child(form_input(
                            if editing_workspace_id.is_some() {
                                "Display name"
                            } else {
                                "Display name (optional)"
                            },
                            &self.project_workspace_name,
                        ))
                        .child(
                            div()
                                .text_size(px(8.8))
                                .text_color(Palette::faint())
                                .child(if editing_workspace_id.is_some() {
                                    "The project root is fixed. Changes are written atomically to .nexus/workspace.toml."
                                } else {
                                    "Existing config is opened; otherwise a minimal .nexus/workspace.toml is created."
                                }),
                        )
                        .when_some(edit_config_path, |this, config_path| {
                            this.child(
                                div()
                                    .id("open-project-workspace-config")
                                    .mt_1()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(Palette::border())
                                    .bg(Palette::surface())
                                    .px_3()
                                    .py_2()
                                    .cursor_pointer()
                                    .text_size(px(9.0))
                                    .text_color(Palette::muted())
                                    .hover(|this| {
                                        this.bg(Palette::surface_raised())
                                            .text_color(Palette::foreground())
                                    })
                                    .child("Open configuration file")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_project_workspace_config(
                                            config_path.clone(),
                                            cx,
                                        );
                                    })),
                            )
                        })
                        .when_some(editing_workspace_id, |this, workspace_id| {
                            let confirming =
                                self.project_workspace_delete_pending == Some(workspace_id);
                            this.child(
                                div()
                                    .id("delete-project-workspace")
                                    .mt_1()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(Palette::danger())
                                    .bg(if confirming {
                                        Palette::danger()
                                    } else {
                                        Palette::danger_soft()
                                    })
                                    .px_3()
                                    .py_2()
                                    .cursor_pointer()
                                    .text_size(px(9.0))
                                    .text_color(if confirming {
                                        Palette::background()
                                    } else {
                                        Palette::danger()
                                    })
                                    .child(if confirming {
                                        "Confirm delete workspace"
                                    } else {
                                        "Delete workspace"
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.delete_project_workspace_definition(
                                            workspace_id,
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                        }),
                )
            })
            .when_some(notice, |this, notice| {
                this.child(
                    div()
                        .mx_3()
                        .mb_2()
                        .rounded_md()
                        .bg(Palette::surface())
                        .px_2()
                        .py_2()
                        .text_size(px(9.0))
                        .text_color(if loading {
                            Palette::accent()
                        } else {
                            Palette::muted()
                        })
                        .child(notice),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_shrink_0()
                    .when(
                        workspaces.is_empty() && !self.project_workspace_form_open,
                        |this| {
                            this.child(
                                div()
                                    .mx_3()
                                    .mb_2()
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(Palette::border())
                                    .bg(Palette::background())
                                    .p_3()
                                    .text_size(px(9.5))
                                    .text_color(Palette::muted())
                                    .child(if query.is_empty() {
                                        "No project workspaces yet."
                                    } else {
                                        "No workspace matches this search."
                                    }),
                            )
                        },
                    )
                    .when(!self.project_workspace_form_open, |this| {
                        this.children(workspaces.into_iter().enumerate().map(
                            |(index, workspace)| {
                                let workspace_id = workspace.id;
                                let workspace_for_edit = workspace.clone();
                                let root = workspace.root.clone();
                                let open = self.tabs.iter().any(|tab| {
                                    tab.project_workspace_id == Some(workspace_id)
                                        || tab.dormant.as_ref().is_some_and(|state| {
                                            matches!(
                                                &state.pane_kind,
                                                PersistedPaneKind::Project { root }
                                                    if *root == workspace.root
                                            )
                                        })
                                });
                                let path_label = ellipsize_middle(
                                    &workspace.root.display().to_string(),
                                    42,
                                );
                                let invalid = workspace.invalid;
                                div()
                                    .id(("project-workspace-row", index))
                                    .mx_3()
                                    .mb_2()
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(if invalid {
                                        Palette::danger()
                                    } else {
                                        Palette::border()
                                    })
                                    .bg(Palette::background())
                                    .p_3()
                                    .cursor_pointer()
                                    .hover(|this| this.bg(Palette::surface_raised()))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.request_project_workspace(
                                            root.clone(),
                                            false,
                                            None,
                                            window,
                                            cx,
                                        );
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_start()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .text_size(px(11.0))
                                                            .text_color(Palette::foreground())
                                                            .child(workspace.name),
                                                    )
                                                    .child(
                                                        div()
                                                            .mt_1()
                                                            .text_size(px(8.8))
                                                            .text_color(Palette::faint())
                                                            .child(path_label),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .text_size(px(8.2))
                                                            .text_color(if invalid {
                                                                Palette::danger()
                                                            } else if open {
                                                                Palette::success()
                                                            } else {
                                                                Palette::muted()
                                                            })
                                                            .child(if invalid {
                                                                "invalid"
                                                            } else if open {
                                                                "open"
                                                            } else {
                                                                "ready"
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .id((
                                                                "edit-project-workspace",
                                                                index,
                                                            ))
                                                            .cursor_pointer()
                                                            .rounded_md()
                                                            .px_2()
                                                            .py_1()
                                                            .text_size(px(10.0))
                                                            .text_color(Palette::muted())
                                                            .hover(|this| {
                                                                this.bg(Palette::surface())
                                                            })
                                                            .child("✎")
                                                            .on_click(cx.listener(
                                                                move |this, _, window, cx| {
                                                                    cx.stop_propagation();
                                                                    this.begin_edit_project_workspace(
                                                                        workspace_for_edit.clone(),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            )),
                                                    ),
                                            ),
                                    )
                            },
                        ))
                    }),
            )
            .when(!self.project_workspace_form_open, |this| {
                this.child(
                    div()
                        .id("add-project-workspace")
                        .mx_3()
                        .mb_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::surface())
                        .px_3()
                        .py_3()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_size(px(10.0))
                        .text_color(Palette::accent())
                        .hover(|this| this.bg(Palette::surface_raised()))
                        .child("+ Workspace")
                        .on_click(cx.listener(|this, _, window, cx| {
                            let active_cwd = this.tabs.get(this.active_tab).and_then(|tab| {
                                let pane = tab.active_pane().read(cx);
                                matches!(pane.pane_kind(), PaneKind::LocalShell)
                                    .then(|| pane.current_cwd())
                            });
                            this.project_workspace_form_open = true;
                            this.project_workspace_editing = None;
                            this.project_workspace_delete_pending = None;
                            if let Some(cwd) = active_cwd {
                                set_input_value(
                                    &this.project_workspace_path,
                                    cwd.display().to_string(),
                                    window,
                                    cx,
                                );
                            } else {
                                clear_input(&this.project_workspace_path, window, cx);
                            }
                            clear_input(&this.project_workspace_name, window, cx);
                            this.project_workspace_name
                                .update(cx, |input, cx| input.focus(window, cx));
                            cx.notify();
                        })),
                )
            })
    }

    fn render_project_workspace_review(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let definition = self.pending_project_workspace.clone();
        let loading = self.project_workspace_loading;
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x0000_00aa))
            .when_some(definition, |this, definition| {
                let startup = definition
                    .startup
                    .steps
                    .iter()
                    .map(|step| format!("• {}", step.command))
                    .collect::<Vec<_>>()
                    .join("\n");
                let environment_count = definition.environment.variables.len();
                let session_count = definition.sessions.len();
                this.child(
                    div()
                        .w(px(560.0))
                        .max_h(px(660.0))
                        .rounded_lg()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::surface_raised())
                        .p_5()
                        .child(
                            div()
                                .text_size(px(16.0))
                                .text_color(Palette::foreground())
                                .child(format!("Trust project workspace ‘{}’?", definition.name)),
                        )
                        .child(
                            div()
                                .mt_2()
                                .text_size(px(10.0))
                                .text_color(Palette::muted())
                                .child(definition.root.display().to_string()),
                        )
                        .child(
                            div()
                                .mt_3()
                                .text_size(px(11.0))
                                .text_color(Palette::foreground())
                                .child(format!(
                                    "Executable configuration: {environment_count} environment variables, {} startup steps, {session_count} session templates.",
                                    definition.startup.steps.len()
                                )),
                        )
                        .when(!startup.is_empty(), |this| {
                            this.child(
                                div()
                                    .id("workspace-startup-steps-scroll")
                                    .mt_2()
                                    .max_h(px(220.0))
                                    .overflow_y_scroll()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(Palette::border())
                                    .bg(Palette::background())
                                    .p_3()
                                    .font_family("monospace")
                                    .text_size(px(10.0))
                                    .text_color(Palette::muted())
                                    .child(startup),
                            )
                        })
                        .child(
                            div()
                                .mt_3()
                                .text_size(px(10.0))
                                .text_color(Palette::muted())
                                .child("Restricted mode opens a plain shell in the project root without workspace environment, secrets, startup commands, tasks, or SSH auto-connect."),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .mt_5()
                                .child(dialog_button(
                                    "cancel-workspace-review",
                                    "Cancel",
                                    false,
                                    cx.listener(|this, _, _, cx| {
                                        this.pending_project_workspace = None;
                                        this.pending_persisted_activation = None;
                                        cx.notify();
                                    }),
                                ))
                                .child(dialog_button(
                                    "open-workspace-restricted",
                                    "Open restricted",
                                    false,
                                    cx.listener(|this, _, window, cx| {
                                        this.resolve_pending_project_workspace(false, window, cx);
                                    }),
                                ))
                                .child(dialog_button(
                                    "trust-open-workspace",
                                    if loading { "Opening…" } else { "Trust and open" },
                                    true,
                                    cx.listener(|this, _, window, cx| {
                                        this.resolve_pending_project_workspace(true, window, cx);
                                    }),
                                )),
                        ),
                )
            })
    }

    fn render_close_confirmation(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab_id = self
            .close_confirmation
            .or_else(|| self.tabs.get(self.active_tab).map(|tab| tab.id));
        let mut affected = Vec::new();
        if let Some(tab) = self.tabs.iter().find(|tab| Some(tab.id) == tab_id) {
            for (_, pane) in tab.panes() {
                let pane = pane.read(cx);
                if pane.requires_close_confirmation() {
                    let title = pane.title();
                    if !affected.contains(&title) {
                        affected.push(title);
                    }
                }
            }
        }
        let affected = affected.into_iter().take(3).collect::<Vec<_>>().join(", ");
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x0000_0099))
            .child(
                div()
                    .w(px(430.0))
                    .rounded_lg()
                    .border_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_raised())
                    .p_5()
                    .child(
                        div()
                            .text_size(px(15.0))
                            .text_color(Palette::foreground())
                            .child("Close tab with a running foreground job?"),
                    )
                    .child(
                        div()
                            .mt_2()
                            .text_size(px(11.0))
                            .text_color(Palette::muted())
                            .child("The PTY and its process group will be terminated. This cannot be restored."),
                    )
                    .when(!affected.is_empty(), |this| {
                        this.child(
                            div()
                                .mt_2()
                                .text_size(px(10.5))
                                .text_color(Palette::accent())
                                .child(format!("Affected: {affected}")),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .mt_5()
                            .child(dialog_button(
                                "cancel-close",
                                "Cancel",
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.close_confirmation = None;
                                    this.window_close_pending = false;
                                    cx.notify();
                                }),
                            ))
                            .child(dialog_button(
                                "confirm-close",
                                "Terminate and close",
                                true,
                                cx.listener(move |this, _, window, cx| {
                                    if let Some(tab_id) = tab_id
                                        && let Some(index) =
                                            this.tabs.iter().position(|tab| tab.id == tab_id)
                                    {
                                        this.close_tab_at(index, cx);
                                    } else {
                                        this.close_confirmation = None;
                                    }
                                    if this.window_close_pending {
                                        this.continue_window_close(window, cx);
                                    }
                                }),
                            )),
                    ),
            )
    }
}

#[cfg(feature = "mascot")]
fn mascot_state_needs_animation(state: MascotState) -> bool {
    matches!(
        state,
        MascotState::Thinking
            | MascotState::Working
            | MascotState::Listening
            | MascotState::AwaitingApproval
    )
}

fn layout_pane_kind(pane: &PaneView) -> LayoutPaneKind {
    match pane.pane_kind() {
        PaneKind::Ssh { host_id, .. } => LayoutPaneKind::Ssh { host_id },
        PaneKind::LocalShell => {
            pane.project_workspace_id()
                .map_or(LayoutPaneKind::Shell, |workspace_id| {
                    LayoutPaneKind::Project {
                        workspace_id: workspace_id.to_string(),
                    }
                })
        }
    }
}

fn layout_split_from_tree(node: &SplitNode, keys: &HashMap<PaneId, String>) -> Option<LayoutSplit> {
    match node {
        SplitNode::Leaf { pane_id, .. } => keys.get(pane_id).map(|pane_key| LayoutSplit::Leaf {
            pane_key: pane_key.clone(),
        }),
        SplitNode::Axis {
            axis,
            children,
            flexes,
            ..
        } => {
            let children: Vec<LayoutSplit> = children
                .iter()
                .filter_map(|child| layout_split_from_tree(child, keys))
                .collect();
            match children.len() {
                0 => None,
                1 => children.into_iter().next(),
                _ => Some(LayoutSplit::Axis {
                    axis: match axis {
                        SplitAxis::Horizontal => LayoutAxis::Horizontal,
                        SplitAxis::Vertical => LayoutAxis::Vertical,
                    },
                    flexes: flexes.clone(),
                    children,
                }),
            }
        }
    }
}

fn layout_split_to_tree(
    split: &LayoutSplit,
    entities: &HashMap<String, Entity<PaneView>>,
    ids: &HashMap<String, PaneId>,
    next_split: &mut u64,
    depth: usize,
) -> Option<SplitNode> {
    if depth > 16 {
        return None;
    }
    match split {
        LayoutSplit::Leaf { pane_key } => {
            let pane = entities.get(pane_key)?;
            let pane_id = *ids.get(pane_key)?;
            Some(SplitNode::Leaf {
                pane_id,
                pane: pane.clone(),
            })
        }
        LayoutSplit::Axis {
            axis,
            flexes,
            children,
        } => {
            let children: Vec<SplitNode> = children
                .iter()
                .filter_map(|child| {
                    layout_split_to_tree(child, entities, ids, next_split, depth + 1)
                })
                .collect();
            match children.len() {
                0 => None,
                1 => children.into_iter().next(),
                len => {
                    let id = SplitId(*next_split);
                    *next_split = next_split.saturating_add(1);
                    let total: f32 = flexes.iter().copied().filter(|flex| *flex > 0.0).sum();
                    let flexes = if flexes.len() == len && total > 0.0 {
                        flexes.iter().map(|flex| (flex.max(0.0)) / total).collect()
                    } else {
                        let count = u16::try_from(len).unwrap_or(u16::MAX);
                        vec![1.0 / f32::from(count); len]
                    };
                    Some(SplitNode::Axis {
                        id,
                        axis: match axis {
                            LayoutAxis::Horizontal => SplitAxis::Horizontal,
                            LayoutAxis::Vertical => SplitAxis::Vertical,
                        },
                        children,
                        flexes,
                    })
                }
            }
        }
    }
}

fn split_collect_leaf_ids(node: &SplitNode, out: &mut Vec<PaneId>) {
    match node {
        SplitNode::Leaf { pane_id, .. } => out.push(*pane_id),
        SplitNode::Axis { children, .. } => {
            for child in children {
                split_collect_leaf_ids(child, out);
            }
        }
    }
}

fn adopted_tab_identity(tab: &LayoutTab) -> (Option<SshHostId>, Option<ProjectWorkspaceId>) {
    let mut ssh_host_id = None;
    let mut project_workspace_id = None;
    for pane in &tab.panes {
        match &pane.kind {
            LayoutPaneKind::Shell => {}
            LayoutPaneKind::Ssh { host_id } => {
                ssh_host_id = uuid::Uuid::parse_str(host_id).ok().map(SshHostId);
            }
            LayoutPaneKind::Project { workspace_id } => {
                project_workspace_id = uuid::Uuid::parse_str(workspace_id)
                    .ok()
                    .map(ProjectWorkspaceId);
            }
        }
    }
    (ssh_host_id, project_workspace_id)
}

/// Convert one daemon tab into the archive shape used by dormant activation. The daemon keeps the
/// split tree; this only gives the normal SSH/project connect path a state to resume from.
fn persisted_tab_from_layout(session: &LayoutSession, tab: &LayoutTab) -> PersistedTabState {
    let session_id = session.id;
    let mut session = session.clone();
    session.tabs = vec![tab.clone()];
    let layout = WorkspaceLayout {
        schema_version: nexus_domain::LAYOUT_SCHEMA_VERSION,
        revision: 0,
        active_session: Some(session.id),
        sessions: vec![session],
    };
    nexus_activity::persisted_from_layout(&layout, &PersistedWorkspaceState::default())
        .tabs
        .into_iter()
        .next()
        .unwrap_or_else(|| PersistedTabState {
            tab_id: tab.id,
            tab_lineage_id: tab.tab_lineage_id.unwrap_or_default(),
            pane_key: tab
                .panes
                .first()
                .map_or_default(|pane| pane.pane_key.clone()),
            title: tab.title.clone(),
            pinned: tab.pinned,
            color: tab.color.clone(),
            pane_kind: PersistedPaneKind::Local {
                cwd: PathBuf::new(),
            },
            draft: String::new(),
            snapshot: nexus_domain::ProjectionSnapshot::empty(nexus_domain::PaneId::new()),
            panes: Vec::new(),
            split: None,
            focused_pane: 0,
            session_id: Some(session_id.to_string()),
        })
}

fn layout_batch_key(revision: u64, commands: &[LayoutCommand]) -> String {
    let mut hasher = DefaultHasher::new();
    revision.hash(&mut hasher);
    for command in commands {
        serde_json::to_string(command)
            .unwrap_or_default()
            .hash(&mut hasher);
    }
    format!("gui-layout-{:x}", hasher.finish())
}

fn persisted_split_node(
    node: &SplitNode,
    index_of: &HashMap<PaneId, usize>,
) -> Option<PersistedSplitNode> {
    match node {
        SplitNode::Leaf { pane_id, .. } => index_of
            .get(pane_id)
            .map(|index| PersistedSplitNode::Leaf { pane_index: *index }),
        SplitNode::Axis {
            axis,
            children,
            flexes,
            ..
        } => Some(PersistedSplitNode::Axis {
            axis: match axis {
                SplitAxis::Horizontal => PersistedSplitAxis::Horizontal,
                SplitAxis::Vertical => PersistedSplitAxis::Vertical,
            },
            flexes: flexes.clone(),
            children: children
                .iter()
                .filter_map(|child| persisted_split_node(child, index_of))
                .collect(),
        }),
    }
}

#[allow(clippy::cast_precision_loss)]
/// Enter and Space activate a focused custom control, matching native buttons.
fn is_activation_key(event: &KeyDownEvent) -> bool {
    !event.keystroke.modifiers.modified()
        && matches!(event.keystroke.key.as_str(), "enter" | "space")
}

fn persisted_pane_kind_label(kind: &PersistedPaneKind) -> String {
    match kind {
        PersistedPaneKind::Local { cwd } => format!("local shell at {}", cwd.display()),
        PersistedPaneKind::Project { root } => format!("project workspace at {}", root.display()),
        PersistedPaneKind::Ssh { host_id } => format!("SSH host {host_id}"),
    }
}

/// A saved SSH/project tab must stay homogeneous; every archived leaf has to agree with the
/// tab-level kind (and, for SSH, with the same host).
///
/// Splits and duplicates only ever clone the tab's own command, so a mixed record can only come
/// from an edited or corrupt topology file. Restoring it as one tab would silently run foreign
/// panes — for example a local shell inside an SSH tab — so the caller reports the conflict and
/// restores the focused leaf only. Local tabs are exempt: their leaves may use different working
/// directories by design.
fn persisted_split_kind_conflict(state: &PersistedTabState) -> Option<String> {
    if matches!(&state.pane_kind, PersistedPaneKind::Local { .. }) {
        return None;
    }
    let mismatched = state
        .panes
        .iter()
        .enumerate()
        .filter(|(_, pane)| match (&state.pane_kind, &pane.pane_kind) {
            (PersistedPaneKind::Ssh { host_id: expected }, PersistedPaneKind::Ssh { host_id }) => {
                expected != host_id
            }
            (
                PersistedPaneKind::Project { root: expected },
                PersistedPaneKind::Project { root },
            ) => expected != root,
            (PersistedPaneKind::Local { .. }, PersistedPaneKind::Local { .. }) => false,
            _ => true,
        })
        .map(|(index, pane)| {
            format!(
                "pane {} is {}",
                index + 1,
                persisted_pane_kind_label(&pane.pane_kind)
            )
        })
        .collect::<Vec<_>>();
    if mismatched.is_empty() {
        return None;
    }
    Some(format!(
        "Saved tab \"{}\" mixes pane kinds ({}). Restoring the focused {} leaf only.",
        state.title,
        mismatched.join(", "),
        persisted_pane_kind_label(&state.pane_kind)
    ))
}

fn build_restored_split(
    node: &PersistedSplitNode,
    entities: &[(PaneId, Entity<PaneView>)],
    next_split: &mut u64,
    depth: usize,
) -> Option<SplitNode> {
    if depth > 16 {
        return None;
    }
    match node {
        PersistedSplitNode::Leaf { pane_index } => {
            entities
                .get(*pane_index)
                .map(|(pane_id, pane)| SplitNode::Leaf {
                    pane_id: *pane_id,
                    pane: pane.clone(),
                })
        }
        PersistedSplitNode::Axis {
            axis,
            flexes,
            children,
        } => {
            let children: Vec<SplitNode> = children
                .iter()
                .filter_map(|child| build_restored_split(child, entities, next_split, depth + 1))
                .collect();
            match children.len() {
                0 => None,
                1 => children.into_iter().next(),
                len => {
                    let id = SplitId(*next_split);
                    *next_split = next_split.saturating_add(1);
                    let flexes = if flexes.len() == len {
                        normalize_restored_flexes(flexes)
                    } else {
                        vec![1.0 / f32::from(u16::try_from(len).unwrap_or(u16::MAX)); len]
                    };
                    Some(SplitNode::Axis {
                        id,
                        axis: match axis {
                            PersistedSplitAxis::Horizontal => SplitAxis::Horizontal,
                            PersistedSplitAxis::Vertical => SplitAxis::Vertical,
                        },
                        children,
                        flexes,
                    })
                }
            }
        }
    }
}

#[allow(clippy::cast_precision_loss)]
fn normalize_restored_flexes(flexes: &[f32]) -> Vec<f32> {
    let total: f32 = flexes.iter().copied().filter(|flex| *flex > 0.0).sum();
    if total <= 0.0 {
        return vec![1.0 / flexes.len().max(1) as f32; flexes.len()];
    }
    flexes.iter().map(|flex| (flex.max(0.0)) / total).collect()
}

fn side_panel_visible_for_terminal_surface(
    side_panel_open: bool,
    alternate_screen_capture: bool,
) -> bool {
    side_panel_open && !alternate_screen_capture
}

/// Total flex-grow handed to the layout for one split axis.
///
/// Elements a pane header can afford at a given content width.
///
/// The close button is deliberately not part of the cascade: it is always rendered last and
/// never shrinks, so it stays on screen even when the header is narrower than 170 px. Path and
/// git disappear first, then the Blocks switch, then Duplicate, Maximize and finally the split
/// buttons. The same thresholds drive active, hovered and inactive headers.
// Independent visibility switches for independent elements, not a state machine.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct PaneHeaderFit {
    prompt: bool,
    path: bool,
    git: bool,
    status: bool,
    restored: bool,
    blocks: bool,
    duplicate: bool,
    maximize: bool,
    splits: bool,
}

fn pane_header_fit(width: f32, zoom: f32) -> PaneHeaderFit {
    let at = |threshold: f32| width >= threshold * zoom;
    PaneHeaderFit {
        prompt: at(110.0),
        path: at(460.0),
        git: at(460.0),
        status: at(390.0),
        restored: at(240.0),
        blocks: at(390.0),
        duplicate: at(270.0),
        maximize: at(240.0),
        splits: at(170.0),
    }
}

/// taffy only distributes the *whole* free space when the sum of the children's `flex_grow`
/// factors is at least `1.0`. When the sum lands a float epsilon below `1.0`, taffy takes the
/// "partial fill" branch, subtracts the row gaps a second time and leaves a gap-sized hole at the
/// end of the row. Two independent springs converge to `0.5 + 0.5`, which is repeatedly
/// `0.99999994` in `f32`, so the render must never hand raw spring positions to the layout.
///
/// Scaling the factors to a fixed total keeps the on-screen ratio identical while guaranteeing
/// the layout fills the container. The value is deliberately far from `1.0` so no accumulation
/// order can dip below the threshold.
const SPLIT_GROW_TOTAL: f32 = 2.0;

#[allow(clippy::cast_precision_loss)]
fn split_grow_factors(weights: &[f32]) -> Vec<f32> {
    if weights.is_empty() {
        return Vec::new();
    }
    let total: f32 = weights
        .iter()
        .copied()
        .filter(|weight| weight.is_finite() && *weight > 0.0)
        .sum();
    if total <= 0.0 || !total.is_finite() {
        return vec![SPLIT_GROW_TOTAL / weights.len() as f32; weights.len()];
    }
    let scale = SPLIT_GROW_TOTAL / total;
    weights
        .iter()
        .map(|weight| {
            if weight.is_finite() && *weight > 0.0 {
                weight * scale
            } else {
                0.0
            }
        })
        .collect()
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((action, frame_ms)) = crate::actions::take_visual_action_probe() {
            tracing::info!(
                target: "nexus_ui::latency",
                %action,
                frame_ms,
                "visual-test interaction reached render"
            );
        }
        #[cfg(feature = "mascot")]
        self.ensure_mascot_clock(window, cx);
        let zoom = self.config.appearance.zoom;
        if let Some(tab) = self.tabs.get(self.active_tab) {
            self.services
                .context
                .update_active_context(tab.active_pane().read(cx).context_snapshot());
        }
        let active_pane = self
            .tabs
            .get(self.active_tab)
            .map(|tab| tab.active_pane().clone());
        let alternate_screen_capture = active_pane
            .as_ref()
            .is_some_and(|pane| pane.read(cx).alternate_screen_capture_active());
        let ssh_connection_overlay = self.render_ssh_connection_overlay(cx).into_any_element();
        // Closing tab ghosts are chrome-wide: step them even when the horizontal strip is not
        // rendered (vertical rail), otherwise a removed pill would stay in the list forever.
        {
            let reduce_motion = self.config.appearance.reduced_motion;
            let mut moving = false;
            let mut ghosts = std::mem::take(&mut self.closing_tabs);
            ghosts.retain_mut(|ghost| {
                ghost.presence.set_target(0.0, reduce_motion);
                let stepping = ghost.presence.step(reduce_motion);
                moving |= stepping;
                stepping
            });
            self.closing_tabs = ghosts;
            if moving {
                window.request_animation_frame();
            }
        }
        div()
            .relative()
            .key_context("NexusWorkspace")
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if event.button == MouseButton::Left
                    && let Some(tab) = this.tabs.get(this.active_tab)
                {
                    tab.active_pane()
                        .update(cx, super::pane::PaneView::clear_focused_block);
                }
            }))
            .on_action(cx.listener(Self::new_tab_action))
            .on_action(cx.listener(Self::open_session_switcher_action))
            .on_action(cx.listener(Self::new_session_action))
            .on_action(cx.listener(Self::rename_session_action))
            .on_action(cx.listener(Self::close_session_action))
            .on_action(cx.listener(Self::next_session_action))
            .on_action(cx.listener(Self::previous_session_action))
            .on_action(cx.listener(Self::select_session_1))
            .on_action(cx.listener(Self::select_session_2))
            .on_action(cx.listener(Self::select_session_3))
            .on_action(cx.listener(Self::select_session_4))
            .on_action(cx.listener(Self::select_session_5))
            .on_action(cx.listener(Self::select_session_6))
            .on_action(cx.listener(Self::select_session_7))
            .on_action(cx.listener(Self::select_session_8))
            .on_action(cx.listener(Self::background_sessions_status_action))
            .on_action(cx.listener(Self::start_background_sessions_action))
            .on_action(cx.listener(Self::reconnect_background_sessions_action))
            .on_action(cx.listener(Self::restart_background_sessions_action))
            .on_action(cx.listener(Self::stop_background_sessions_action))
            .on_action(cx.listener(Self::close_tab_action))
            .on_action(cx.listener(Self::reopen_closed_tab))
            .on_action(cx.listener(Self::next_tab))
            .on_action(cx.listener(Self::previous_tab))
            .on_action(cx.listener(Self::duplicate_tab))
            .on_action(cx.listener(Self::toggle_pin_tab))
            .on_action(cx.listener(Self::move_tab_left))
            .on_action(cx.listener(Self::move_tab_right))
            .on_action(cx.listener(Self::open_settings_action))
            .on_action(cx.listener(Self::open_keyboard_shortcuts))
            .on_action(cx.listener(Self::show_terminal_action))
            .on_action(cx.listener(Self::open_command_palette))
            .on_action(cx.listener(Self::split_right))
            .on_action(cx.listener(Self::split_down))
            .on_action(cx.listener(Self::close_pane_action))
            .on_action(cx.listener(Self::toggle_maximize_pane))
            .on_action(cx.listener(Self::focus_pane_left))
            .on_action(cx.listener(Self::focus_pane_right))
            .on_action(cx.listener(Self::focus_pane_up))
            .on_action(cx.listener(Self::focus_pane_down))
            .on_action(cx.listener(Self::clear_visual_history))
            .on_action(cx.listener(Self::previous_block))
            .on_action(cx.listener(Self::next_block))
            .on_action(cx.listener(Self::toggle_side_panel_action))
            .on_action(cx.listener(Self::toggle_notifications_action))
            .on_action(cx.listener(Self::toggle_vertical_tabs_action))
            .on_action(cx.listener(Self::set_theme_horizon_action))
            .on_action(cx.listener(Self::set_theme_horizon_bright_action))
            .on_action(cx.listener(Self::set_theme_legacy_action))
            .on_action(cx.listener(Self::toggle_private_mode_action))
            .on_action(cx.listener(Self::toggle_classic_terminal_action))
            .on_action(cx.listener(Self::reset_composer_height_action))
            .on_action(cx.listener(Self::open_session_launcher_action))
            .on_action(cx.listener(Self::open_hosts_manager_action))
            .on_action(cx.listener(Self::open_history_action))
            .on_action(cx.listener(Self::open_quick_open_action))
            .on_action(cx.listener(Self::open_ai_panel_action))
            .on_action(cx.listener(Self::toggle_full_screen))
            .on_action(cx.listener(Self::increase_text_size))
            .on_action(cx.listener(Self::decrease_text_size))
            .on_action(cx.listener(Self::reset_text_size))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                // Escape must always close the palette, even when a foreground program had
                // managed to keep focus. Capture runs root-first so the TUI never sees it.
                if this.screen == WorkspaceScreen::Settings && event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close_settings(window, cx);
                    return;
                }
                if this.command_palette_open && event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.command_palette_open = false;
                    if this.screen == WorkspaceScreen::Terminal {
                        this.focus_active(window, cx);
                    }
                    cx.notify();
                }
                if this.session_switcher.is_some() && event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close_session_switcher(window, cx);
                }
                if this.session_context_menu.is_some() && event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.session_context_menu = None;
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(|this, _, window, cx| {
                this.reconnect_active_ssh_if_needed(window, cx);
            }))
            .flex()
            .flex_col()
            .size_full()
            .bg(Palette::background())
            .font_family(self.config.appearance.resolved_ui_font_family().to_owned())
            .text_size(px(self.config.effective_ui_font_size()))
            .text_color(Palette::foreground())
            .child({
                let zoom = self.config.appearance.zoom;
                let content: AnyElement = match self.screen {
                    WorkspaceScreen::Terminal => div()
                        .relative()
                        .flex()
                        .flex_1()
                        .w_full()
                        .h_full()
                        .min_h_0()
                        .child(self.render_tab_group(window, cx))
                        .child(ssh_connection_overlay)
                        .child(self.render_side_panel_overlay(alternate_screen_capture, cx))
                        .into_any_element(),
                    WorkspaceScreen::Hosts => self.render_hosts_manager(cx).into_any_element(),
                    WorkspaceScreen::Settings => self.render_settings(cx).into_any_element(),
                };
                // Vertical tabs own the full window height. The old compact top strip is gone,
                // so the rail stays visible on Settings and Hosts instead of trapping the user.
                if self.config.appearance.vertical_tabs {
                    div()
                        .flex()
                        .flex_row()
                        .flex_1()
                        .w_full()
                        .min_h_0()
                        .child(self.render_vertical_tabs(window, cx))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .min_h_0()
                                .p(px(10.0 * zoom))
                                .child(content),
                        )
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .w_full()
                        .min_h_0()
                        .child(if self.screen == WorkspaceScreen::Settings {
                            self.render_settings_titlebar(window, cx)
                        } else {
                            self.render_top_bar(window, cx)
                        })
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .min_h_0()
                                .p(px(10.0 * zoom))
                                .child(content),
                        )
                        .into_any_element()
                }
            })
            .when(
                self.screen == WorkspaceScreen::Settings && self.terminal_font_picker_open,
                |this| this.child(self.render_terminal_font_picker(cx)),
            )
            .when(self.tab_menu.is_some(), |this| {
                this.child(
                    div()
                        .id("tab-menu-dismiss-layer")
                        .absolute()
                        .inset_0()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.tab_menu = None;
                                cx.notify();
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.tab_menu = None;
                                cx.notify();
                            }),
                        ),
                )
            })
            .when_some(self.tab_menu, |this, menu| {
                this.child(self.render_tab_menu_overlay(menu, window, cx))
            })
            .when_some(
                self.tab_menu.filter(|menu| menu.color_submenu_open),
                |this, menu| this.child(self.render_tab_color_submenu_overlay(menu, window, cx)),
            )
            .when(
                self.session_switcher.is_some() || self.session_context_menu.is_some(),
                |this| {
                    this.child(
                        div()
                            .id("session-overlay-dismiss")
                            .absolute()
                            .inset_0()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    this.close_session_switcher(window, cx);
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, _, _, cx| {
                                    this.session_switcher = None;
                                    this.session_context_menu = None;
                                    this.session_rename_target = None;
                                    cx.notify();
                                }),
                            ),
                    )
                },
            )
            .when_some(self.session_switcher, |this, _| {
                this.child(self.render_session_switcher(window, cx))
            })
            .when_some(self.session_context_menu, |this, menu| {
                this.child(self.render_session_context_menu(menu, window, cx))
            })
            .when(self.session_close_confirmation.is_some(), |this| {
                this.child(self.render_session_close_confirmation(cx))
            })
            .when(self.command_palette_open, |this| {
                this.child(self.render_command_palette(window, cx))
            })
            .when(self.notifications_open, |this| {
                this.child(self.render_notifications(cx))
            })
            .when(!self.toasts.is_empty(), |this| {
                this.child(self.render_toasts(cx))
            })
            .when(self.pending_project_workspace.is_some(), |this| {
                this.child(self.render_project_workspace_review(cx))
            })
            .when(self.close_confirmation.is_some(), |this| {
                this.child(self.render_close_confirmation(cx))
            })
            .when(self.ssh_auth_prompt.is_some(), |this| {
                this.child(self.render_ssh_auth_prompt(cx))
            })
            .when_some(self.background_notice.clone(), |this, notice| {
                this.child(
                    div()
                        .id("background-sessions-notice")
                        .absolute()
                        .left(px(18.0 * zoom))
                        .bottom(px(18.0 * zoom))
                        .max_w(px(560.0 * zoom))
                        .rounded_md()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::surface_muted())
                        .px_3()
                        .py_2()
                        .text_size(px(11.0))
                        .text_color(Palette::foreground())
                        .child(notice)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.background_notice = None;
                                cx.notify();
                            }),
                        ),
                )
            })
    }
}

fn clamp_pixels(value: Pixels, minimum: Pixels, maximum: Pixels) -> Pixels {
    if value < minimum {
        minimum
    } else if value > maximum {
        maximum
    } else {
        value
    }
}

fn tab_menu_positions(
    anchor: Point<Pixels>,
    viewport_width: Pixels,
    viewport_height: Pixels,
) -> (Pixels, Pixels, Pixels, Pixels) {
    let menu_width = px(212.0);
    let menu_height = px(174.0);
    let submenu_width = px(180.0);
    let submenu_height = px(250.0);
    let left = clamp_pixels(
        anchor.x,
        px(8.0),
        pixels_max(px(8.0), viewport_width - menu_width - px(8.0)),
    );
    let top = clamp_pixels(
        anchor.y,
        px(42.0),
        pixels_max(px(42.0), viewport_height - menu_height - px(8.0)),
    );
    let submenu_left = if left + menu_width + submenu_width + px(12.0) <= viewport_width {
        left + menu_width - px(4.0)
    } else {
        pixels_max(px(8.0), left - submenu_width + px(4.0))
    };
    let submenu_top = clamp_pixels(
        top + px(128.0),
        px(42.0),
        pixels_max(px(42.0), viewport_height - submenu_height - px(8.0)),
    );
    (left, top, submenu_left, submenu_top)
}

fn pixels_max(left: Pixels, right: Pixels) -> Pixels {
    if left > right { left } else { right }
}

/// Caption-button width the top bar reserves for platform window controls: three Windows
/// caption buttons off-Windows it is zero, so the macOS/Linux top-bar layout is unchanged.
const WINDOWS_CAPTION_BUTTON_WIDTH: f32 = 46.0;

fn windows_caption_buttons_width(zoom: f32) -> f32 {
    if cfg!(target_os = "windows") {
        WINDOWS_CAPTION_BUTTON_WIDTH * 3.0 * zoom
    } else {
        0.0
    }
}

/// Right-edge minimize/maximize/close for Windows, in the native caption order and semantics.
/// `TitlebarOptions::appears_transparent` maps to `hide_title_bar` in GPUI's Windows backend, so
/// without these the window would have no controls at all. Each button registers a
/// `WindowControlArea` hitbox; GPUI's `WM_NCHITTEST` translates it to `HTMINBUTTON`/
/// `HTMAXBUTTON`/`HTCLOSE` and the system action runs on release (close still flows through the
/// workspace's `on_window_should_close`), so behavior matches the native caption. Off Windows
/// this returns `None`: `AppKit` draws macOS traffic lights on the left, and this app must not
/// duplicate them.
fn windows_caption_buttons(zoom: f32) -> Option<AnyElement> {
    if !cfg!(target_os = "windows") {
        return None;
    }
    let min_glyph: AnyElement = div()
        .w(px(11.0 * zoom))
        .h(px(1.5 * zoom))
        .bg(Palette::muted())
        .into_any_element();
    let max_glyph: AnyElement = div()
        .w(px(11.0 * zoom))
        .h(px(11.0 * zoom))
        .border_1()
        .border_color(Palette::muted())
        .rounded_sm()
        .into_any_element();
    let close_glyph: AnyElement = div()
        .text_size(px(14.0 * zoom))
        .child("\u{d7}")
        .into_any_element();
    Some(
        div()
            .id("windows-caption-buttons")
            .flex()
            .items_center()
            .h_full()
            .flex_shrink_0()
            .child(windows_caption_button(
                "windows-caption-minimize",
                WindowControlArea::Min,
                zoom,
                min_glyph,
                false,
            ))
            .child(windows_caption_button(
                "windows-caption-maximize",
                WindowControlArea::Max,
                zoom,
                max_glyph,
                false,
            ))
            .child(windows_caption_button(
                "windows-caption-close",
                WindowControlArea::Close,
                zoom,
                close_glyph,
                true,
            ))
            .into_any_element(),
    )
}

fn windows_caption_button(
    id: &'static str,
    area: WindowControlArea,
    zoom: f32,
    glyph: AnyElement,
    close: bool,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px(WINDOWS_CAPTION_BUTTON_WIDTH * zoom))
        .h_full()
        .flex_shrink_0()
        .cursor_pointer()
        // The close hover is the native Windows red; min/max get the ordinary surface hover.
        .when(!close, |this| {
            this.text_color(Palette::muted())
                .hover(|this| this.bg(Palette::surface_raised()))
        })
        .when(close, |this| {
            this.text_color(Palette::foreground()).hover(|this| {
                this.bg(gpui::rgb(0xe8_1123))
                    .text_color(gpui::rgb(0xff_ffff))
            })
        })
        .window_control_area(area)
        .child(glyph)
}

fn rgba_opacity(mut color: gpui::Rgba, factor: f32) -> gpui::Rgba {
    color.a *= factor.clamp(0.0, 1.0);
    color
}

/// Resolve a tab label from the tab's **focused** pane.
///
/// Splitting a tab adds panes without changing the tab, and focus can move between them at any
/// time. The label therefore has to be recomputed from the live focused pane on every render;
/// caching the pane that was active when the tab opened would leave the strip naming the wrong
/// directory and running command after a split.
fn focused_pane_tab_title(
    running_command: Option<String>,
    remote: bool,
    remote_label: Option<String>,
    directory_name: String,
) -> String {
    if remote {
        running_command
            .filter(|command| command != "ssh")
            .or(remote_label)
            .unwrap_or_else(|| "SSH session".to_owned())
    } else {
        running_command.unwrap_or(directory_name)
    }
}

fn ssh_host_tab_title(host: &SshHost) -> String {
    let label = host.label.trim();
    if label.is_empty() {
        host.display_address()
    } else {
        label.to_owned()
    }
}

/// Body of a tab tooltip: the untruncated working directory and, while a command runs, the
/// complete command line.
///
/// The path is wrapped rather than shortened — a directory can be arbitrarily long, and showing
/// an abbreviated path here would reproduce exactly the problem the tooltip exists to solve.
/// The result is erased to `AnyElement` because the tooltip builder must outlive the render that
/// produced it, so nothing here may borrow from the caller's strings.
fn tab_tooltip_content(cwd: String, command: Option<String>, remote: bool) -> AnyElement {
    let labelled = |label: &'static str, value: String| {
        div()
            .flex()
            .flex_col()
            .gap_0p5()
            .child(
                div()
                    .text_size(px(9.0))
                    .text_color(Palette::muted())
                    .child(label),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(Palette::foreground())
                    .child(value),
            )
    };

    let mut column = div()
        .flex()
        .flex_col()
        .gap_2()
        .max_w(px(560.0))
        .child(labelled(
            if remote {
                "Remote directory"
            } else {
                "Working directory"
            },
            cwd,
        ));
    if let Some(command) = command {
        column = column.child(labelled("Running command", command));
    }
    column.into_any_element()
}

fn user_home_directory() -> Option<PathBuf> {
    resolve_user_home(std::env::var_os("HOME"))
}

fn resolve_user_home(home: Option<std::ffi::OsString>) -> Option<PathBuf> {
    let home = PathBuf::from(home?);
    if home.as_os_str().is_empty() {
        return None;
    }
    home.is_dir().then_some(home)
}

/// Space reserved on the left of the titlebar for `AppKit`'s traffic lights.
///
/// Fullscreen draws its own title bar above the window, so the reserve must disappear; otherwise
/// the empty left band is exactly the artefact the polish list reports.
fn traffic_light_inset(window: &Window, zoom: f32) -> f32 {
    if cfg!(target_os = "macos") && !window.is_fullscreen() {
        78.0 * zoom
    } else {
        8.0 * zoom
    }
}

/// Tintable line icon for the chrome.
fn action_icon(data: &'static [u8], size: f32) -> impl IntoElement {
    gpui::svg()
        .data(data)
        .w(px(size))
        .h(px(size))
        .text_color(Palette::muted())
}

/// Kind glyph for a tab pill. Assets, not font glyphs, so every platform renders them the same.
#[derive(Clone, Copy)]
enum TabKindIcon {
    Terminal,
    Ssh,
    Project,
}

fn tab_kind_icon(kind: TabKindIcon, leaf_count: usize, zoom: f32) -> impl IntoElement {
    let data: &'static [u8] = match kind {
        TabKindIcon::Terminal => include_bytes!("../assets/icons/session.svg"),
        TabKindIcon::Ssh => include_bytes!("../assets/icons/ssh.svg"),
        TabKindIcon::Project => include_bytes!("../assets/icons/tab-project.svg"),
    };
    let color = match kind {
        TabKindIcon::Ssh => Palette::accent(),
        TabKindIcon::Terminal | TabKindIcon::Project => Palette::faint(),
    };
    let mut stack = div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w(px(16.0 * zoom))
        .h(px(16.0 * zoom));
    if leaf_count > 1 {
        // Stacked-card cascade: a smaller translucent copy peeks out behind the kind icon.
        stack = stack.child(
            gpui::svg()
                .data(data)
                .absolute()
                .left(px(4.0 * zoom))
                .top(px(-zoom))
                .w(px(10.0 * zoom))
                .h(px(10.0 * zoom))
                .opacity(0.45)
                .text_color(color),
        );
    }
    stack.child(
        gpui::svg()
            .data(data)
            .w(px(14.0 * zoom))
            .h(px(14.0 * zoom))
            .text_color(color),
    )
}

/// A removed tab pill during its close animation.
fn closing_tab_slot(ghost: &ClosingTabGhost, zoom: f32) -> AnyElement {
    let presence = ghost.presence.position().clamp(0.0, 1.0);
    let width = (ghost.width * presence).max(0.0);
    div()
        .w(px(width))
        .h_full()
        .min_h(px(0.0))
        .flex_shrink_0()
        // The tab before the ghost keeps its trailing gap after the ghost is gone; only the
        // ghost's own gap disappears, so the plus button does not jump on the final removal.
        .mr(px(2.0 * zoom * presence))
        .overflow_hidden()
        .whitespace_nowrap()
        .rounded_md()
        .bg(Palette::surface())
        .opacity(presence)
        .child(
            div()
                .h_full()
                .flex()
                .items_center()
                .px(px(8.0 * zoom))
                .text_size(px(11.0 * zoom))
                .text_color(Palette::muted())
                .child(ghost.title.clone()),
        )
        .when_some(ghost.color.strip(), |this, strip| {
            this.child(
                div()
                    .absolute()
                    .left(px(7.0 * zoom))
                    .right(px(7.0 * zoom))
                    .bottom(px(2.0 * zoom))
                    .h(px(2.0 * zoom))
                    .rounded_full()
                    .bg(strip),
            )
        })
        .into_any_element()
}

/// A removed vertical-rail row during its close animation.
fn closing_tab_row(ghost: &ClosingTabGhost, zoom: f32) -> AnyElement {
    let presence = ghost.presence.position().clamp(0.0, 1.0);
    let height = (28.0 * zoom * presence).max(0.0);
    div()
        .h(px(height))
        .w_full()
        .min_h(px(0.0))
        .flex_shrink_0()
        .overflow_hidden()
        .rounded_md()
        .bg(Palette::surface())
        .opacity(presence)
        .child(
            div()
                .h(px(28.0 * zoom))
                .flex()
                .items_center()
                .px_2()
                .text_size(px(11.0 * zoom))
                .text_color(Palette::muted())
                .child(ghost.title.clone()),
        )
        .into_any_element()
}

/// Trim a long tab name at the end with an ellipsis.
///
/// Tabs are read left-to-right: showing the head plus `…` keeps the beginning of the project or
/// command recognisable, while the previous tail-only slicing showed the least distinctive part.
fn ellipsize_end(value: &str, max_chars: usize) -> String {
    let normalized = value.trim();
    let count = normalized.chars().count();
    if count <= max_chars || max_chars < 2 {
        return normalized.to_owned();
    }
    let mut trimmed = normalized
        .chars()
        .take(max_chars.saturating_sub(1))
        .collect::<String>();
    trimmed.push('…');
    trimmed
}

/// Index of the vertical-rail row under the pointer for drag reordering.
///
/// The rail is a column with a fixed row pitch; clamping at both ends matches the horizontal
/// strip, where dragging past an edge inserts at the first or last slot.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn vertical_tab_drop_index(pointer_offset: f32, row_pitch: f32, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let index = if pointer_offset <= 0.0 {
        0
    } else {
        (pointer_offset / row_pitch).floor() as usize
    };
    index.min(count - 1)
}

/// Width-aware tab title truncation.
///
/// Tabs no longer truncate at a fixed character count and no longer rely on an ellipsis mask:
/// the slot width decides how many monospace glyphs fit. The minimum is the first glyph plus `…`
/// so a narrow pill never shows an empty title.
fn ellipsize_tab_title(
    value: &str,
    slot_width: Pixels,
    font_size_px: f32,
    gutter_px: f32,
) -> String {
    let normalized = value.trim();
    if normalized.is_empty() {
        return String::new();
    }
    let available = (f32::from(slot_width) - gutter_px).max(0.0);
    // The tab font is monospace; a 0.62 em advance is a safe estimate for the UI face and keeps
    // the result conservative so the `…` is always visible instead of clipped.
    let char_width = (font_size_px * 0.62).max(4.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let max_chars = (available / char_width).floor() as usize;
    if max_chars >= normalized.chars().count() {
        return normalized.to_owned();
    }
    if max_chars < 2 {
        let first = normalized.chars().next().unwrap_or('…');
        return format!("{first}…");
    }
    ellipsize_end(normalized, max_chars)
}

/// Content-sized tab slot width (Rex model).
///
/// A tab wants a comfortable reading width and only shrinks when the window cannot hold that
/// width for every visible slot. The rest of the titlebar stays blank and draggable instead of
/// stretching the pills. The inline `+` and the inter-slot gaps are subtracted first so the last
/// slot's right edge and close cross never clip.
#[allow(clippy::cast_precision_loss, clippy::cast_sign_loss)]
fn tab_slot_width(visible_tab_count: usize, available_width: Pixels, zoom: f32) -> Pixels {
    if visible_tab_count == 0 {
        return px(0.0);
    }
    let preferred_tab_width = px(176.0 * zoom);
    let gap_budget = px(visible_tab_count.saturating_sub(1) as f32 * 2.0 * zoom);
    let tabs_available = pixels_max(
        available_width - px(38.0 * zoom) - gap_budget - px(2.0 * zoom),
        px(0.0),
    );
    let fitted = tabs_available / visible_tab_count as f32;
    clamp_pixels(
        fitted.min(preferred_tab_width),
        px(44.0 * zoom),
        px(244.0 * zoom),
    )
}

fn tail_tab_title(value: &str, max_chars: usize) -> (String, bool) {
    let normalized = value.trim();
    let count = normalized.chars().count();
    if count <= max_chars {
        return (normalized.to_owned(), false);
    }
    let tail = normalized
        .chars()
        .skip(count.saturating_sub(max_chars))
        .collect::<String>();
    (tail, true)
}

fn brief_ssh_detail(detail: &str) -> String {
    const MAX_CHARS: usize = 96;
    let normalized = detail.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() <= MAX_CHARS {
        return normalized;
    }
    let mut value = normalized.chars().take(MAX_CHARS).collect::<String>();
    value.push('…');
    value
}

fn ai_provider_selection_label(current: Option<&str>, providers: &[AiProviderProfile]) -> String {
    current
        .and_then(|id| providers.iter().find(|profile| profile.id == id))
        .map_or_else(|| "None".to_owned(), |profile| profile.name.clone())
}

fn settings_section_description(section: SettingsSection) -> &'static str {
    match section {
        SettingsSection::General => {
            "Core application controls that take effect immediately and persist locally."
        }
        SettingsSection::Terminal => {
            "Terminal rendering and scrollback values used by current and future panes."
        }
        SettingsSection::ShellIntegration => {
            "Manage the explicit shell integration used for semantic blocks and CWD metadata."
        }
        SettingsSection::Appearance => "Appearance mode, typography, zoom and window composition.",
        SettingsSection::Themes => {
            "Dark and light terminal themes with live previews. The Merino pair is the default."
        }
        SettingsSection::Ergonomics => {
            "Native history, completion, suggestions, path highlighting and Git context."
        }
        SettingsSection::ReviewSearch => {
            "Read-only Git review and the presentation of bounded Workspace Search file previews."
        }
        SettingsSection::Ai => {
            "Explicit AI assistance, local Cactus tips, optional online fallback and named provider profiles."
        }
        SettingsSection::HistoryPrivacy => {
            "Local history retention, status and destructive cleanup controls."
        }
        SettingsSection::Debug => {
            "Persisted logging, diagnostics snapshots and conservative repair tools for terminal/history state."
        }
        SettingsSection::KeyboardShortcuts => "Primary navigation and command-editor shortcuts.",
        SettingsSection::About => {
            "Build identity and architecture summary for this Nexus installation."
        }
    }
}

fn settings_section_matches(section: SettingsSection, label: &str, search: &str) -> bool {
    label.to_lowercase().contains(search)
        || settings_section_description(section)
            .to_lowercase()
            .contains(search)
        || SETTINGS_SEARCH_ENTRIES
            .iter()
            .copied()
            .any(|entry| entry.section == section && settings_entry_matches(entry, search))
}

fn settings_entry_matches(entry: SettingsSearchEntry, search: &str) -> bool {
    entry.title.to_lowercase().contains(search)
        || entry.keywords.to_lowercase().contains(search)
        || entry.section.title().to_lowercase().contains(search)
}

fn shortcut_row(title: &'static str, shortcut: &'static str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .mt_3()
        .rounded_md()
        .border_1()
        .border_color(Palette::border())
        .bg(Palette::surface())
        .px_3()
        .py_2()
        .child(
            div()
                .text_size(px(11.0))
                .text_color(Palette::foreground())
                .child(title),
        )
        .child(
            div()
                .font_family("Menlo")
                .text_size(px(10.0))
                .text_color(Palette::muted())
                .child(shortcut),
        )
}

fn section_title(label: &'static str) -> impl IntoElement {
    div()
        .text_size(px(20.0))
        .text_color(Palette::foreground())
        .child(label)
}

fn settings_section_icon(section: SettingsSection) -> impl IntoElement {
    // Saturated, fixed gradient pairs rather than theme-muted tokens: these are the app's
    // identity marks, and they should stay vivid on every theme. Oklab interpolation keeps the
    // midpoint from turning grey the way sRGB does.
    let (from, to, data): (u32, u32, &'static [u8]) = match section {
        SettingsSection::General => (
            0x6d_5ef8,
            0x22_d3ee,
            include_bytes!("../assets/icons/settings-general.svg"),
        ),
        SettingsSection::Terminal => (
            0x10_b981,
            0x3b_82f6,
            include_bytes!("../assets/icons/settings-terminal.svg"),
        ),
        SettingsSection::ShellIntegration => (
            0xf4_72b6,
            0x8b_5cf6,
            include_bytes!("../assets/icons/settings-shell.svg"),
        ),
        SettingsSection::Appearance => (
            0xf5_9e0b,
            0xec_4899,
            include_bytes!("../assets/icons/settings-appearance.svg"),
        ),
        SettingsSection::Themes => (
            0x06_b6d4,
            0xa8_55f7,
            include_bytes!("../assets/icons/settings-themes.svg"),
        ),
        SettingsSection::Ergonomics => (
            0x63_66f1,
            0x06_b6d4,
            include_bytes!("../assets/icons/settings-ergonomics.svg"),
        ),
        SettingsSection::ReviewSearch => (
            0x14_b8a6,
            0x63_66f1,
            include_bytes!("../assets/icons/settings-search.svg"),
        ),
        SettingsSection::Ai => (
            0xfb_7185,
            0xf5_9e0b,
            include_bytes!("../assets/icons/settings-ai.svg"),
        ),
        SettingsSection::HistoryPrivacy => (
            0x3b_82f6,
            0x8b_5cf6,
            include_bytes!("../assets/icons/settings-history.svg"),
        ),
        SettingsSection::Debug => (
            0xef_4444,
            0xf9_730e,
            include_bytes!("../assets/icons/settings-debug.svg"),
        ),
        SettingsSection::KeyboardShortcuts => (
            0x64_748b,
            0x94_a3b8,
            include_bytes!("../assets/icons/settings-shortcuts.svg"),
        ),
        SettingsSection::About => (
            0x0e_a5e9,
            0x63_66f1,
            include_bytes!("../assets/icons/settings-about.svg"),
        ),
    };
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .size(px(24.0))
        .rounded(px(7.0))
        .bg(gpui::linear_gradient(
            135.0,
            gpui::linear_color_stop(gpui::rgba((from << 8) | 0xff), 0.0),
            gpui::linear_color_stop(gpui::rgba((to << 8) | 0xff), 1.0),
        )
        .color_space(gpui::ColorSpace::Oklab))
        .child(
            gpui::svg()
                .data(data)
                .w(px(14.0))
                .h(px(14.0))
                .text_color(gpui::rgba(0xffff_ffff)),
        )
}

fn appearance_mode_row(
    selected: nexus_domain::config::AppearanceMode,
    system: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    light: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    dark: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    use nexus_domain::config::AppearanceMode;
    div()
        .flex()
        .flex_col()
        .gap_4()
        .px_4()
        .py_4()
        .border_b_1()
        .border_color(Palette::border())
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(Palette::foreground())
                        .child("Appearance"),
                )
                .child(
                    div()
                        .max_w(px(460.0))
                        .text_size(px(10.5))
                        .text_color(Palette::muted())
                        .child(
                            "System follows the macOS appearance; Light and Dark pin one theme.",
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .gap_3()
                .child(appearance_mode_card(
                    "appearance-mode-system",
                    "System",
                    AppearanceMode::System,
                    selected == AppearanceMode::System,
                    system,
                ))
                .child(appearance_mode_card(
                    "appearance-mode-light",
                    "Light",
                    AppearanceMode::Light,
                    selected == AppearanceMode::Light,
                    light,
                ))
                .child(appearance_mode_card(
                    "appearance-mode-dark",
                    "Dark",
                    AppearanceMode::Dark,
                    selected == AppearanceMode::Dark,
                    dark,
                )),
        )
}

fn appearance_mode_card(
    id: &'static str,
    label: &'static str,
    mode: nexus_domain::config::AppearanceMode,
    active: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .cursor_pointer()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(px(172.0))
                .h(px(98.0))
                .rounded_lg()
                .border_2()
                .border_color(if active {
                    Palette::accent()
                } else {
                    Palette::border()
                })
                .bg(if active {
                    Palette::accent_soft()
                } else {
                    Palette::surface()
                })
                .when(!active, |this| {
                    this.hover(|this| this.border_color(Palette::active_border()))
                })
                .child(appearance_mode_preview(mode)),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(if active {
                    Palette::foreground()
                } else {
                    Palette::muted()
                })
                .child(label),
        )
        .on_click(listener)
}

/// Rex-style miniature window for the three appearance cards: a framed window with traffic
/// lights and two content panes. System shows the light/dark split, Light and Dark show one mode.
fn appearance_mode_preview(mode: nexus_domain::config::AppearanceMode) -> impl IntoElement {
    use nexus_domain::config::AppearanceMode;
    let window_bg = match mode {
        AppearanceMode::System => gpui::rgb(0x0014_1618),
        AppearanceMode::Light => gpui::rgb(0x00f7_f7f5),
        AppearanceMode::Dark => gpui::rgb(0x0012_1416),
    };
    let bar_bg = match mode {
        AppearanceMode::System => gpui::rgb(0x0020_2427),
        AppearanceMode::Light => gpui::rgb(0x00ea_eae6),
        AppearanceMode::Dark => gpui::rgb(0x001e_2225),
    };
    let left_bg = match mode {
        AppearanceMode::System => gpui::rgb(0x00f2_f2ef),
        AppearanceMode::Light => gpui::rgb(0x00ff_ffff),
        AppearanceMode::Dark => gpui::rgb(0x0017_1b1e),
    };
    let right_bg = match mode {
        AppearanceMode::System => gpui::rgb(0x0010_1214),
        AppearanceMode::Light => gpui::rgb(0x00f4_f4f1),
        AppearanceMode::Dark => gpui::rgb(0x000c_0e10),
    };
    let line = if matches!(mode, AppearanceMode::Light) {
        gpui::rgb(0x00d8_d8d2)
    } else if matches!(mode, AppearanceMode::Dark) {
        gpui::rgb(0x002b_3034)
    } else {
        gpui::rgb(0x007a_8288)
    };
    div()
        .flex()
        .flex_col()
        .w(px(108.0))
        .h(px(68.0))
        .overflow_hidden()
        .rounded_md()
        .border_1()
        .border_color(Palette::border())
        .bg(window_bg)
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .h(px(13.0))
                .w_full()
                .px(px(6.0))
                .bg(bar_bg)
                .child(dot(gpui::rgb(0x00ff_5f57)))
                .child(dot(gpui::rgb(0x00fe_bc2e)))
                .child(dot(gpui::rgb(0x0028_c840))),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .w_full()
                .child(pane_preview(left_bg, line))
                .child(
                    div()
                        .w(px(2.0))
                        .h_full()
                        .bg(if matches!(mode, AppearanceMode::System) {
                            Palette::accent()
                        } else {
                            line
                        }),
                )
                .child(pane_preview(right_bg, line)),
        )
}

fn dot(color: gpui::Rgba) -> impl IntoElement {
    div().w(px(3.5)).h(px(3.5)).rounded_full().bg(color)
}

fn pane_preview(background: gpui::Rgba, line: gpui::Rgba) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .flex_1()
        .h_full()
        .bg(background)
        .p(px(5.0))
        .child(div().h(px(2.0)).w(px(20.0)).rounded_full().bg(line))
        .child(div().h(px(2.0)).w(px(14.0)).rounded_full().bg(line))
        .child(div().h(px(2.0)).w(px(17.0)).rounded_full().bg(line))
}

fn theme_preview() -> impl IntoElement {
    div()
        .relative()
        .w(px(132.0))
        .h(px(62.0))
        .rounded_md()
        .bg(Palette::surface_muted())
        .border_1()
        .border_color(Palette::border())
        .child(
            div()
                .absolute()
                .left(px(12.0))
                .top(px(13.0))
                .font_family("Menlo")
                .text_size(px(8.5))
                .text_color(Palette::success())
                .child("❯ cargo run"),
        )
        .child(
            div()
                .absolute()
                .left(px(12.0))
                .bottom(px(10.0))
                .w(px(2.0))
                .h(px(12.0))
                .bg(Palette::accent()),
        )
}

fn running_command_layout_row(
    selected: RunningCommandPresentation,
    persistent_listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    warp_listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_6()
        .px_4()
        .py_3()
        .border_b_1()
        .border_color(Palette::border())
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(Palette::foreground())
                        .child("Running command layout"),
                )
                .child(
                    div()
                        .max_w(px(500.0))
                        .text_size(px(10.5))
                        .text_color(Palette::muted())
                        .child("Choose a locked command bar with full PTY key routing, or a Warp-style block flow that hides only the editor while a command runs."),
                ),
        )
        .child(
            div()
                .flex()
                .w(px(300.0))
                .rounded_lg()
                .border_1()
                .border_color(Palette::border())
                .bg(Palette::background())
                .p_1()
                .child(running_command_layout_option(
                    "running-layout-persistent",
                    "Pinned command bar",
                    matches!(selected, RunningCommandPresentation::PersistentComposer),
                    persistent_listener,
                ))
                .child(running_command_layout_option(
                    "running-layout-warp",
                    "Warp-style blocks",
                    matches!(selected, RunningCommandPresentation::WarpLike),
                    warp_listener,
                )),
        )
}

fn running_command_layout_option(
    id: &'static str,
    label: &'static str,
    active: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex_1()
        .rounded_md()
        .px_3()
        .py_2()
        .cursor_pointer()
        .text_size(px(10.5))
        .text_color(if active {
            Palette::foreground()
        } else {
            Palette::muted()
        })
        .bg(if active {
            Palette::surface_raised()
        } else {
            Palette::background()
        })
        .hover(|this| this.bg(Palette::surface_raised()))
        .child(label)
        .on_click(listener)
}

const UI_FONT_CHOICES: &[&str] = &[".SystemUIFont", "Helvetica Neue", "Inter"];

fn update_install_mode_label(mode: InstallMode) -> String {
    match mode {
        InstallMode::AppBundle => {
            "Application bundle · staged self-update boundary available".to_owned()
        }
        InstallMode::Portable => {
            "Portable executable · staged replacement boundary available".to_owned()
        }
        InstallMode::ManagedPackage => {
            "Managed package · built-in updater will never overwrite it".to_owned()
        }
        InstallMode::Unknown => "Unknown install mode · self-update disabled".to_owned(),
    }
}

fn font_probe_width(window: &mut Window, family: &str, text: &'static str) -> f32 {
    let text: SharedString = text.into();
    let run = TextRun {
        len: text.len(),
        font: font(family.to_owned()),
        color: Palette::foreground().into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text, px(14.0), &[run], None)
        .width
        .into()
}

fn font_family_is_terminal_monospace(window: &mut Window, family: &str) -> bool {
    // GPUI 0.2.2 exposes renderer-visible family names but not fixed-pitch metadata. Use a
    // conservative two-stage terminal gate: reject known symbol/icon families first, then probe
    // several representative terminal strings through the same shaper used by terminal paint.
    // This is intentionally stricter than the old i/W-only test, which could accept a symbol
    // family when both probes silently fell back to the same monospace font.
    if !terminal_font_family_name_is_usable(family) {
        return false;
    }
    let narrow = font_probe_width(window, family, "iiiiiiii");
    let wide = font_probe_width(window, family, "WWWWWWWW");
    let terminal = font_probe_width(window, family, "Aa0_|/-+[]{}");
    let repeated = font_probe_width(window, family, "00000000");
    narrow.is_finite()
        && wide.is_finite()
        && terminal.is_finite()
        && repeated.is_finite()
        && narrow > 0.0
        && terminal > 0.0
        && (narrow - wide).abs() <= 0.75
        && (narrow - repeated).abs() <= 0.75
}

fn next_font_family(current: &str, choices: &[&str]) -> String {
    let index = choices
        .iter()
        .position(|candidate| candidate.eq_ignore_ascii_case(current))
        .unwrap_or(0);
    choices[(index + 1) % choices.len()].to_owned()
}

fn setting_choice_row(
    title: &'static str,
    value: String,
    id: &'static str,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .gap_4()
        .px_4()
        .py_3()
        .border_b_1()
        .border_color(Palette::border())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
                .text_color(Palette::foreground())
                .child(title),
        )
        .child(
            div()
                .id(id)
                .flex()
                .items_center()
                .flex_shrink_0()
                .gap_2()
                .w(px(220.0))
                .max_w(px(220.0))
                .rounded_md()
                .border_1()
                .border_color(Palette::border())
                .bg(Palette::surface())
                .px_3()
                .py_2()
                .cursor_pointer()
                .text_size(px(10.5))
                .text_color(Palette::muted())
                .hover(|this| this.bg(Palette::surface_raised()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(value),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(Palette::accent())
                        .child("⌄"),
                )
                .on_click(listener),
        )
}

fn setting_stepper_row(
    title: &'static str,
    value: String,
    minus_id: &'static str,
    plus_id: &'static str,
    minus: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    plus: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .gap_4()
        .px_4()
        .py_3()
        .border_b_1()
        .border_color(Palette::border())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
                .text_color(Palette::foreground())
                .child(title),
        )
        .child(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .rounded_md()
                .border_1()
                .border_color(Palette::border())
                .bg(Palette::surface())
                .child(
                    div()
                        .id(minus_id)
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(30.0))
                        .h(px(30.0))
                        .cursor_pointer()
                        .text_color(Palette::muted())
                        .hover(|this| this.bg(Palette::surface_raised()))
                        .child("−")
                        .on_click(minus),
                )
                .child(
                    div()
                        .min_w(px(82.0))
                        .px_3()
                        .text_size(px(10.5))
                        .text_color(Palette::foreground())
                        .child(value),
                )
                .child(
                    div()
                        .id(plus_id)
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(30.0))
                        .h(px(30.0))
                        .cursor_pointer()
                        .text_color(Palette::muted())
                        .hover(|this| this.bg(Palette::surface_raised()))
                        .child("+")
                        .on_click(plus),
                ),
        )
}

fn typography_column(label: &'static str, control: AnyElement) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(
            div()
                .text_size(px(9.5))
                .text_color(Palette::muted())
                .child(label),
        )
        .child(control)
}

fn tiny_step_button(
    id: &'static str,
    label: &'static str,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(20.0))
        .rounded_md()
        .border_1()
        .border_color(Palette::border())
        .bg(Palette::surface_raised())
        .cursor_pointer()
        .text_size(px(10.0))
        .text_color(Palette::muted())
        .hover(|this| {
            this.text_color(Palette::foreground())
                .bg(Palette::surface())
        })
        .child(label)
        .on_click(listener)
}

/// Live sample drawn with the configured monospace face and the active theme's terminal colors.
/// This is the same palette the grid uses, so changing the font or theme updates the preview
/// immediately.
fn terminal_text_preview(config: &AppConfig) -> impl IntoElement {
    let theme = nexus_domain::theme::active_theme();
    let family = config.terminal.resolved_font_family().to_owned();
    let size_value = config.effective_terminal_font_size().clamp(9.0, 13.0);
    let size = px(size_value);
    let accent = crate::theme::domain_color(theme.ui.accent);
    let success = crate::theme::domain_color(theme.ui.success);
    let foreground = crate::theme::domain_color(theme.terminal_foreground);
    let muted = crate::theme::domain_color(theme.ui.muted);
    div()
        .mx_4()
        .my_3()
        .rounded(px(9.0))
        .border_1()
        .border_color(crate::theme::domain_color(theme.ui.border))
        .bg(crate::theme::domain_color(theme.terminal_background))
        .p_3()
        .font_family(family)
        .text_size(size)
        .line_height(px(size_value * config.terminal.line_height))
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_color(accent).child("~/dev/terminal_warp2"))
                .child(div().text_color(success).child("main")),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_color(muted).child("$"))
                .child(div().text_color(foreground).child("seq 1 3")),
        )
        .child(div().text_color(foreground).child("1"))
        .child(div().text_color(foreground).child("2"))
        .child(div().text_color(foreground).child("3"))
}

fn toggle_row(
    title: &'static str,
    description: &'static str,
    enabled: bool,
    id: impl Into<gpui::ElementId>,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let id: gpui::ElementId = id.into();
    div()
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .gap_4()
        .px_4()
        .py_3()
        .border_b_1()
        .border_color(Palette::border())
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .pr_3()
                .gap_1()
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(11.5))
                        .text_color(Palette::foreground())
                        .child(title),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(10.5))
                        .text_color(Palette::muted())
                        .child(description),
                ),
        )
        .child(
            div()
                .id(id.clone())
                .relative()
                .flex_shrink_0()
                .w(px(42.0))
                .h(px(22.0))
                .rounded_full()
                .cursor_pointer()
                .bg(if enabled {
                    Palette::accent()
                } else {
                    Palette::surface_raised()
                })
                .child(
                    div()
                        .absolute()
                        .top(px(2.0))
                        .size(px(18.0))
                        .rounded_full()
                        .bg(if enabled {
                            gpui::rgba(0xffff_ffff)
                        } else {
                            Palette::muted()
                        })
                        .with_animation(
                            (id, if enabled { "on" } else { "off" }),
                            gpui::Animation::new(Duration::from_millis(160))
                                .with_easing(gpui::ease_out_quint()),
                            move |this, delta| {
                                let progress = if enabled { delta } else { 1.0 - delta };
                                this.left(px(2.0 + 20.0 * progress))
                            },
                        ),
                )
                .on_click(listener),
        )
}

fn setting_value_row(title: &'static str, value: String) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .gap_4()
        .px_4()
        .py_3()
        .border_b_1()
        .border_color(Palette::border())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
                .text_color(Palette::foreground())
                .child(title),
        )
        .child(
            div()
                .flex_shrink_0()
                .w(px(290.0))
                .max_w(px(290.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .rounded_md()
                .border_1()
                .border_color(Palette::border())
                .bg(Palette::surface())
                .px_3()
                .py_2()
                .text_size(px(10.5))
                .text_color(Palette::muted())
                .child(value),
        )
}

/// Compact byte count for the log settings card.
///
/// Computed in integer arithmetic: the values shown here reach gigabytes, and routing them
/// through `f64` would round them rather than format them.
fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut unit = 0usize;
    let mut divisor = 1u64;
    while bytes / divisor >= 1024 && unit + 1 < UNITS.len() {
        divisor *= 1024;
        unit += 1;
    }
    if unit == 0 {
        return format!("{bytes} {}", UNITS[0]);
    }
    let whole = bytes / divisor;
    let tenths = (bytes % divisor) * 10 / divisor;
    format!("{whole}.{tenths} {}", UNITS[unit])
}

/// Open the log directory in the platform file manager.
///
/// Spawning a process here is deliberate and bounded: it happens only in response to an
/// explicit click, and a failure is reported through the settings notice rather than
/// swallowed.
fn reveal_in_file_manager(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg(path);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        // `silent_command` keeps the file manager out of a console window: Nexus is a GUI process,
        // and a plain spawn of a console program would allocate one.
        let mut command = nexus_process::silent_command("explorer");
        command.arg(path);
        command
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(path);
        command
    };
    let status = command.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "the file manager exited with status {status}"
        )))
    }
}

fn settings_action_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    destructive: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let label: SharedString = label.into();
    div()
        .id(id)
        .rounded_md()
        .border_1()
        .border_color(if destructive {
            Palette::danger()
        } else {
            Palette::border()
        })
        .px_3()
        .py_2()
        .cursor_pointer()
        .text_size(px(10.5))
        .text_color(if destructive {
            Palette::danger()
        } else {
            Palette::muted()
        })
        .hover(|this| this.bg(Palette::surface_raised()))
        .child(label)
        .on_click(listener)
}

fn dialog_button(
    id: &'static str,
    label: &'static str,
    destructive: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .rounded_md()
        .px_3()
        .py_2()
        .cursor_pointer()
        .bg(if destructive {
            Palette::danger()
        } else {
            Palette::surface()
        })
        .text_size(px(10.5))
        .text_color(if destructive {
            Palette::foreground()
        } else {
            Palette::muted()
        })
        .child(label)
        .on_click(listener)
}

fn remote_path_display(path: &RemotePath) -> String {
    match path.as_str() {
        "." => "~".to_owned(),
        value if value.starts_with("./") => format!("~/{}", &value[2..]),
        value => value.to_owned(),
    }
}

fn ellipsize_middle(value: &str, max_chars: usize) -> String {
    let chars = value.chars().collect::<Vec<_>>();
    if chars.len() <= max_chars || max_chars < 5 {
        return value.to_owned();
    }
    let available = max_chars - 1;
    let left = available / 2;
    let right = available - left;
    format!(
        "{}…{}",
        chars[..left].iter().collect::<String>(),
        chars[chars.len() - right..].iter().collect::<String>()
    )
}

fn remote_nav_button(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(24.0))
        .rounded_md()
        .text_size(px(15.0))
        .text_color(if enabled {
            Palette::foreground()
        } else {
            Palette::faint()
        })
        .child(label)
        .when(enabled, |this| {
            this.cursor_pointer()
                .hover(|this| this.bg(Palette::surface_raised()))
                .on_click(listener)
        })
}

fn ssh_icon(active: bool) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .opacity(if active { 1.0 } else { 0.86 })
        .child(
            gpui::svg()
                .data(include_bytes!("../assets/icons/ssh.svg"))
                .w(px(16.0))
                .h(px(16.0))
                .text_color(if active {
                    Palette::accent()
                } else {
                    Palette::muted()
                }),
        )
}
#[cfg(feature = "side-panel")]
fn side_panel_workspace_icon(active: bool) -> impl IntoElement {
    let color = if active {
        Palette::foreground()
    } else {
        Palette::muted()
    };
    div()
        .flex()
        .flex_col()
        .justify_between()
        .w(px(11.0))
        .h(px(11.0))
        .child(
            div()
                .flex()
                .justify_between()
                .child(
                    div()
                        .w(px(4.0))
                        .h(px(4.0))
                        .rounded_sm()
                        .border_1()
                        .border_color(color),
                )
                .child(
                    div()
                        .w(px(4.0))
                        .h(px(4.0))
                        .rounded_sm()
                        .border_1()
                        .border_color(color),
                ),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .child(
                    div()
                        .w(px(4.0))
                        .h(px(4.0))
                        .rounded_sm()
                        .border_1()
                        .border_color(color),
                )
                .child(
                    div()
                        .w(px(4.0))
                        .h(px(4.0))
                        .rounded_sm()
                        .border_1()
                        .border_color(color),
                ),
        )
}

#[cfg(feature = "side-panel")]
fn side_panel_ai_icon(active: bool) -> impl IntoElement {
    let color = if active {
        Palette::accent()
    } else {
        Palette::muted()
    };
    div()
        .flex()
        .items_center()
        .justify_center()
        .w(px(13.0))
        .h(px(12.0))
        .rounded_md()
        .border_1()
        .border_color(color)
        .text_size(px(7.0))
        .text_color(color)
        .child("AI")
}

#[cfg(feature = "side-panel")]
fn side_panel_ssh_icon(active: bool) -> impl IntoElement {
    let color = if active {
        Palette::foreground()
    } else {
        Palette::muted()
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .w(px(11.0))
        .h(px(12.0))
        .child(
            div()
                .flex()
                .justify_between()
                .w(px(8.0))
                .h(px(4.0))
                .child(div().w(px(2.0)).h_full().rounded_sm().bg(color))
                .child(div().w(px(2.0)).h_full().rounded_sm().bg(color)),
        )
        .child(div().w(px(8.0)).h(px(2.0)).rounded_sm().bg(color))
        .child(div().w(px(2.0)).h(px(4.0)).rounded_sm().bg(color))
}

#[cfg(feature = "side-panel")]
fn assistant_settings_button(
    configured: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id("open-ai-settings")
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w(px(30.0))
        .h(px(30.0))
        .rounded_md()
        .border_1()
        .border_color(if configured {
            Palette::border()
        } else {
            Palette::danger()
        })
        .bg(Palette::surface())
        .cursor_pointer()
        .text_size(px(12.0))
        .text_color(Palette::muted())
        .hover(|this| this.bg(Palette::surface_raised()))
        .child("⚙")
        .when(!configured, |this| {
            this.child(
                div()
                    .absolute()
                    .top(px(-4.0))
                    .right(px(-4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(13.0))
                    .h(px(13.0))
                    .rounded_full()
                    .bg(Palette::danger())
                    .text_size(px(8.0))
                    .text_color(Palette::background())
                    .child("!"),
            )
        })
        .on_click(listener)
}

#[cfg(feature = "side-panel")]
fn side_panel_tab(
    id: &'static str,
    icon: impl IntoElement,
    label: &'static str,
    count: usize,
    active: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap_1()
        .h(px(30.0))
        .min_w(px(if label == "Workspaces" { 104.0 } else { 62.0 }))
        .rounded_md()
        .border_1()
        .border_color(if active {
            Palette::accent_soft()
        } else {
            Palette::border()
        })
        .bg(if active {
            Palette::accent_soft()
        } else {
            Palette::surface()
        })
        .px_2()
        .cursor_pointer()
        .text_size(px(8.8))
        .text_color(if active {
            Palette::accent()
        } else {
            Palette::muted()
        })
        .hover(|this| this.bg(Palette::surface_raised()))
        .child(icon)
        .child(label)
        .when(count > 0, |this| {
            this.child(
                div()
                    .rounded_full()
                    .bg(Palette::background())
                    .px_1()
                    .py(px(1.0))
                    .text_size(px(7.5))
                    .text_color(Palette::faint())
                    .child(count.to_string()),
            )
        })
        .on_click(listener)
}

#[cfg(feature = "side-panel")]
fn side_panel_icon_button(
    id: &'static str,
    icon: &'static str,
    caption: &'static str,
    active: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap_1()
        .h(px(28.0))
        .min_w(px(58.0))
        .px_2()
        .rounded_md()
        .border_1()
        .border_color(if active {
            Palette::accent()
        } else {
            Palette::border()
        })
        .bg(if active {
            rgba_opacity(Palette::accent(), 0.12)
        } else {
            Palette::surface()
        })
        .cursor_pointer()
        .text_size(px(9.0))
        .text_color(if active {
            Palette::accent()
        } else {
            Palette::muted()
        })
        .hover(|this| {
            this.bg(Palette::surface_raised())
                .text_color(Palette::foreground())
        })
        .child(div().text_size(px(11.0)).child(icon))
        .child(caption)
        .on_click(listener)
}

fn form_input(label: &'static str, input: &Entity<InputState>) -> impl IntoElement {
    form_field(label, Input::new(input).appearance(false))
}

/// The multi-line sibling of [`form_input`]: the composer/assistant fields are `TextareaState`, and
/// gpui-base renders a different element for that kind.
fn form_textarea(label: &'static str, input: &Entity<TextareaState>) -> impl IntoElement {
    form_field(label, Textarea::new(input).appearance(false))
}

fn form_field(label: &'static str, input: impl IntoElement) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(px(9.5))
                .text_color(Palette::faint())
                .child(label),
        )
        .child(
            div()
                .rounded_md()
                .border_1()
                .border_color(Palette::border())
                .bg(Palette::surface_muted())
                .px_2()
                .py_1()
                .child(input),
        )
}

fn host_meta_chip(label: String) -> impl IntoElement {
    div()
        .rounded_md()
        .border_1()
        .border_color(Palette::border())
        .bg(Palette::background())
        .px_2()
        .py(px(2.0))
        .text_size(px(8.0))
        .text_color(Palette::faint())
        .child(label)
}

fn ssh_host_draft_from_existing(host: &SshHost) -> SshHostDraft {
    SshHostDraft {
        id: Some(host.id),
        label: host.label.clone(),
        hostname: host.hostname.clone(),
        port: host.port,
        username: host.username.clone(),
        ssh_config_alias: host.ssh_config_alias.clone(),
        folder: host.folder.clone(),
        tags: host.tags.clone(),
        platform: host.platform,
        favorite: host.favorite,
        auth_mode: host.auth_mode,
        identity_file: host.identity_file.clone(),
        keychain_ref: host.keychain_ref.clone(),
        proxy_jump: host.proxy_jump.clone(),
        initial_remote_path: host.initial_remote_path.clone(),
        remote_shell: host.remote_shell.clone(),
        remote_mode: host.remote_mode,
        host_key_policy: host.host_key_policy,
        color: host.color.clone(),
    }
}

fn parse_ssh_tags(value: &str) -> Vec<String> {
    let mut tags = Vec::new();
    for tag in value
        .split(',')
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
    {
        if tags
            .iter()
            .any(|known: &String| known.eq_ignore_ascii_case(tag))
        {
            continue;
        }
        tags.push(tag.chars().take(64).collect());
        if tags.len() == 32 {
            break;
        }
    }
    tags
}

fn ssh_host_matches_query(host: &SshHost, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    let platform = resolved_ssh_host_platform(host);
    let platform_label = ssh_host_platform_card_label(platform).to_lowercase();
    host.label.to_lowercase().contains(&query)
        || host.hostname.to_lowercase().contains(&query)
        || host.username.to_lowercase().contains(&query)
        || host.display_address().to_lowercase().contains(&query)
        // An SSH config alias replaces the displayed address, so the real endpoint has to be
        // searched separately or the host becomes unfindable by the machine it actually is.
        || host.connection_address().to_lowercase().contains(&query)
        || host
            .ssh_config_alias
            .as_deref()
            .is_some_and(|alias| alias.to_lowercase().contains(&query))
        || host
            .folder
            .as_deref()
            .is_some_and(|folder| folder.to_lowercase().contains(&query))
        || host
            .tags
            .iter()
            .any(|tag| tag.to_lowercase().contains(&query))
        || platform_label.contains(&query)
}

fn ssh_host_platform_from_remote(value: &str) -> Option<SshHostPlatform> {
    let normalized = value.trim().to_ascii_lowercase();
    if normalized.starts_with("ubuntu") {
        Some(SshHostPlatform::Ubuntu)
    } else if normalized.starts_with("debian") || normalized.starts_with("raspbian") {
        Some(SshHostPlatform::Debian)
    } else if normalized.starts_with("fedora") {
        Some(SshHostPlatform::Fedora)
    } else if normalized.starts_with("rhel")
        || normalized.starts_with("redhat")
        || normalized.starts_with("rocky")
        || normalized.starts_with("alma")
    {
        Some(SshHostPlatform::Rhel)
    } else if normalized.starts_with("centos") {
        Some(SshHostPlatform::Centos)
    } else if normalized.starts_with("alpine") {
        Some(SshHostPlatform::Alpine)
    } else if normalized == "arch" || normalized.starts_with("archlinux") {
        Some(SshHostPlatform::Arch)
    } else if matches!(normalized.as_str(), "darwin" | "mac" | "macos" | "osx")
        || normalized.starts_with("darwin")
    {
        Some(SshHostPlatform::Macos)
    } else if normalized.starts_with("windows") || normalized.starts_with("win32") {
        Some(SshHostPlatform::Windows)
    } else if normalized.starts_with("linux") || normalized.starts_with("amzn") {
        Some(SshHostPlatform::Linux)
    } else {
        None
    }
}

fn inferred_ssh_host_platform(host: &SshHost) -> SshHostPlatform {
    let mut hints = Vec::new();
    hints.push(host.label.as_str());
    hints.push(host.hostname.as_str());
    if let Some(alias) = host.ssh_config_alias.as_deref() {
        hints.push(alias);
    }
    if let Some(folder) = host.folder.as_deref() {
        hints.push(folder);
    }
    hints.extend(host.tags.iter().map(String::as_str));

    for hint in hints {
        for token in hint
            .to_lowercase()
            .split(|character: char| !character.is_ascii_alphanumeric())
            .filter(|token| !token.is_empty())
        {
            if token.starts_with("ubuntu") {
                return SshHostPlatform::Ubuntu;
            }
            if token.starts_with("debian") {
                return SshHostPlatform::Debian;
            }
            if token.starts_with("fedora") {
                return SshHostPlatform::Fedora;
            }
            if token.starts_with("rhel") || token.starts_with("redhat") {
                return SshHostPlatform::Rhel;
            }
            if token.starts_with("centos") {
                return SshHostPlatform::Centos;
            }
            if token.starts_with("alpine") {
                return SshHostPlatform::Alpine;
            }
            if token == "arch" || token.starts_with("archlinux") {
                return SshHostPlatform::Arch;
            }
            if token == "mac" || token.starts_with("macos") || token.starts_with("darwin") {
                return SshHostPlatform::Macos;
            }
            if token.starts_with("windows") || token.starts_with("winserver") {
                return SshHostPlatform::Windows;
            }
            if token == "linux" {
                return SshHostPlatform::Linux;
            }
        }
    }
    SshHostPlatform::Auto
}

fn resolved_ssh_host_platform(host: &SshHost) -> SshHostPlatform {
    if host.platform == SshHostPlatform::Auto {
        inferred_ssh_host_platform(host)
    } else {
        host.platform
    }
}

fn displayed_ssh_host_platform(
    host: &SshHost,
    runtime: Option<SshHostPlatform>,
) -> SshHostPlatform {
    if host.platform == SshHostPlatform::Auto {
        runtime.unwrap_or_else(|| inferred_ssh_host_platform(host))
    } else {
        host.platform
    }
}

const fn next_ssh_host_platform(platform: SshHostPlatform) -> SshHostPlatform {
    match platform {
        SshHostPlatform::Auto => SshHostPlatform::Linux,
        SshHostPlatform::Linux => SshHostPlatform::Ubuntu,
        SshHostPlatform::Ubuntu => SshHostPlatform::Debian,
        SshHostPlatform::Debian => SshHostPlatform::Fedora,
        SshHostPlatform::Fedora => SshHostPlatform::Rhel,
        SshHostPlatform::Rhel => SshHostPlatform::Centos,
        SshHostPlatform::Centos => SshHostPlatform::Alpine,
        SshHostPlatform::Alpine => SshHostPlatform::Arch,
        SshHostPlatform::Arch => SshHostPlatform::Macos,
        SshHostPlatform::Macos => SshHostPlatform::Windows,
        SshHostPlatform::Windows => SshHostPlatform::Auto,
    }
}

const fn ssh_host_platform_editor_label(platform: SshHostPlatform) -> &'static str {
    match platform {
        SshHostPlatform::Auto => "Auto detect",
        SshHostPlatform::Linux => "Linux",
        SshHostPlatform::Ubuntu => "Ubuntu",
        SshHostPlatform::Debian => "Debian",
        SshHostPlatform::Fedora => "Fedora",
        SshHostPlatform::Rhel => "RHEL",
        SshHostPlatform::Centos => "CentOS",
        SshHostPlatform::Alpine => "Alpine",
        SshHostPlatform::Arch => "Arch Linux",
        SshHostPlatform::Macos => "macOS",
        SshHostPlatform::Windows => "Windows",
    }
}

const fn ssh_host_platform_card_label(platform: SshHostPlatform) -> &'static str {
    if matches!(platform, SshHostPlatform::Auto) {
        "Server"
    } else {
        ssh_host_platform_editor_label(platform)
    }
}

const fn ssh_host_platform_icon(platform: SshHostPlatform) -> &'static str {
    match platform {
        SshHostPlatform::Auto => "◇",
        SshHostPlatform::Linux => "L",
        SshHostPlatform::Ubuntu => "U",
        SshHostPlatform::Debian => "D",
        SshHostPlatform::Fedora => "F",
        SshHostPlatform::Rhel => "R",
        SshHostPlatform::Centos => "C",
        SshHostPlatform::Alpine => "A",
        SshHostPlatform::Arch => "Λ",
        SshHostPlatform::Macos => "⌘",
        SshHostPlatform::Windows => "⊞",
    }
}

fn ssh_host_platform_color(platform: SshHostPlatform) -> gpui::Rgba {
    match platform {
        SshHostPlatform::Auto => Palette::accent_soft(),
        SshHostPlatform::Linux => gpui::rgb(0x006d_6848),
        SshHostPlatform::Ubuntu => gpui::rgb(0x00c8_4f26),
        SshHostPlatform::Debian => gpui::rgb(0x0091_2441),
        SshHostPlatform::Fedora => gpui::rgb(0x003f_7cac),
        SshHostPlatform::Rhel => gpui::rgb(0x00a7_3333),
        SshHostPlatform::Centos => gpui::rgb(0x006e_4a78),
        SshHostPlatform::Alpine => gpui::rgb(0x0034_6683),
        SshHostPlatform::Arch => gpui::rgb(0x002e_789c),
        SshHostPlatform::Macos => gpui::rgb(0x005f_6a73),
        SshHostPlatform::Windows => gpui::rgb(0x002d_6f9f),
    }
}

fn sort_ssh_hosts_for_manager(hosts: &mut [SshHost]) {
    hosts.sort_by(|left, right| {
        right
            .favorite
            .cmp(&left.favorite)
            .then_with(|| right.last_connected_at.cmp(&left.last_connected_at))
            .then_with(|| left.label.cmp(&right.label))
    });
}

fn set_input_value<M: InputModeKind>(
    input: &Entity<InputBaseState<M>>,
    value: impl Into<String>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let value = value.into();
    input.update(cx, |input, cx| {
        input.set_value(value, window, cx);
    });
}

fn clear_input<M: InputModeKind>(
    input: &Entity<InputBaseState<M>>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    input.update(cx, |input, cx| {
        input.set_value(String::new(), window, cx);
    });
}

fn connection_status_label(status: ConnectionStatus) -> &'static str {
    match status {
        ConnectionStatus::Offline => "offline",
        ConnectionStatus::Resolving => "resolving",
        ConnectionStatus::TrustRequired => "trust required",
        ConnectionStatus::Authenticating => "authenticating",
        ConnectionStatus::Connected => "connected",
        ConnectionStatus::Degraded => "degraded",
        ConnectionStatus::Reconnecting => "reconnecting",
        ConnectionStatus::Failed => "failed",
        ConnectionStatus::Closing => "closing",
    }
}

fn ssh_presence_status(
    presence: SshTabPresence,
    broker_status: ConnectionStatus,
    connecting: bool,
) -> (&'static str, gpui::Rgba) {
    if connecting {
        return ("connecting", Palette::warning());
    }
    if presence.has_live_session() && broker_status == ConnectionStatus::Connected {
        return ("connected", Palette::success());
    }
    if presence.ended_count > 0 {
        return ("disconnected", Palette::muted());
    }
    if presence.dormant_count > 0 {
        return ("archived", Palette::muted());
    }
    if broker_status != ConnectionStatus::Connected {
        return (
            connection_status_label(broker_status),
            status_color(broker_status),
        );
    }
    ("ready", Palette::accent())
}

fn status_color(status: ConnectionStatus) -> gpui::Rgba {
    match status {
        ConnectionStatus::Connected => Palette::success(),
        ConnectionStatus::Resolving
        | ConnectionStatus::Authenticating
        | ConnectionStatus::Reconnecting => Palette::warning(),
        ConnectionStatus::TrustRequired => Palette::accent(),
        ConnectionStatus::Degraded | ConnectionStatus::Failed => Palette::danger(),
        ConnectionStatus::Offline | ConnectionStatus::Closing => Palette::faint(),
    }
}

fn connection_status_stage(status: ConnectionStatus) -> &'static str {
    match status {
        ConnectionStatus::Offline => "Connection is offline",
        ConnectionStatus::Resolving => "Resolving SSH profile",
        ConnectionStatus::TrustRequired => "Waiting for host-key confirmation",
        ConnectionStatus::Authenticating => "Authenticating with OpenSSH",
        ConnectionStatus::Connected => "Managed SSH connection is ready",
        ConnectionStatus::Degraded => "SSH connection is degraded",
        ConnectionStatus::Reconnecting => "Reconnecting managed SSH connection",
        ConnectionStatus::Failed => "SSH connection failed",
        ConnectionStatus::Closing => "Closing SSH connection",
    }
}

fn transfer_direction_label(direction: TransferDirection) -> &'static str {
    match direction {
        TransferDirection::Upload => "Upload",
        TransferDirection::Download => "Download",
    }
}

/// Terminal-state transfer records kept for the transfers panel. The map used to grow for the
/// lifetime of the window: one entry per SSH transfer, never removed.
const MAX_FINISHED_TRANSFERS: usize = 50;
/// Chat turns kept in the AI panel. The whole vector is cloned into every render and into each
/// request, so it cannot be unbounded for a window that lives for days.
const MAX_AI_MESSAGES: usize = 400;

fn prune_finished_transfers(
    transfers: &mut HashMap<nexus_ssh::TransferId, nexus_ssh::TransferSnapshot>,
) {
    let finished = transfers
        .values()
        .filter(|transfer| !transfer_state_is_active(transfer.state))
        .count();
    let Some(overflow) = finished.checked_sub(MAX_FINISHED_TRANSFERS) else {
        return;
    };
    let mut doomed = transfers
        .iter()
        .filter(|(_, transfer)| !transfer_state_is_active(transfer.state))
        .map(|(id, _)| *id)
        .take(overflow)
        .collect::<Vec<_>>();
    for id in doomed.drain(..) {
        transfers.remove(&id);
    }
}

fn transfer_state_rank(state: TransferState) -> u8 {
    match state {
        TransferState::Running | TransferState::Finalizing => 0,
        TransferState::Connecting | TransferState::Queued => 1,
        TransferState::Failed => 2,
        TransferState::Completed => 3,
        TransferState::Cancelled => 4,
    }
}

fn transfer_state_is_active(state: TransferState) -> bool {
    matches!(
        state,
        TransferState::Queued
            | TransferState::Connecting
            | TransferState::Running
            | TransferState::Finalizing
    )
}

fn transfer_state_label(state: TransferState) -> &'static str {
    match state {
        TransferState::Queued => "queued",
        TransferState::Connecting => "connecting",
        TransferState::Running => "transferring",
        TransferState::Finalizing => "finalizing",
        TransferState::Completed => "completed",
        TransferState::Failed => "failed",
        TransferState::Cancelled => "cancelled",
    }
}

fn transfer_state_icon(state: TransferState) -> &'static str {
    match state {
        TransferState::Completed => "✓",
        TransferState::Failed => "!",
        TransferState::Cancelled => "×",
        TransferState::Queued
        | TransferState::Connecting
        | TransferState::Running
        | TransferState::Finalizing => "•",
    }
}

fn transfer_state_color(state: TransferState) -> gpui::Rgba {
    match state {
        TransferState::Completed => Palette::success(),
        TransferState::Failed => Palette::danger(),
        TransferState::Cancelled => Palette::faint(),
        TransferState::Finalizing => Palette::warning(),
        TransferState::Queued | TransferState::Connecting | TransferState::Running => {
            Palette::accent()
        }
    }
}

fn transfer_display_name(transfer: &TransferSnapshot) -> String {
    match transfer.direction {
        TransferDirection::Upload => transfer
            .local_path
            .file_name()
            .and_then(|name| name.to_str())
            .map_or_else(
                || transfer.local_path.display().to_string(),
                ToOwned::to_owned,
            ),
        TransferDirection::Download => transfer
            .remote_path
            .as_str()
            .rsplit('/')
            .find(|component| !component.is_empty())
            .map_or_else(
                || transfer.remote_path.as_str().to_owned(),
                ToOwned::to_owned,
            ),
    }
}

#[allow(clippy::cast_precision_loss)]
fn transfer_progress_fraction(transfer: &TransferSnapshot) -> f64 {
    if transfer.state == TransferState::Completed {
        return 1.0;
    }
    if let Some(total) = transfer.bytes_total.filter(|total| *total > 0) {
        return (transfer.bytes_done as f64 / total as f64).clamp(0.0, 1.0);
    }
    if transfer_state_is_active(transfer.state) {
        0.12
    } else {
        0.0
    }
}

fn remote_file_kind_badge(
    label: &'static str,
    kind: nexus_ssh::RemoteFileKind,
) -> impl IntoElement {
    let color = match kind {
        nexus_ssh::RemoteFileKind::Directory => Palette::accent(),
        nexus_ssh::RemoteFileKind::Symlink => Palette::warning(),
        nexus_ssh::RemoteFileKind::File => Palette::muted(),
        nexus_ssh::RemoteFileKind::Other => Palette::faint(),
    };
    div()
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(30.0))
        .h(px(18.0))
        .rounded_md()
        .border_1()
        .border_color(Palette::border())
        .bg(Palette::surface_muted())
        .text_size(px(7.5))
        .text_color(color)
        .child(label)
}

fn auth_prompt_log(kind: AuthPromptKind, message: &str) -> String {
    let stage = match kind {
        AuthPromptKind::Password => "Waiting for SSH password",
        AuthPromptKind::Passphrase => "Waiting for private-key passphrase",
        AuthPromptKind::OneTimeCode => "Waiting for one-time authentication code",
        AuthPromptKind::HostKeyConfirmation => "Checking remote host key",
        AuthPromptKind::SecurityKeyTouch => "Waiting for security-key touch",
        AuthPromptKind::Other => "Waiting for SSH authentication response",
    };
    let detail = brief_ssh_detail(message);
    if detail.is_empty() {
        stage.to_owned()
    } else {
        format!("{stage}: {detail}")
    }
}

fn auth_prompt_title(kind: AuthPromptKind) -> &'static str {
    match kind {
        AuthPromptKind::Password => "SSH password",
        AuthPromptKind::Passphrase => "Private-key passphrase",
        AuthPromptKind::OneTimeCode => "One-time authentication code",
        AuthPromptKind::HostKeyConfirmation => "Verify SSH host key",
        AuthPromptKind::SecurityKeyTouch => "Touch security key",
        AuthPromptKind::Other => "SSH authentication",
    }
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let bytes = bytes as f64;
    if bytes >= GIB {
        format!("{:.1} GiB", bytes / GIB)
    } else if bytes >= MIB {
        format!("{:.1} MiB", bytes / MIB)
    } else if bytes >= KIB {
        format!("{:.1} KiB", bytes / KIB)
    } else {
        format!("{} B", bytes as u64)
    }
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "mascot")]
    use super::{
        MASCOT_EFFECTIVE_MAX_FPS, WORKSPACE_TOPOLOGY_IDLE_POLL_INTERVAL,
        WORKSPACE_TOPOLOGY_POLL_INTERVAL, mascot_frame_delay, mascot_state_needs_animation,
    };
    use super::{
        SettingsSection, SshTabPresence, TabColor, ai_provider_selection_label,
        closing_divider_factor, displayed_ssh_host_platform, ellipsize_end, ellipsize_middle,
        ellipsize_tab_title, focused_pane_tab_title, format_bytes, human_bytes,
        inferred_ssh_host_platform, layout_batch_key, pane_header_fit, parse_ssh_tags,
        persisted_split_kind_conflict, persisted_tab_from_layout, px, remote_path_display,
        resolve_user_home, resolved_ssh_host_platform, settings_section_matches,
        side_panel_visible_for_terminal_surface, split_grow_factors, ssh_host_matches_query,
        ssh_host_platform_from_remote, ssh_presence_status, tab_slot_width, tail_tab_title,
        vertical_tab_drop_index,
    };
    use nexus_activity::{PersistedPaneKind, PersistedPaneState, PersistedTabState};
    use nexus_domain::{
        AiProviderProfile, LayoutAxis, LayoutCommand, LayoutPane, LayoutPaneKind, LayoutSession,
        LayoutSplit, LayoutTab, PaneId as DomainPaneId, ProjectionSnapshot, SessionEndpoint,
        SessionId, TabId, TabLineageId,
    };
    #[cfg(feature = "mascot")]
    use nexus_mascot::MascotState;
    use nexus_ssh::{
        AuthMode, ConnectionStatus, HostKeyPolicy, RemoteMode, RemotePath, SshHost, SshHostId,
        SshHostPlatform,
    };
    use time::OffsetDateTime;

    #[test]
    fn persisted_tab_from_layout_preserves_split_keys_and_focus() {
        let session = LayoutSession {
            id: SessionId::new(),
            label: "studio".to_owned(),
            endpoint: SessionEndpoint::Local,
            root_cwd: None,
            project_workspace_id: None,
            active_tab: None,
            tabs: Vec::new(),
        };
        let lineage = TabLineageId::new();
        let tab = LayoutTab {
            id: TabId::new(),
            title: "build".to_owned(),
            pinned: true,
            color: "standard".to_owned(),
            tab_lineage_id: Some(lineage),
            focused_pane: Some("right".to_owned()),
            panes: vec![
                LayoutPane {
                    pane_key: "left".to_owned(),
                    title: "left".to_owned(),
                    kind: LayoutPaneKind::Shell,
                    cwd: Some("/tmp".to_owned()),
                },
                LayoutPane {
                    pane_key: "right".to_owned(),
                    title: "right".to_owned(),
                    kind: LayoutPaneKind::Shell,
                    cwd: Some("/tmp".to_owned()),
                },
            ],
            split: Some(LayoutSplit::Axis {
                axis: LayoutAxis::Horizontal,
                flexes: vec![0.4, 0.6],
                children: vec![
                    LayoutSplit::Leaf {
                        pane_key: "left".to_owned(),
                    },
                    LayoutSplit::Leaf {
                        pane_key: "right".to_owned(),
                    },
                ],
            }),
        };

        let state = persisted_tab_from_layout(&session, &tab);
        assert_eq!(state.tab_id, tab.id);
        assert_eq!(
            state.session_id.as_deref(),
            Some(session.id.to_string().as_str())
        );
        assert_eq!(state.title, "build");
        assert!(state.pinned);
        assert_eq!(state.pane_key, "right");
        assert_eq!(state.tab_lineage_id, lineage);
        assert_eq!(state.panes.len(), 2);
        assert_eq!(state.panes[0].pane_key, "left");
        assert_eq!(state.panes[1].pane_key, "right");
        assert_eq!(state.focused_pane, 1);
        assert!(matches!(
            state.split,
            Some(super::PersistedSplitNode::Axis { .. })
        ));
    }

    #[test]
    fn layout_batch_key_is_stable_for_the_same_base_and_commands() {
        let command = LayoutCommand::RenameSession {
            session_id: SessionId::new(),
            label: "renamed".to_owned(),
        };
        assert_eq!(
            layout_batch_key(3, std::slice::from_ref(&command)),
            layout_batch_key(3, std::slice::from_ref(&command))
        );
        assert_ne!(
            layout_batch_key(3, std::slice::from_ref(&command)),
            layout_batch_key(4, std::slice::from_ref(&command))
        );
        assert_ne!(
            layout_batch_key(3, std::slice::from_ref(&command)),
            layout_batch_key(
                3,
                &[LayoutCommand::RenameSession {
                    session_id: SessionId::new(),
                    label: "renamed".to_owned(),
                }]
            )
        );
    }

    #[test]
    fn split_grow_factors_keep_the_layout_above_the_partial_fill_threshold() {
        let cases: &[&[f32]] = &[
            &[0.5, 0.5],
            &[0.499_999_97, 0.5],
            &[0.499_999_94, 0.500_000_06],
            &[0.01, 0.99],
            &[0.483_1, 0.516_9],
            &[0.333_3, 0.333_3, 0.333_4],
        ];
        for weights in cases {
            let grows = split_grow_factors(weights);
            let total: f32 = grows.iter().sum();
            assert!(
                total >= 1.0 && total.is_finite(),
                "layout would take taffy's partial-fill branch for {weights:?}: sum {total}"
            );
        }
    }

    #[test]
    fn split_grow_factors_preserve_the_visible_ratio() {
        let weights = [0.2_f32, 0.3, 0.5];
        let grows = split_grow_factors(&weights);
        for (weight, grow) in weights.iter().zip(&grows) {
            let expected = weight / weights.iter().sum::<f32>();
            let actual = grow / grows.iter().sum::<f32>();
            assert!(
                (expected - actual).abs() < 1e-5,
                "ratio drifted: {weights:?} -> {grows:?}"
            );
        }
    }

    #[test]
    fn split_grow_factors_handle_degenerate_weights() {
        let grows = split_grow_factors(&[0.0, 0.0]);
        assert_eq!(grows.len(), 2);
        assert!(grows.iter().all(|grow| *grow > 0.0));
        let grows = split_grow_factors(&[f32::NAN, 0.5, f32::INFINITY]);
        assert_eq!(grows.len(), 3);
        assert!(grows.iter().sum::<f32>() >= 1.0);
        assert!(split_grow_factors(&[]).is_empty());
    }

    #[test]
    fn closing_dividers_collapse_with_the_closing_child() {
        assert_eq!(closing_divider_factor(0, 0, 0.4), 0.4);
        assert_eq!(closing_divider_factor(1, 0, 0.4), 0.4);
        assert_eq!(closing_divider_factor(1, 1, 0.4), 0.4);
        assert_eq!(closing_divider_factor(2, 1, 0.4), 0.4);
        assert_eq!(closing_divider_factor(0, 1, 0.4), 1.0);
        assert_eq!(closing_divider_factor(3, 1, 0.4), 1.0);
    }

    #[test]
    fn pane_header_fit_degrades_by_width_and_keeps_the_close_button() {
        let wide = pane_header_fit(600.0, 1.0);
        assert!(
            wide.prompt
                && wide.path
                && wide.git
                && wide.status
                && wide.blocks
                && wide.duplicate
                && wide.maximize
                && wide.splits
        );
        let medium = pane_header_fit(420.0, 1.0);
        assert!(
            !medium.path
                && !medium.git
                && medium.blocks
                && medium.duplicate
                && medium.maximize
                && medium.splits
        );
        let narrow = pane_header_fit(300.0, 1.0);
        assert!(
            !narrow.blocks
                && !narrow.status
                && narrow.restored
                && narrow.duplicate
                && narrow.maximize
                && narrow.splits
        );
        let very_narrow = pane_header_fit(230.0, 1.0);
        assert!(
            !very_narrow.duplicate
                && !very_narrow.maximize
                && !very_narrow.restored
                && very_narrow.splits
                && very_narrow.prompt
        );
        let maximize_only = pane_header_fit(250.0, 1.0);
        assert!(!maximize_only.duplicate && maximize_only.maximize && maximize_only.splits);
        let tiny = pane_header_fit(150.0, 1.0);
        assert!(tiny.prompt && !tiny.splits && !tiny.maximize);
        let extreme = pane_header_fit(80.0, 1.0);
        assert!(!extreme.prompt && !extreme.splits);
        // Zoom scales the thresholds, not the pane width.
        let zoomed = pane_header_fit(420.0, 1.25);
        assert!(!zoomed.blocks && zoomed.splits && zoomed.duplicate);
    }

    #[test]
    fn vertical_tab_drop_index_follows_the_row_pitch_and_clamps() {
        assert_eq!(vertical_tab_drop_index(-12.0, 32.0, 3), 0);
        assert_eq!(vertical_tab_drop_index(0.0, 32.0, 3), 0);
        assert_eq!(vertical_tab_drop_index(31.9, 32.0, 3), 0);
        assert_eq!(vertical_tab_drop_index(32.0, 32.0, 3), 1);
        assert_eq!(vertical_tab_drop_index(70.0, 32.0, 3), 2);
        assert_eq!(vertical_tab_drop_index(999.0, 32.0, 3), 2);
        assert_eq!(vertical_tab_drop_index(10.0, 32.0, 0), 0);
    }

    #[test]
    fn tab_slot_width_holds_the_preferred_width_then_shrinks_with_the_window() {
        let wide = px(2000.0);
        for count in [1, 2, 6] {
            assert!(
                (f32::from(tab_slot_width(count, wide, 1.0)) - 176.0).abs() < 0.01,
                "count {count} should keep the preferred 176 px"
            );
        }
        let twelve = f32::from(tab_slot_width(12, wide, 1.0));
        assert!(twelve < 176.0 && twelve > 44.0, "12 tabs shrink: {twelve}");
        let six_narrow = f32::from(tab_slot_width(6, px(600.0), 1.0));
        assert!((six_narrow - 550.0 / 6.0).abs() < 0.01);
        let twelve_narrow = f32::from(tab_slot_width(12, px(600.0), 1.0));
        assert!((twelve_narrow - 538.0 / 12.0).abs() < 0.01);
        assert!((f32::from(tab_slot_width(1, px(40.0), 1.0)) - 44.0).abs() < 0.01);
        assert_eq!(f32::from(tab_slot_width(0, wide, 1.0)), 0.0);
        assert!((f32::from(tab_slot_width(1, px(5000.0), 2.0)) - 352.0).abs() < 0.01);
    }

    #[test]
    fn tab_titles_stay_readable_and_never_empty_at_narrow_widths() {
        assert_eq!(ellipsize_tab_title("terminal", px(44.0), 11.0, 50.0), "t…");
        assert_eq!(
            ellipsize_tab_title("terminal", px(400.0), 11.0, 100.0),
            "terminal"
        );
        assert_eq!(ellipsize_tab_title("", px(44.0), 11.0, 50.0), "");
    }

    fn ssh_host_for_manager_test() -> SshHost {
        SshHost {
            id: SshHostId::default(),
            label: "Production API".to_owned(),
            hostname: "api.prod.example.com".to_owned(),
            port: 2222,
            username: "deploy".to_owned(),
            ssh_config_alias: Some("prod-api".to_owned()),
            folder: Some("production/web".to_owned()),
            tags: vec!["api".to_owned(), "eu-west".to_owned()],
            platform: SshHostPlatform::Ubuntu,
            favorite: true,
            auth_mode: AuthMode::Auto,
            identity_file: None,
            keychain_ref: None,
            proxy_jump: None,
            initial_remote_path: None,
            remote_shell: None,
            remote_mode: RemoteMode::Classic,
            host_key_policy: HostKeyPolicy::Ask,
            color: None,
            last_connected_at: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
            updated_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn ssh_host_manager_searches_name_address_folder_tags_alias_and_platform() {
        let host = ssh_host_for_manager_test();
        for query in [
            "ubuntu",
            "api.prod",
            "deploy@api.prod.example.com:2222",
            "production/web",
            "eu-west",
            "prod-api",
        ] {
            assert!(ssh_host_matches_query(&host, query), "query {query:?}");
        }
        assert!(!ssh_host_matches_query(&host, "staging"));
    }

    #[test]
    fn ssh_host_runtime_platform_maps_verified_remote_metadata() {
        assert_eq!(
            ssh_host_platform_from_remote("ubuntu"),
            Some(SshHostPlatform::Ubuntu)
        );
        assert_eq!(
            ssh_host_platform_from_remote("darwin23.5"),
            Some(SshHostPlatform::Macos)
        );
        assert_eq!(ssh_host_platform_from_remote("freebsd"), None);
    }

    #[test]
    fn ssh_host_platform_auto_infers_inventory_hints_but_explicit_value_wins() {
        let mut host = ssh_host_for_manager_test();
        host.platform = SshHostPlatform::Auto;
        host.tags.push("ubuntu".to_owned());
        assert_eq!(inferred_ssh_host_platform(&host), SshHostPlatform::Ubuntu);
        assert_eq!(resolved_ssh_host_platform(&host), SshHostPlatform::Ubuntu);
        assert_eq!(
            displayed_ssh_host_platform(&host, Some(SshHostPlatform::Fedora)),
            SshHostPlatform::Fedora
        );

        host.platform = SshHostPlatform::Debian;
        assert_eq!(resolved_ssh_host_platform(&host), SshHostPlatform::Debian);
        assert_eq!(
            displayed_ssh_host_platform(&host, Some(SshHostPlatform::Ubuntu)),
            SshHostPlatform::Debian
        );
    }

    #[test]
    fn ssh_host_tag_parser_trims_deduplicates_and_bounds_input() {
        let tags = parse_ssh_tags(" prod, API, api, eu-west ,, ");
        assert_eq!(
            tags,
            vec!["prod".to_owned(), "API".to_owned(), "eu-west".to_owned()]
        );

        let too_many = (0..40)
            .map(|index| format!("tag-{index}"))
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(parse_ssh_tags(&too_many).len(), 32);
    }

    #[test]
    fn alternate_screen_temporarily_suppresses_side_panel_without_changing_normal_modes() {
        assert!(side_panel_visible_for_terminal_surface(true, false));
        assert!(!side_panel_visible_for_terminal_surface(true, true));
        assert!(!side_panel_visible_for_terminal_surface(false, false));
        assert!(!side_panel_visible_for_terminal_surface(false, true));
    }

    #[cfg(feature = "mascot")]
    #[test]
    fn mascot_clock_is_change_driven_for_static_states() {
        for state in [
            MascotState::Idle,
            MascotState::Success,
            MascotState::Warning,
            MascotState::Error,
            MascotState::Offline,
        ] {
            assert!(!mascot_state_needs_animation(state));
        }
        for state in [
            MascotState::Thinking,
            MascotState::Working,
            MascotState::Listening,
            MascotState::AwaitingApproval,
        ] {
            assert!(mascot_state_needs_animation(state));
        }
    }

    #[cfg(feature = "mascot")]
    #[test]
    fn workspace_periodic_work_uses_a_bounded_refresh_budget() {
        assert_eq!(MASCOT_EFFECTIVE_MAX_FPS, 2);
        assert_eq!(mascot_frame_delay(0), std::time::Duration::from_secs(1));
        assert_eq!(mascot_frame_delay(2), std::time::Duration::from_millis(500));
        assert_eq!(
            mascot_frame_delay(10),
            std::time::Duration::from_millis(500)
        );
        assert_eq!(
            WORKSPACE_TOPOLOGY_POLL_INTERVAL,
            std::time::Duration::from_millis(500)
        );
        assert_eq!(
            WORKSPACE_TOPOLOGY_IDLE_POLL_INTERVAL,
            std::time::Duration::from_secs(2)
        );
    }

    #[test]
    fn middle_ellipsis_preserves_both_path_ends() {
        let value = ellipsize_middle("/srv/releases/2026/07/application/build/output", 20);
        assert_eq!(value.chars().count(), 20);
        assert!(value.starts_with("/srv/rele"));
        assert!(value.ends_with("ild/output"));
        assert!(value.contains('…'));
    }

    #[test]
    fn middle_ellipsis_keeps_short_values() {
        assert_eq!(ellipsize_middle("/var/log", 20), "/var/log");
    }

    #[test]
    fn tab_title_source_prefers_the_running_command_then_the_focused_directory() {
        assert_eq!(
            focused_pane_tab_title(Some("cargo".to_owned()), false, None, "terminal".to_owned()),
            "cargo"
        );
        assert_eq!(
            focused_pane_tab_title(None, false, None, "terminal_warp2".to_owned()),
            "terminal_warp2"
        );
    }

    #[test]
    fn remote_tab_title_source_skips_the_ssh_wrapper_and_falls_back_to_the_host() {
        assert_eq!(
            focused_pane_tab_title(
                Some("cargo".to_owned()),
                true,
                Some("build-box".to_owned()),
                "ignored".to_owned()
            ),
            "cargo"
        );
        assert_eq!(
            focused_pane_tab_title(
                Some("ssh".to_owned()),
                true,
                Some("build-box".to_owned()),
                "ignored".to_owned()
            ),
            "build-box"
        );
        assert_eq!(
            focused_pane_tab_title(None, true, None, "ignored".to_owned()),
            "SSH session"
        );
    }

    #[test]
    fn custom_tab_colours_become_a_strip_not_a_background() {
        assert!(TabColor::Standard.strip().is_none());
        for color in TabColor::ALL
            .into_iter()
            .filter(|c| *c != TabColor::Standard)
        {
            assert!(color.strip().is_some(), "{color:?} lost its strip accent");
        }
    }

    #[test]
    fn tab_titles_end_with_an_ellipsis_instead_of_the_tail() {
        assert_eq!(ellipsize_end("terminal_warp2", 32), "terminal_warp2");
        let title = ellipsize_end(
            "a-very-long-project-directory-name-that-must-fit-in-a-tab",
            32,
        );
        assert_eq!(title.chars().count(), 32);
        assert!(title.ends_with('…'));
        assert!(title.starts_with("a-very-long-project"));
    }

    #[test]
    fn tab_title_keeps_the_directory_tail_with_a_hard_safety_limit() {
        assert_eq!(
            tail_tab_title("terminal_warp2", 32),
            ("terminal_warp2".to_owned(), false)
        );
        let (title, trimmed) = tail_tab_title(
            "a-very-long-project-directory-name-that-must-fit-in-a-tab",
            32,
        );
        assert!(trimmed);
        assert_eq!(title.chars().count(), 32);
        assert!(!title.starts_with('…'));
        assert!(title.ends_with("that-must-fit-in-a-tab"));
    }

    #[test]
    fn new_tab_home_fallback_requires_a_real_directory() {
        let real = std::env::temp_dir();
        assert_eq!(
            resolve_user_home(Some(real.as_os_str().to_owned())),
            Some(real)
        );
        // An unset, empty or non-existent HOME must fall through to the caller's next
        // candidate instead of stranding a new tab in a directory that cannot be entered.
        assert_eq!(resolve_user_home(None), None);
        assert_eq!(resolve_user_home(Some(std::ffi::OsString::new())), None);
        assert_eq!(
            resolve_user_home(Some(std::ffi::OsString::from(
                "/nonexistent-nexus-home-for-tests"
            ))),
            None
        );
    }

    #[test]
    fn remote_home_is_presented_as_tilde_path() {
        assert_eq!(remote_path_display(&RemotePath::home()), "~");
        assert_eq!(
            remote_path_display(&RemotePath::new("./.config/nexus").unwrap()),
            "~/.config/nexus"
        );
        assert_eq!(
            remote_path_display(&RemotePath::new("/srv/releases").unwrap()),
            "/srv/releases"
        );
    }

    #[test]
    fn byte_sizes_use_binary_units() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1_536), "1.5 KiB");
        assert_eq!(format_bytes(2 * 1024 * 1024), "2.0 MiB");
    }

    #[test]
    fn log_byte_sizes_stay_exact_all_the_way_to_gibibytes() {
        assert_eq!(human_bytes(0), "0 B");
        assert_eq!(human_bytes(999), "999 B");
        assert_eq!(human_bytes(1_536), "1.5 KiB");
        // The two numbers the Logs card actually prints: one file, and the whole ring.
        assert_eq!(human_bytes(10 * 1024 * 1024), "10.0 MiB");
        assert_eq!(human_bytes(5 * 10 * 1024 * 1024), "50.0 MiB");
        assert_eq!(human_bytes(1024 * 1024 * 1024), "1.0 GiB");
        // A value one byte short of the next unit must not round up into it.
        assert_eq!(human_bytes(1024 * 1024 - 1), "1023.9 KiB");
    }

    #[test]
    fn ssh_presence_distinguishes_live_session_from_reusable_master() {
        let (live, _) = ssh_presence_status(
            SshTabPresence {
                preferred_index: Some(0),
                live_count: 1,
                ended_count: 0,
                dormant_count: 0,
            },
            ConnectionStatus::Connected,
            false,
        );
        let (ended, ended_color) = ssh_presence_status(
            SshTabPresence {
                preferred_index: Some(0),
                live_count: 0,
                ended_count: 1,
                dormant_count: 0,
            },
            ConnectionStatus::Connected,
            false,
        );
        let (ready, _) = ssh_presence_status(
            SshTabPresence::default(),
            ConnectionStatus::Connected,
            false,
        );
        let (offline, _) = ssh_presence_status(
            SshTabPresence {
                preferred_index: Some(0),
                live_count: 1,
                ended_count: 0,
                dormant_count: 0,
            },
            ConnectionStatus::Offline,
            false,
        );
        assert_eq!(live, "connected");
        assert_eq!(ended, "disconnected");
        assert_eq!(ended_color, crate::theme::Palette::muted());
        assert_eq!(ready, "ready");
        assert_eq!(offline, "offline");
    }

    #[test]
    fn settings_search_matches_right_hand_setting_rows() {
        #[cfg(feature = "skills")]
        assert!(settings_section_matches(
            SettingsSection::General,
            "General",
            "completion blocks"
        ));
        assert!(settings_section_matches(
            SettingsSection::Ai,
            "AI & Cactus",
            "provider endpoint"
        ));
        assert!(!settings_section_matches(
            SettingsSection::Terminal,
            "Terminal",
            "provider endpoint"
        ));
    }

    #[test]
    fn ai_provider_selection_label_keeps_none_and_named_routes_explicit() {
        let providers = vec![
            AiProviderProfile {
                id: "one".to_owned(),
                name: "One".to_owned(),
                ..AiProviderProfile::default()
            },
            AiProviderProfile {
                id: "two".to_owned(),
                name: "Two".to_owned(),
                ..AiProviderProfile::default()
            },
        ];
        assert_eq!(ai_provider_selection_label(None, &providers), "None");
        assert_eq!(ai_provider_selection_label(Some("two"), &providers), "Two");
        assert_eq!(
            ai_provider_selection_label(Some("missing"), &providers),
            "None"
        );
    }

    fn persisted_tab_with_kinds(
        tab_kind: PersistedPaneKind,
        pane_kinds: Vec<PersistedPaneKind>,
    ) -> PersistedTabState {
        PersistedTabState {
            tab_id: TabId::new(),
            pane_key: String::new(),
            tab_lineage_id: TabLineageId::new(),
            title: "archived".to_owned(),
            pinned: false,
            color: "standard".to_owned(),
            pane_kind: tab_kind,
            draft: String::new(),
            snapshot: ProjectionSnapshot::empty(DomainPaneId::new()),
            panes: pane_kinds
                .into_iter()
                .enumerate()
                .map(|(index, pane_kind)| PersistedPaneState {
                    pane_kind,
                    pane_key: format!("pane-key-{}", index + 1),
                    title: format!("pane {}", index + 1),
                    tab_lineage_id: TabLineageId::new(),
                    draft: String::new(),
                    snapshot: ProjectionSnapshot::empty(DomainPaneId::new()),
                })
                .collect(),
            split: None,
            focused_pane: 0,
            session_id: None,
        }
    }

    #[test]
    fn mixed_restored_split_is_reported_instead_of_silently_merged() {
        let state = persisted_tab_with_kinds(
            PersistedPaneKind::Ssh {
                host_id: "host-1".to_owned(),
            },
            vec![
                PersistedPaneKind::Ssh {
                    host_id: "host-1".to_owned(),
                },
                PersistedPaneKind::Local {
                    cwd: std::path::PathBuf::from("/tmp"),
                },
            ],
        );
        let conflict = persisted_split_kind_conflict(&state).expect("mixed SSH tab");
        assert!(conflict.contains("mixes pane kinds"), "{conflict}");
        assert!(conflict.contains("pane 2 is local shell"), "{conflict}");
        assert!(
            conflict.contains("focused SSH host host-1 leaf only"),
            "{conflict}"
        );

        let different_host = persisted_tab_with_kinds(
            PersistedPaneKind::Ssh {
                host_id: "host-1".to_owned(),
            },
            vec![PersistedPaneKind::Ssh {
                host_id: "host-2".to_owned(),
            }],
        );
        assert!(persisted_split_kind_conflict(&different_host).is_some());

        let homogeneous = persisted_tab_with_kinds(
            PersistedPaneKind::Project {
                root: std::path::PathBuf::from("/work"),
            },
            vec![PersistedPaneKind::Project {
                root: std::path::PathBuf::from("/work"),
            }],
        );
        assert!(persisted_split_kind_conflict(&homogeneous).is_none());

        let mixed_project = persisted_tab_with_kinds(
            PersistedPaneKind::Project {
                root: std::path::PathBuf::from("/work"),
            },
            vec![
                PersistedPaneKind::Project {
                    root: std::path::PathBuf::from("/work"),
                },
                PersistedPaneKind::Project {
                    root: std::path::PathBuf::from("/other"),
                },
            ],
        );
        assert!(persisted_split_kind_conflict(&mixed_project).is_some());

        let local = persisted_tab_with_kinds(
            PersistedPaneKind::Local {
                cwd: std::path::PathBuf::from("/tmp"),
            },
            vec![PersistedPaneKind::Local {
                cwd: std::path::PathBuf::from("/var"),
            }],
        );
        assert!(
            persisted_split_kind_conflict(&local).is_none(),
            "local leaves may use different working directories"
        );
    }
}
