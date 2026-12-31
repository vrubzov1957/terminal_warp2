use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("unable to determine the Nexus Terminal configuration directory")]
    NoProjectDirectory,
    #[error("failed to read configuration: {0}")]
    Read(#[from] io::Error),
    #[error("failed to parse configuration: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("failed to serialize configuration: {0}")]
    Serialize(#[from] toml::ser::Error),
    #[error("configuration validation failed: {0}")]
    Validation(String),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Interface language. English is the source language; a missing catalog falls back to it.
    pub language: nexus_i18n::Language,
    pub shell: ShellConfig,
    pub terminal: TerminalConfig,
    pub appearance: AppearanceConfig,
    pub security: SecurityConfig,
    pub blocks: BlockUiConfig,
    pub ergonomics: ErgonomicsConfig,
    pub git_review: GitReviewConfig,
    pub mascot: MascotConfig,
    pub ai: AiConfig,
    pub omnibox: OmniboxConfig,
    pub workspace_search: WorkspaceSearchConfig,
    pub session_archive: SessionArchiveConfig,
    pub mcp: McpConfig,
    pub skills: SkillsConfig,
    pub ssh: SshConfig,
    pub updates: UpdateConfig,
    pub logging: LoggingConfig,
    /// User-recorded shortcut overrides: stable action id -> canonical chord
    /// (`ctrl-alt-cmd-shift-key`). Empty means "use the built-in defaults".
    pub shortcuts: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellConfig {
    pub executable: Option<PathBuf>,
    pub args: Vec<String>,
    pub login: bool,
    pub initial_cwd: Option<PathBuf>,
    pub integration_enabled: bool,
    pub integration_mode: ShellIntegrationMode,
    pub integration_timeout_ms: u64,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            executable: None,
            args: Vec::new(),
            login: true,
            initial_cwd: None,
            integration_enabled: true,
            integration_mode: ShellIntegrationMode::SessionWrapper,
            integration_timeout_ms: 5_000,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellIntegrationMode {
    /// Inject the bundled integration only into the spawned shell process.
    /// User rc files are not modified.
    #[default]
    SessionWrapper,
    /// Use the explicit installer-managed source block in the user's rc file.
    Persistent,
    Disabled,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunningCommandPresentation {
    /// Keep the command chrome and a read-only status field visible while the
    /// authoritative PTY continues to own all keyboard input.
    #[default]
    PersistentComposer,
    /// Remove the editor after submit so the new running block occupies the
    /// command area, matching Warp's block-first visual flow.
    WarpLike,
}

pub const TERMINAL_LINE_HEIGHT_DEFAULT: f32 = 1.20;
pub const TERMINAL_LINE_HEIGHT_MIN: f32 = 0.90;
pub const TERMINAL_LINE_HEIGHT_MAX: f32 = 2.50;
pub const TERMINAL_LINE_HEIGHT_STEP: f32 = 0.05;

#[must_use]
pub fn normalize_terminal_line_height(value: f32) -> Option<f32> {
    if !value.is_finite() {
        return None;
    }
    let clamped = value.clamp(TERMINAL_LINE_HEIGHT_MIN, TERMINAL_LINE_HEIGHT_MAX);
    Some((clamped * 100.0).round() / 100.0)
}

#[must_use]
pub fn parse_terminal_line_height(input: &str) -> Option<f32> {
    let normalized_decimal = input.trim().replace(',', ".");
    normalized_decimal
        .parse::<f32>()
        .ok()
        .and_then(normalize_terminal_line_height)
}

#[must_use]
pub fn step_terminal_line_height(value: f32, direction: i8) -> f32 {
    let current = normalize_terminal_line_height(value).unwrap_or(TERMINAL_LINE_HEIGHT_DEFAULT);
    if direction == 0 {
        return current;
    }
    let units = current / TERMINAL_LINE_HEIGHT_STEP;
    let nearest = units.round();
    let on_grid = (units - nearest).abs() <= 0.001;
    let base = if on_grid {
        nearest
    } else if direction > 0 {
        units.floor()
    } else {
        units.ceil()
    };
    let stepped = (base + f32::from(direction.signum())) * TERMINAL_LINE_HEIGHT_STEP;
    normalize_terminal_line_height(stepped).unwrap_or(TERMINAL_LINE_HEIGHT_DEFAULT)
}

/// Bytes one `alacritty_terminal::term::cell::Cell` occupies on this build.
///
/// `char` (4) + foreground (4) + background (4) + flags (2) + padding + `Option<Arc<CellExtra>>` (8)
/// rounds to 24. The memory budget has to use this number rather than a per-line guess: a scrollback
/// row is `capacity × Cell`, not a fixed 256 bytes. Kept here as a constant so the domain crate does
/// not have to depend on the terminal emulator just to size its own budget.
pub const TERMINAL_CELL_BYTES: usize = 24;
/// Allocator header and `Row` bookkeeping charged once per scrollback row.
pub const TERMINAL_ROW_OVERHEAD_BYTES: usize = 32;
/// Public ceiling on retained grid history until a dense scrollback format exists. `alacritty`
/// itself defaults to 10 000; Nexus used to accept 2 000 000, which is what turned one wide pane
/// into a gigabyte.
pub const TERMINAL_SCROLLBACK_LINES_MIN: usize = 1_000;
pub const TERMINAL_SCROLLBACK_LINES_MAX: usize = 10_000;
pub const TERMINAL_SCROLLBACK_MAX_ESTIMATED_MIB_MIN: usize = 8;
pub const TERMINAL_SCROLLBACK_MAX_ESTIMATED_MIB_MAX: usize = 256;

/// Terminal VT engine selected for new sessions.
///
/// `Ghostty` is the product default in builds that compile the `vt-ghostty` feature;
/// other builds default to `Alacritty`. When Ghostty is unavailable, [`VtEngineKind::effective`]
/// clamps the config before a session is created, and the surface constructor falls back as the
/// last line of defence instead of failing to start.
///
/// [`VtEngineKind::effective`]: VtEngineKind::effective
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VtEngineKind {
    /// The `alacritty_terminal` backend (runtime fallback).
    #[default]
    Alacritty,
    /// The `libghostty-vt` backend behind the `vt-ghostty` feature.
    Ghostty,
}

/// Whether this build linked `libghostty-vt`.
///
/// The feature is mirrored from `nexus-session` through `nexus-ui`/`nexus-app`; the domain crate
/// only needs the flag to choose the default and to clamp an explicit Ghostty choice.
pub const VT_GHOSTTY_COMPILED: bool = cfg!(feature = "vt-ghostty");

/// Engine used for new panes when the config has no explicit user choice.
#[must_use]
pub const fn default_vt_engine() -> VtEngineKind {
    if VT_GHOSTTY_COMPILED {
        VtEngineKind::Ghostty
    } else {
        VtEngineKind::Alacritty
    }
}

impl VtEngineKind {
    /// Resolve the `NEXUS_VT_ENGINE` environment override, if any.
    ///
    /// This exists so packaging and the visual harness can select an engine without editing the
    /// user's config file. Unknown values keep the configured engine.
    #[must_use]
    pub fn with_environment_override(self) -> Self {
        match std::env::var("NEXUS_VT_ENGINE").ok().as_deref() {
            Some("ghostty") => Self::Ghostty,
            Some("alacritty") => Self::Alacritty,
            _ => self,
        }
    }

    /// Clamp Ghostty to alacritty when this build did not compile the C backend.
    ///
    /// This is the config-time guard. The surface constructor still falls back on an
    /// initialisation failure, but a stored engine must never claim a backend the binary does not
    /// contain.
    #[must_use]
    pub const fn effective(self, ghostty_available: bool) -> Self {
        match self {
            Self::Ghostty if !ghostty_available => Self::Alacritty,
            _ => self,
        }
    }

    /// Stable label used by Settings and diagnostics.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Alacritty => "alacritty",
            Self::Ghostty => "libghostty-vt",
        }
    }
}

#[allow(clippy::struct_excessive_bools)] // Independent terminal feature toggles and migration flags.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalConfig {
    pub font_family: String,
    /// True only after the user explicitly chooses a terminal font in Settings.
    /// When false Nexus prefers bundled/system Hack and falls back at runtime if unavailable.
    pub font_family_customized: bool,
    pub font_size: f32,
    pub line_height: f32,
    /// Maximum logical scrollback lines retained per pane.
    pub scrollback_lines: usize,
    /// Secondary estimated memory ceiling. The terminal grid remains the only
    /// owner of cells; this value is translated conservatively into a line cap.
    pub scrollback_max_estimated_mib: usize,
    pub cursor_blink: bool,
    pub cursor_style: CursorStyle,
    /// True only after the user explicitly chooses a cursor style in Settings. Older configs
    /// without this key follow the Block default; an explicit Beam/Underline choice persists.
    pub cursor_style_explicit: bool,
    pub running_command_presentation: RunningCommandPresentation,
    /// Read-only compatibility input for configs written by iteration 24.
    /// The value is migrated in `AppConfig::validated` and is never serialized.
    #[serde(skip_serializing)]
    pub keep_command_bar_for_short_commands: Option<bool>,
    pub term: String,
    /// Wheel behaviour: pixel-smooth by default, whole rows as an opt-in.
    pub scroll_mode: ScrollMode,
    /// VT engine for new panes.
    pub vt_engine: VtEngineKind,
    /// True after the user explicitly chooses an engine in Settings. Older configs do not
    /// serialize this field, which is what lets the one-time default flip reach them while an
    /// explicit choice is preserved.
    pub vt_engine_explicit: bool,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            font_family: "Hack".to_owned(),
            font_family_customized: false,
            font_size: 10.0,
            line_height: TERMINAL_LINE_HEIGHT_DEFAULT,
            scrollback_lines: 10_000,
            scrollback_max_estimated_mib: 64,
            cursor_blink: true,
            cursor_style: CursorStyle::Block,
            cursor_style_explicit: false,
            running_command_presentation: RunningCommandPresentation::PersistentComposer,
            keep_command_bar_for_short_commands: None,
            term: "xterm-256color".to_owned(),
            scroll_mode: ScrollMode::Smooth,
            vt_engine: default_vt_engine(),
            vt_engine_explicit: false,
        }
    }
}

impl TerminalConfig {
    /// Resolve a stable macOS monospace default. `SF Mono` is not guaranteed
    /// to be available to third-party applications and can silently fall back
    /// to a proportional face in the renderer.
    #[must_use]
    pub fn scrollback_budget_bytes(&self) -> usize {
        self.scrollback_max_estimated_mib
            .saturating_mul(1024 * 1024)
    }

    /// Retained history for a row whose `Vec<Cell>` can hold `row_capacity` cells.
    ///
    /// The old formula divided the MiB budget by a flat 256 bytes per *line*. A grid row is
    /// `capacity × size_of::<Cell>()`; at 268 columns and a doubled `Vec` capacity that is
    /// 9 600 bytes, i.e. the "96 MiB" ceiling really admitted 0.5–1.1 GiB per pane. The caller
    /// passes the modelled capacity (see `nexus-session`), so the budget can no longer lie.
    #[must_use]
    pub fn effective_scrollback_lines(&self, row_capacity: usize) -> usize {
        let bytes_per_row = row_capacity
            .max(1)
            .saturating_mul(TERMINAL_CELL_BYTES)
            .saturating_add(TERMINAL_ROW_OVERHEAD_BYTES);
        let byte_cap = self
            .scrollback_budget_bytes()
            .saturating_div(bytes_per_row.max(1));
        self.scrollback_lines.min(byte_cap)
    }

    /// Conservative retained history for a pane that is currently `columns` wide.
    ///
    /// A widening resize lets `Vec::reserve` double the row capacity, so the budget is computed
    /// against `2 × columns`. That keeps the *next* column of drag inside the same byte ceiling
    /// instead of adding an unbudgeted step.
    #[must_use]
    pub fn effective_scrollback_lines_for_columns(&self, columns: usize) -> usize {
        self.effective_scrollback_lines(columns.saturating_mul(2))
    }

    #[must_use]
    pub fn resolved_font_family(&self) -> &str {
        let configured = self.font_family.trim();
        if configured.is_empty() || configured.eq_ignore_ascii_case("SF Mono") {
            "Hack"
        } else {
            configured
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorStyle {
    Block,
    Beam,
    Underline,
}

/// Terminal wheel behaviour. Pixel-smooth scrolling is the default; whole-row scrolling
/// remains an explicit opt-in for users who prefer row snapping.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrollMode {
    /// Whole visual rows, with momentum settled onto the nearest row.
    Line,
    /// Pixel offset with no row snapping. The default.
    #[default]
    Smooth,
}

impl ScrollMode {
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "line" => Some(Self::Line),
            "smooth" => Some(Self::Smooth),
            _ => None,
        }
    }

    #[must_use]
    pub const fn config_name(self) -> &'static str {
        match self {
            Self::Line => "line",
            Self::Smooth => "smooth",
        }
    }
}

/// Which of the two configured themes is active.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceMode {
    /// Follow the operating system appearance.
    System,
    /// Always use `light_theme`.
    Light,
    /// Always use `dark_theme`.
    #[default]
    Dark,
}

impl AppearanceMode {
    #[must_use]
    pub const fn config_name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct AppearanceConfig {
    /// Legacy single-theme key. Read once for migration; never written again.
    #[serde(skip_serializing)]
    pub theme: String,
    /// Legacy OS-follow flag, folded into `appearance_mode` during migration.
    #[serde(skip_serializing)]
    pub sync_with_os: bool,
    /// System / Light / Dark selection.
    pub appearance_mode: AppearanceMode,
    /// Theme used when the resolved appearance is dark.
    pub dark_theme: String,
    /// Theme used when the resolved appearance is light.
    pub light_theme: String,
    pub window_opacity: f32,
    pub window_blur_radius: f32,
    /// Proportional font used by tabs, settings and application chrome.
    pub ui_font_family: String,
    pub ui_font_size: f32,
    /// Set after the user changes either typography control. Older configs
    /// without this field receive the compact iteration-44 defaults once.
    pub typography_customized: bool,
    pub zoom: f32,
    pub reduced_motion: bool,
    /// Manual height of the per-pane smart composer in logical pixels. `None` keeps the
    /// auto-grown height; double-clicking the composer's top edge restores it.
    pub composer_height: Option<f32>,
    /// Opt-in Warp-style left tab rail. Off by default; the horizontal strip is used otherwise.
    pub vertical_tabs: bool,
    /// Width of the vertical tab rail in logical pixels, clamped to 140..360.
    pub vertical_tabs_width: f32,
    /// Name a non-running local tab after its shell interpreter (zsh, bash, …) instead of the
    /// current folder. Off by default: the folder name stays the primary tab label.
    pub tab_show_shell: bool,
    /// Show an animated spinner in place of the tab icon while a command runs. Off by default.
    pub tab_running_spinner: bool,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            theme: String::new(),
            sync_with_os: false,
            appearance_mode: AppearanceMode::Dark,
            dark_theme: crate::theme::DEFAULT_DARK_THEME.to_owned(),
            light_theme: crate::theme::DEFAULT_LIGHT_THEME.to_owned(),
            window_opacity: 1.0,
            window_blur_radius: 1.0,
            ui_font_family: ".SystemUIFont".to_owned(),
            ui_font_size: 10.5,
            typography_customized: false,
            zoom: 1.0,
            reduced_motion: false,
            composer_height: None,
            vertical_tabs: false,
            vertical_tabs_width: 200.0,
            tab_show_shell: false,
            tab_running_spinner: false,
        }
    }
}

impl AppConfig {
    #[must_use]
    pub fn effective_terminal_font_size(&self) -> f32 {
        (self.terminal.font_size * self.appearance.zoom).clamp(6.0, 108.0)
    }

    #[must_use]
    pub fn effective_ui_font_size(&self) -> f32 {
        (self.appearance.ui_font_size * self.appearance.zoom).clamp(6.0, 72.0)
    }
}

impl AppearanceConfig {
    /// Theme key for a resolved dark/light appearance, ignoring explicit mode overrides.
    #[must_use]
    pub fn theme_key_for(&self, dark: bool) -> &str {
        if dark {
            &self.dark_theme
        } else {
            &self.light_theme
        }
    }

    /// Resolve the active theme key. `os_dark` is the operating system appearance.
    #[must_use]
    pub fn resolved_theme_key(&self, os_dark: bool) -> &str {
        match self.appearance_mode {
            AppearanceMode::Dark => &self.dark_theme,
            AppearanceMode::Light => &self.light_theme,
            AppearanceMode::System => self.theme_key_for(os_dark),
        }
    }

    /// Resolve the appearance that the active theme belongs to.
    #[must_use]
    pub fn resolved_appearance(&self, os_dark: bool) -> crate::theme::ThemeAppearance {
        match self.appearance_mode {
            AppearanceMode::Dark => crate::theme::ThemeAppearance::Dark,
            AppearanceMode::Light => crate::theme::ThemeAppearance::Light,
            AppearanceMode::System => {
                if os_dark {
                    crate::theme::ThemeAppearance::Dark
                } else {
                    crate::theme::ThemeAppearance::Light
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdatePolicy {
    /// Never contact a release source automatically. Manual checks remain allowed.
    #[default]
    Manual,
    /// A future configured release source may check in the background and notify,
    /// but applying an update remains an explicit user action.
    Notify,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateConfig {
    pub enabled: bool,
    pub channel: String,
    pub policy: UpdatePolicy,
    /// Empty until a signed Nexus release endpoint is adopted. The updater
    /// foundation must not invent or contact a default endpoint.
    pub manifest_url: String,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            channel: "stable".to_owned(),
            policy: UpdatePolicy::Manual,
            manifest_url: String::new(),
        }
    }
}

impl AppearanceConfig {
    #[must_use]
    pub fn resolved_ui_font_family(&self) -> &str {
        let configured = self.ui_font_family.trim();
        if configured.is_empty() {
            ".SystemUIFont"
        } else {
            configured
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SecurityConfig {
    pub osc52: Osc52Policy,
    pub allow_file_links: bool,
    pub redact_environment_in_logs: bool,
    pub max_osc_payload_bytes: usize,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            osc52: Osc52Policy::Ask,
            allow_file_links: true,
            redact_environment_in_logs: true,
            max_osc_payload_bytes: 32 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Osc52Policy {
    Deny,
    Ask,
    Allow,
}

/// Rotation budget for the on-disk log file.
pub const LOGGING_MAX_FILE_BYTES_DEFAULT: u64 = 10 * 1024 * 1024;
pub const LOGGING_MAX_FILE_BYTES_MIN: u64 = 256 * 1024;
pub const LOGGING_MAX_FILE_BYTES_MAX: u64 = 1024 * 1024 * 1024;
/// Number of files kept in the rotation ring, *including* the active `nexus.log`.
pub const LOGGING_MAX_FILES_DEFAULT: usize = 5;
pub const LOGGING_MAX_FILES_MIN: usize = 1;
pub const LOGGING_MAX_FILES_MAX: usize = 64;

/// Verbosity floor for the diagnostic subscriber.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Trace,
}

impl LogLevel {
    pub const ALL: [Self; 5] = [
        Self::Error,
        Self::Warn,
        Self::Info,
        Self::Debug,
        Self::Trace,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Error => "Error",
            Self::Warn => "Warning",
            Self::Info => "Info",
            Self::Debug => "Debug",
            Self::Trace => "Trace",
        }
    }

    /// Lowercase name used by `RUST_LOG`-style filters.
    #[must_use]
    pub const fn as_filter_name(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }
}

/// On-disk diagnostic logging.
///
/// A packaged macOS `.app` has no attached terminal, so `just dev` output is the only
/// place logs used to reach. These settings let the running application persist the same
/// diagnostics to a rotating file that survives a hang, a crash or a force-quit.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LoggingConfig {
    /// Persist the diagnostic stream to `nexus.log` in [`AppConfig::log_dir`].
    pub file_enabled: bool,
    /// Raise the verbosity floor to `debug` and enable the high-frequency
    /// pipeline/UI instrumentation that is too expensive to keep on permanently.
    pub debug_enabled: bool,
    /// Verbosity floor used when [`Self::debug_enabled`] is off.
    pub level: LogLevel,
    /// Rotate once the active file would grow past this size.
    pub max_file_bytes: u64,
    /// Files kept in the rotation ring, including the active one.
    pub max_files: usize,
    /// Keep mirroring records to stderr, which is what `just dev` shows.
    pub stderr_enabled: bool,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            file_enabled: false,
            debug_enabled: false,
            level: LogLevel::Info,
            max_file_bytes: LOGGING_MAX_FILE_BYTES_DEFAULT,
            max_files: LOGGING_MAX_FILES_DEFAULT,
            stderr_enabled: true,
        }
    }
}

impl LoggingConfig {
    /// Effective verbosity floor, with the debug switch winning over the stored level.
    #[must_use]
    pub const fn effective_level(&self) -> LogLevel {
        if self.debug_enabled {
            LogLevel::Debug
        } else {
            self.level
        }
    }

    #[must_use]
    pub fn normalized(mut self) -> Self {
        self.max_file_bytes = self
            .max_file_bytes
            .clamp(LOGGING_MAX_FILE_BYTES_MIN, LOGGING_MAX_FILE_BYTES_MAX);
        self.max_files = self
            .max_files
            .clamp(LOGGING_MAX_FILES_MIN, LOGGING_MAX_FILES_MAX);
        self
    }

    /// Upper bound on the disk the rotation ring may occupy.
    #[must_use]
    pub const fn ring_budget_bytes(&self) -> u64 {
        self.max_file_bytes.saturating_mul(self.max_files as u64)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "serialized UI feature flags are independent compatibility settings"
)]
#[serde(default)]
pub struct BlockUiConfig {
    pub compact: bool,
    pub show_cwd: bool,
    pub show_duration: bool,
    /// Show the optional per-block text/Bash/Python presentation selector.
    /// Disabled by default to keep the hot timeline header compact and allocation-free.
    pub show_syntax_selector: bool,
    pub max_live_lines: usize,
    /// Completed blocks retained in one session's snapshot. Older blocks are dropped from the
    /// timeline, which is what actually frees their frozen output.
    pub max_retained_blocks: usize,
    /// Total frozen output bytes retained per session before the oldest completed blocks are
    /// evicted.
    pub max_total_output_bytes: usize,
    pub max_materialized_blocks: usize,
    pub max_materialized_lines_per_block: usize,
    pub submit_confirmation_timeout_ms: u64,
}

impl Default for BlockUiConfig {
    fn default() -> Self {
        Self {
            compact: true,
            show_cwd: true,
            show_duration: true,
            show_syntax_selector: false,
            max_live_lines: 5_000,
            max_retained_blocks: 500,
            max_total_output_bytes: 128 * 1024 * 1024,
            max_materialized_blocks: 24,
            max_materialized_lines_per_block: 160,
            submit_confirmation_timeout_ms: 2_000,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ErgonomicsConfig {
    pub enabled: bool,
    pub mode: String,
    pub prompt_context: bool,
    pub autosuggestions: AutosuggestionsConfig,
    pub completion: CompletionConfig,
    pub history: HistoryConfig,
    pub file_picker: FilePickerConfig,
    pub path_highlighting: PathHighlightingConfig,
    pub git: GitConfig,
}

impl Default for ErgonomicsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: "native".to_owned(),
            prompt_context: true,
            autosuggestions: AutosuggestionsConfig::default(),
            completion: CompletionConfig::default(),
            history: HistoryConfig::default(),
            file_picker: FilePickerConfig::default(),
            path_highlighting: PathHighlightingConfig::default(),
            git: GitConfig::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AutosuggestionsConfig {
    pub enabled: bool,
    pub contextual_next_command: bool,
    pub intent_tip: IntentTipConfig,
    pub accept_key: String,
    pub partial_accept_key: String,
    pub sources: Vec<String>,
    pub max_buffer_bytes: usize,
    pub max_suggestion_bytes: usize,
    pub opacity: f32,
    pub ignore_patterns: Vec<String>,
}

impl Default for AutosuggestionsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            contextual_next_command: true,
            intent_tip: IntentTipConfig::default(),
            accept_key: "Tab".to_owned(),
            partial_accept_key: "Alt+Right".to_owned(),
            sources: vec![
                "session_history".to_owned(),
                "cwd_history".to_owned(),
                "repo_history".to_owned(),
                "global_history".to_owned(),
                "completion".to_owned(),
            ],
            max_buffer_bytes: 8_192,
            max_suggestion_bytes: 32_768,
            opacity: 0.45,
            ignore_patterns: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct IntentTipConfig {
    pub enabled: bool,
    /// Show the explicit Ctrl+Y Cactus affordance in the composer footer.
    pub show_shortcut_hint: bool,
    /// Allow an explicit Ctrl+Y request to fall back to the selected network LLM profile
    /// after the local Cactus/Needle pipeline cannot produce a command. Automatic tips
    /// are always local-only.
    pub online_fallback_enabled: bool,
    pub provider: String,
    pub debounce_ms: u64,
    pub max_input_bytes: usize,
    pub max_tip_bytes: usize,
    pub max_candidate_tools: usize,
    pub min_confidence: f32,
    pub process_control_min_confidence: f32,
    pub slow_deadline_ms: u64,
    pub circuit_breaker_failures: u8,
    pub circuit_breaker_cooldown_secs: u64,
}

impl Default for IntentTipConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            show_shortcut_hint: true,
            online_fallback_enabled: false,
            provider: "cactus-needle".to_owned(),
            debounce_ms: 180,
            max_input_bytes: 512,
            max_tip_bytes: 1_024,
            max_candidate_tools: 8,
            min_confidence: 0.72,
            process_control_min_confidence: 0.80,
            slow_deadline_ms: 250,
            circuit_breaker_failures: 3,
            circuit_breaker_cooldown_secs: 60,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct CompletionConfig {
    pub enabled: bool,
    pub explicit_key: String,
    pub show_descriptions: bool,
    pub group_results: bool,
    pub late_batches: bool,
    pub max_visible_rows: usize,
    pub ranking: String,
    pub shell_sidecar: bool,
}

impl Default for CompletionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            explicit_key: "Ctrl+Space".to_owned(),
            show_descriptions: true,
            group_results: true,
            late_batches: true,
            max_visible_rows: 14,
            ranking: "balanced".to_owned(),
            shell_sidecar: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct HistoryConfig {
    pub enabled: bool,
    pub key: String,
    pub record: bool,
    pub ignore_space: bool,
    pub deduplicate: bool,
    pub max_entries: usize,
    pub max_database_mib: usize,
    pub redact_secrets: bool,
    pub redaction_allowlist: Vec<String>,
    pub additional_secret_patterns: Vec<String>,
    pub store_cwd: bool,
    pub store_git_context: bool,
    pub hot_cache_entries: usize,
    pub hot_cache_mib: usize,
    pub persist_output: bool,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            key: "Ctrl+R".to_owned(),
            record: true,
            ignore_space: true,
            deduplicate: true,
            max_entries: 1_000_000,
            max_database_mib: 256,
            redact_secrets: true,
            redaction_allowlist: Vec::new(),
            additional_secret_patterns: Vec::new(),
            store_cwd: true,
            store_git_context: true,
            hot_cache_entries: 30_000,
            hot_cache_mib: 32,
            persist_output: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct FilePickerConfig {
    pub enabled: bool,
    pub key: String,
    pub respect_gitignore: bool,
    pub show_hidden: bool,
    pub follow_symlinks: bool,
    pub max_candidates: usize,
    pub max_depth: usize,
}

impl Default for FilePickerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            key: "Ctrl+T".to_owned(),
            respect_gitignore: true,
            show_hidden: false,
            follow_symlinks: false,
            max_candidates: 100_000,
            max_depth: 25,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PathHighlightingConfig {
    pub enabled: bool,
    pub safe_env_expansion: bool,
    pub network_mount_timeout_ms: u64,
    pub missing_path_style: String,
}

impl Default for PathHighlightingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            safe_env_expansion: true,
            network_mount_timeout_ms: 250,
            missing_path_style: "neutral".to_owned(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct GitConfig {
    pub enabled: bool,
    pub show_context_chip: bool,
    pub show_dirty_counts: bool,
    pub show_ahead_behind: bool,
    pub timeout_ms: u64,
}

impl Default for GitConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            show_context_chip: true,
            show_dirty_counts: true,
            show_ahead_behind: false,
            timeout_ms: 1_000,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GitReviewConfig {
    pub enabled: bool,
    pub soft_limit_lines: usize,
    pub hard_limit_lines: usize,
    pub soft_limit_mib: usize,
    pub hard_limit_mib: usize,
    pub max_untracked_file_kib: usize,
    pub word_diff: bool,
}

impl Default for GitReviewConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            soft_limit_lines: 20_000,
            hard_limit_lines: 100_000,
            soft_limit_mib: 5,
            hard_limit_mib: 16,
            max_untracked_file_kib: 512,
            word_diff: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MascotConfig {
    pub enabled: bool,
    pub animation: bool,
    pub max_fps: u8,
}

impl Default for MascotConfig {
    fn default() -> Self {
        Self {
            // The mascot is an opt-in decoration. A fresh install gets the clean terminal
            // chrome; users who want the character can still enable it in Settings and the
            // `mascot` build feature keeps the implementation available.
            enabled: false,
            animation: true,
            max_fps: 8,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiProviderKind {
    #[default]
    OpenAiResponses,
    OpenAiCompatible,
    AnthropicMessages,
}

impl AiProviderKind {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::OpenAiResponses => "OpenAI Responses",
            Self::OpenAiCompatible => "OpenAI-compatible",
            Self::AnthropicMessages => "Anthropic Messages",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiProviderProfileKind {
    #[default]
    OpenRouter,
    OpenAiCompatible,
}

impl AiProviderProfileKind {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::OpenRouter => "OpenRouter",
            Self::OpenAiCompatible => "OpenAI-compatible",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AiProviderProfile {
    pub id: String,
    pub name: String,
    pub kind: AiProviderProfileKind,
    /// Empty for `OpenRouter` means the built-in <https://openrouter.ai/api/v1> endpoint.
    pub endpoint: String,
    pub model: String,
    pub require_api_key: bool,
}

impl Default for AiProviderProfile {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: "Provider".to_owned(),
            kind: AiProviderProfileKind::OpenRouter,
            endpoint: String::new(),
            model: String::new(),
            require_api_key: true,
        }
    }
}

impl AiProviderProfile {
    #[must_use]
    pub fn resolved_endpoint(&self) -> String {
        match self.kind {
            AiProviderProfileKind::OpenRouter if self.endpoint.trim().is_empty() => {
                "https://openrouter.ai/api/v1".to_owned()
            }
            _ => self.endpoint.trim().trim_end_matches('/').to_owned(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    pub enabled: bool,
    /// Named provider profiles. Credentials stay outside config in the protected local credential store and are keyed by profile id.
    pub providers: Vec<AiProviderProfile>,
    /// Selected provider for the main assistant. None is an intentional supported state.
    pub chat_provider_id: Option<String>,
    /// Selected provider for explicit Cactus online fallback. None disables that route.
    pub cactus_fallback_provider_id: Option<String>,
    pub provider: AiProviderKind,
    pub profile_id: String,
    pub endpoint: String,
    pub model: String,
    pub system_prompt: String,
    pub require_api_key: bool,
    pub connect_timeout_ms: u64,
    pub request_timeout_ms: u64,
    pub max_context_bytes: usize,
    pub max_output_tokens: u32,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            providers: Vec::new(),
            chat_provider_id: None,
            cactus_fallback_provider_id: None,
            provider: AiProviderKind::OpenAiResponses,
            profile_id: "default".to_owned(),
            endpoint: "https://api.openai.com".to_owned(),
            model: String::new(),
            system_prompt: String::new(),
            require_api_key: true,
            connect_timeout_ms: 10_000,
            request_timeout_ms: 120_000,
            max_context_bytes: 256 * 1024,
            max_output_tokens: 4_096,
        }
    }
}

impl AiConfig {
    #[must_use]
    pub fn provider_profile(&self, id: &str) -> Option<&AiProviderProfile> {
        self.providers.iter().find(|profile| profile.id == id)
    }

    #[must_use]
    pub fn runtime_for_profile(&self, id: &str) -> Option<Self> {
        let profile = self.provider_profile(id)?;
        let endpoint = profile.resolved_endpoint();
        if profile.id.trim().is_empty() || endpoint.is_empty() || profile.model.trim().is_empty() {
            return None;
        }
        let mut runtime = self.clone();
        // Both user-facing provider profile kinds deliberately use the already-hardened
        // OpenAI-compatible Chat Completions transport. OpenRouter is a preset, not a
        // separate authority/runtime.
        runtime.provider = AiProviderKind::OpenAiCompatible;
        runtime.profile_id.clone_from(&profile.id);
        runtime.endpoint = endpoint;
        profile.model.trim().clone_into(&mut runtime.model);
        runtime.require_api_key = profile.require_api_key;
        Some(runtime)
    }

    #[must_use]
    pub fn selected_chat_runtime(&self) -> Option<Self> {
        if let Some(id) = self.chat_provider_id.as_deref() {
            return self.runtime_for_profile(id);
        }
        // Backward compatibility for pre-profile configs. Once a profile list exists, an
        // explicit None selector must stay None instead of silently using the legacy fields.
        if self.providers.is_empty() && !self.model.trim().is_empty() {
            return Some(self.clone());
        }
        None
    }

    #[must_use]
    pub fn selected_cactus_fallback_runtime(&self) -> Option<Self> {
        self.cactus_fallback_provider_id
            .as_deref()
            .and_then(|id| self.runtime_for_profile(id))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct OmniboxConfig {
    pub enabled: bool,
    pub preserve_mode_drafts: bool,
    pub at_prefix_ai: bool,
}

impl Default for OmniboxConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            preserve_mode_drafts: true,
            at_prefix_ai: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "serialized search feature flags are independent compatibility settings"
)]
#[serde(default)]
pub struct WorkspaceSearchConfig {
    pub enabled: bool,
    pub show_preview: bool,
    pub debounce_ms: u64,
    pub max_results: usize,
    pub max_preview_kib: usize,
    pub max_file_mib: usize,
    pub timeout_ms: u64,
    pub respect_gitignore: bool,
    pub include_hidden: bool,
    pub fts_accelerator: bool,
}

impl Default for WorkspaceSearchConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            show_preview: true,
            debounce_ms: 125,
            max_results: 200,
            max_preview_kib: 2_048,
            max_file_mib: 5,
            timeout_ms: 2_000,
            respect_gitignore: true,
            include_hidden: false,
            fts_accelerator: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionArchiveConfig {
    pub enabled: bool,
    pub max_archives: usize,
    pub retention_days: u32,
    pub max_command_refs: usize,
    pub persist_output: bool,
}

impl Default for SessionArchiveConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_archives: 30,
            retention_days: 30,
            max_command_refs: 100,
            persist_output: false,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillsConfig {
    /// Off by default even in a `--features skills` build: the runtime is compiled in but the
    /// product surface stays opt-in.
    pub enabled: bool,
    /// Primary catalog source. Network synchronization is intentionally deferred;
    /// file:// URLs and local paths are usable by the MVP mirror updater.
    pub catalog_url: String,
    /// Optional override for the local catalog mirror directory.
    pub catalog_cache_dir: Option<PathBuf>,
    /// Extra trusted-local package roots scanned after bundled and managed roots.
    pub additional_roots: Vec<PathBuf>,
    /// When enabled, completed mini-app output is also materialized as a synthetic
    /// timeline block. The mini-app panel remains the immediate interaction surface.
    pub emit_completion_block: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct McpConfig {
    pub server: McpServerConfig,
    pub client: McpClientConfig,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "serialized MCP capability flags intentionally remain independent"
)]
#[serde(default)]
pub struct McpServerConfig {
    pub enabled: bool,
    pub profile_id: String,
    pub protocol_baseline: String,
    pub active_workspace_only: bool,
    pub allow_context_metadata: bool,
    pub allow_command_history: bool,
    pub allow_workspace_search: bool,
    pub allow_failure_summary: bool,
    pub allow_block_output: bool,
    pub disclose_absolute_paths: bool,
    pub disclose_host_labels: bool,
    pub max_items: usize,
    pub max_bytes: usize,
}

impl Default for McpServerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            profile_id: "default".to_owned(),
            protocol_baseline: "2025-11-25".to_owned(),
            active_workspace_only: true,
            allow_context_metadata: true,
            allow_command_history: false,
            allow_workspace_search: false,
            allow_failure_summary: false,
            allow_block_output: false,
            disclose_absolute_paths: false,
            disclose_host_labels: false,
            max_items: 50,
            max_bytes: 1024 * 1024,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct McpClientConfig {
    pub enabled: bool,
    pub local_stdio_only: bool,
    pub auto_start_workspace_servers: bool,
}

impl Default for McpClientConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            local_stdio_only: true,
            auto_start_workspace_servers: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SshConfig {
    pub enabled: bool,
    pub openssh_path: Option<PathBuf>,
    pub connect_timeout_ms: u64,
    pub keepalive_interval_seconds: u64,
    pub keepalive_count_max: u32,
    pub control_persist_seconds: u64,
    pub idle_disconnect_seconds: u64,
    pub max_connections: usize,
    pub max_transfers: usize,
    pub max_transfers_per_host: usize,
    pub transfer_chunk_bytes: usize,
    /// Preselected mode for newly added SSH hosts (`"enhanced"` or `"classic"`).
    /// Enhanced hosts automatically fall back to Classic when the Bash probe fails.
    pub default_remote_mode: String,
    pub accept_new_hosts: bool,
    /// Replay the captured SSH login banner/MOTD as a forced welcome block at
    /// session bootstrap. Disable to keep the classic flow where remote startup
    /// output is never restored into blocks.
    pub restore_welcome_blocks: bool,
}

impl Default for SshConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            openssh_path: None,
            connect_timeout_ms: 20_000,
            keepalive_interval_seconds: 30,
            keepalive_count_max: 3,
            control_persist_seconds: 600,
            idle_disconnect_seconds: 600,
            max_connections: 32,
            max_transfers: 4,
            max_transfers_per_host: 2,
            transfer_chunk_bytes: 64 * 1024,
            default_remote_mode: "enhanced".to_owned(),
            accept_new_hosts: false,
            restore_welcome_blocks: false,
        }
    }
}

fn trim_string_in_place(value: &mut String) {
    let end = value.trim_end().len();
    value.truncate(end);
    let start = value.len().saturating_sub(value.trim_start().len());
    if start > 0 {
        value.drain(..start);
    }
}

fn trim_url_in_place(value: &mut String) {
    trim_string_in_place(value);
    while value.ends_with('/') {
        value.pop();
    }
}

impl AppConfig {
    pub fn config_path() -> Result<PathBuf, ConfigError> {
        let directory = crate::paths::config_dir().ok_or(ConfigError::NoProjectDirectory)?;
        Ok(directory.join("config.toml"))
    }

    pub fn data_dir() -> Result<PathBuf, ConfigError> {
        crate::paths::data_dir().ok_or(ConfigError::NoProjectDirectory)
    }

    /// Directory that holds the rotating diagnostic log ring.
    ///
    /// Kept separate from [`Self::data_dir`] so a user can clear or attach the log
    /// directory without touching session archives, history or credentials.
    pub fn log_dir() -> Result<PathBuf, ConfigError> {
        Ok(Self::data_dir()?.join("logs"))
    }

    /// File name of the active log; rotated copies are `nexus.log.1` … `nexus.log.N`.
    pub const LOG_FILE_NAME: &'static str = "nexus.log";

    pub fn load_or_default() -> Result<Self, ConfigError> {
        let path = Self::config_path()?;
        if !path.exists() {
            return Self::default().validated();
        }
        Self::load_from(path)
    }

    pub fn load_from(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let content = fs::read_to_string(path)?;
        let config: Self = toml::from_str(&content)?;
        config.validated()
    }

    /// Fold the pre-154 single-theme fields into the Dark/Light pair.
    ///
    /// A known historical key keeps its palette and pins the mode to that appearance unless the
    /// user had asked to follow the OS. An unknown/empty value keeps the Legacy palette exactly
    /// as it rendered before the registry existed. The legacy fields are cleared so a second
    /// validation pass cannot overwrite a choice made in the new UI.
    fn migrate_appearance(&mut self) {
        let legacy = std::mem::take(&mut self.appearance.theme);
        let follow_os = std::mem::take(&mut self.appearance.sync_with_os);
        if !legacy.trim().is_empty() {
            if let Some(theme) = crate::theme::theme_by_key(&legacy) {
                match theme.appearance {
                    crate::theme::ThemeAppearance::Dark => {
                        theme.key.clone_into(&mut self.appearance.dark_theme);
                        self.appearance.appearance_mode = if follow_os {
                            AppearanceMode::System
                        } else {
                            AppearanceMode::Dark
                        };
                    }
                    crate::theme::ThemeAppearance::Light => {
                        theme.key.clone_into(&mut self.appearance.light_theme);
                        self.appearance.appearance_mode = if follow_os {
                            AppearanceMode::System
                        } else {
                            AppearanceMode::Light
                        };
                    }
                }
            } else {
                crate::theme::ThemeId::Legacy
                    .config_name()
                    .clone_into(&mut self.appearance.dark_theme);
                self.appearance.appearance_mode = AppearanceMode::Dark;
            }
        } else if follow_os {
            self.appearance.appearance_mode = AppearanceMode::System;
        }
        if !crate::theme::theme_key_exists(&self.appearance.dark_theme) {
            crate::theme::DEFAULT_DARK_THEME.clone_into(&mut self.appearance.dark_theme);
        }
        if !crate::theme::theme_key_exists(&self.appearance.light_theme) {
            crate::theme::DEFAULT_LIGHT_THEME.clone_into(&mut self.appearance.light_theme);
        }
    }

    pub fn validated(mut self) -> Result<Self, ConfigError> {
        // Iteration 153 one-time default flip. A config written before the flip has no
        // `vt_engine_explicit` key, so it parses `false` and follows the build default. A user
        // choice made in Settings (or by hand, with this flag) is never overridden.
        if !self.terminal.vt_engine_explicit {
            self.terminal.vt_engine = default_vt_engine();
        }
        self.terminal.vt_engine = self.terminal.vt_engine.effective(VT_GHOSTTY_COMPILED);
        // Iteration 175 one-time default flip: the command bar caret defaults to a block. A
        // config written before the explicit-choice marker parses `false` and follows the new
        // default; a style picked in Settings sets the marker and is preserved.
        if !self.terminal.cursor_style_explicit {
            self.terminal.cursor_style = CursorStyle::Block;
        }
        if let Some(legacy_keep_bar) = self.terminal.keep_command_bar_for_short_commands.take() {
            self.terminal.running_command_presentation = if legacy_keep_bar {
                RunningCommandPresentation::PersistentComposer
            } else {
                RunningCommandPresentation::WarpLike
            };
        }
        if self.terminal.font_size <= 0.0 || !self.terminal.font_size.is_finite() {
            return Err(ConfigError::Validation(
                "terminal.font_size must be a positive finite number".to_owned(),
            ));
        }
        let configured_font = self.terminal.font_family.trim();
        if !self.terminal.font_family_customized {
            // Iteration-112 and older defaulted to Menlo and had no font-specific
            // customization marker. Preserve explicit non-default choices, but migrate the
            // old default to Hack so the bundled/system family becomes the new default.
            if configured_font.is_empty()
                || configured_font.eq_ignore_ascii_case("SF Mono")
                || configured_font.eq_ignore_ascii_case("Menlo")
                || configured_font.eq_ignore_ascii_case("Hack")
            {
                "Hack".clone_into(&mut self.terminal.font_family);
            } else {
                self.terminal.font_family_customized = true;
            }
        } else if configured_font.is_empty() || configured_font.eq_ignore_ascii_case("SF Mono") {
            "Hack".clone_into(&mut self.terminal.font_family);
        }
        self.terminal.font_size = self.terminal.font_size.clamp(8.0, 72.0);
        self.terminal.line_height = normalize_terminal_line_height(self.terminal.line_height)
            .ok_or_else(|| {
                ConfigError::Validation("terminal.line_height must be a finite number".to_owned())
            })?;
        self.terminal.scrollback_lines = self
            .terminal
            .scrollback_lines
            .clamp(TERMINAL_SCROLLBACK_LINES_MIN, TERMINAL_SCROLLBACK_LINES_MAX);
        self.terminal.scrollback_max_estimated_mib =
            self.terminal.scrollback_max_estimated_mib.clamp(
                TERMINAL_SCROLLBACK_MAX_ESTIMATED_MIB_MIN,
                TERMINAL_SCROLLBACK_MAX_ESTIMATED_MIB_MAX,
            );
        if !self.appearance.typography_customized && self.terminal.font_size >= 11.5 {
            self.terminal.font_size = 10.0;
        }
        self.migrate_appearance();
        if let Ok(value) = std::env::var("NEXUS_SCROLL_MODE")
            && let Some(mode) = ScrollMode::from_name(&value)
        {
            self.terminal.scroll_mode = mode;
        }
        self.appearance.window_opacity = self.appearance.window_opacity.clamp(0.25, 1.0);
        if self.appearance.ui_font_family.trim().is_empty() {
            ".SystemUIFont".clone_into(&mut self.appearance.ui_font_family);
        }
        self.appearance.ui_font_size = self.appearance.ui_font_size.clamp(8.0, 24.0);
        self.appearance.zoom = self.appearance.zoom.clamp(0.5, 3.0);
        trim_string_in_place(&mut self.updates.channel);
        self.updates.channel.make_ascii_lowercase();
        if !matches!(self.updates.channel.as_str(), "stable" | "beta" | "nightly") {
            return Err(ConfigError::Validation(
                "updates.channel must be stable, beta, or nightly".to_owned(),
            ));
        }
        trim_url_in_place(&mut self.updates.manifest_url);
        self.security.max_osc_payload_bytes =
            self.security.max_osc_payload_bytes.clamp(1_024, 1_048_576);
        self.blocks.max_live_lines = self.blocks.max_live_lines.clamp(1_000, 100_000);
        self.blocks.max_retained_blocks = self.blocks.max_retained_blocks.clamp(10, 10_000);
        self.blocks.max_total_output_bytes = self
            .blocks
            .max_total_output_bytes
            .clamp(8 * 1024 * 1024, 512 * 1024 * 1024);
        self.blocks.max_materialized_blocks = self.blocks.max_materialized_blocks.clamp(10, 500);
        self.blocks.max_materialized_lines_per_block = self
            .blocks
            .max_materialized_lines_per_block
            .clamp(64, 2_000);
        self.blocks.submit_confirmation_timeout_ms = self
            .blocks
            .submit_confirmation_timeout_ms
            .clamp(100, 30_000);
        self.ergonomics.autosuggestions.max_buffer_bytes = self
            .ergonomics
            .autosuggestions
            .max_buffer_bytes
            .clamp(256, 1_048_576);
        self.ergonomics.autosuggestions.max_suggestion_bytes = self
            .ergonomics
            .autosuggestions
            .max_suggestion_bytes
            .clamp(256, 1_048_576);
        self.ergonomics.autosuggestions.opacity =
            self.ergonomics.autosuggestions.opacity.clamp(0.1, 0.9);
        let intent_tip = &mut self.ergonomics.autosuggestions.intent_tip;
        if intent_tip.provider.trim().is_empty() {
            "cactus-needle".clone_into(&mut intent_tip.provider);
        }
        intent_tip.debounce_ms = intent_tip.debounce_ms.clamp(80, 1_500);
        intent_tip.max_input_bytes = intent_tip.max_input_bytes.clamp(64, 4_096);
        intent_tip.max_tip_bytes = intent_tip.max_tip_bytes.clamp(128, 4_096);
        intent_tip.max_candidate_tools = intent_tip.max_candidate_tools.clamp(1, 8);
        intent_tip.min_confidence = intent_tip.min_confidence.clamp(0.0, 1.0);
        intent_tip.process_control_min_confidence = intent_tip
            .process_control_min_confidence
            .clamp(intent_tip.min_confidence, 1.0);
        intent_tip.slow_deadline_ms = intent_tip.slow_deadline_ms.clamp(50, 2_000);
        intent_tip.circuit_breaker_failures = intent_tip.circuit_breaker_failures.clamp(1, 10);
        intent_tip.circuit_breaker_cooldown_secs =
            intent_tip.circuit_breaker_cooldown_secs.clamp(5, 600);
        self.ergonomics.completion.max_visible_rows =
            self.ergonomics.completion.max_visible_rows.clamp(4, 50);
        self.ergonomics.history.max_entries =
            self.ergonomics.history.max_entries.clamp(1_000, 10_000_000);
        self.ergonomics.history.max_database_mib =
            self.ergonomics.history.max_database_mib.clamp(16, 4_096);
        self.ergonomics.history.hot_cache_entries = self
            .ergonomics
            .history
            .hot_cache_entries
            .clamp(1_000, 100_000);
        self.ergonomics.history.hot_cache_mib = self.ergonomics.history.hot_cache_mib.clamp(4, 256);
        self.ergonomics.history.redaction_allowlist.truncate(256);
        self.ergonomics
            .history
            .additional_secret_patterns
            .truncate(64);
        self.ergonomics
            .history
            .redaction_allowlist
            .retain(|value| !value.is_empty() && value.len() <= 4_096);
        self.ergonomics
            .history
            .additional_secret_patterns
            .retain(|value| !value.is_empty() && value.len() <= 1_024);
        self.ergonomics.file_picker.max_candidates = self
            .ergonomics
            .file_picker
            .max_candidates
            .clamp(1_000, 1_000_000);
        self.ergonomics.file_picker.max_depth = self.ergonomics.file_picker.max_depth.clamp(1, 100);
        self.ergonomics.git.timeout_ms = self.ergonomics.git.timeout_ms.clamp(50, 5_000);
        self.git_review.soft_limit_lines = self.git_review.soft_limit_lines.clamp(1_000, 250_000);
        self.git_review.hard_limit_lines = self
            .git_review
            .hard_limit_lines
            .clamp(self.git_review.soft_limit_lines, 1_000_000);
        self.git_review.soft_limit_mib = self.git_review.soft_limit_mib.clamp(1, 64);
        self.git_review.hard_limit_mib = self
            .git_review
            .hard_limit_mib
            .clamp(self.git_review.soft_limit_mib, 256);
        self.git_review.max_untracked_file_kib =
            self.git_review.max_untracked_file_kib.clamp(16, 8 * 1024);
        self.mascot.max_fps = self.mascot.max_fps.clamp(1, 10);
        self.ai.providers.truncate(32);
        let mut seen_provider_ids = std::collections::HashSet::new();
        self.ai.providers.retain_mut(|profile| {
            profile.id = profile.id.trim().chars().take(128).collect();
            profile.name = profile.name.trim().chars().take(128).collect();
            profile.endpoint = profile
                .endpoint
                .trim()
                .trim_end_matches('/')
                .chars()
                .take(2_048)
                .collect();
            profile.model = profile.model.trim().chars().take(256).collect();
            !profile.id.is_empty()
                && !profile.name.is_empty()
                && !profile.model.is_empty()
                && seen_provider_ids.insert(profile.id.clone())
        });
        self.ai.chat_provider_id = self.ai.chat_provider_id.take().and_then(|id| {
            let id = id.trim().to_owned();
            self.ai
                .providers
                .iter()
                .any(|profile| profile.id == id)
                .then_some(id)
        });
        self.ai.cactus_fallback_provider_id =
            self.ai.cactus_fallback_provider_id.take().and_then(|id| {
                let id = id.trim().to_owned();
                self.ai
                    .providers
                    .iter()
                    .any(|profile| profile.id == id)
                    .then_some(id)
            });
        trim_string_in_place(&mut self.ai.profile_id);
        if self.ai.profile_id.is_empty() {
            "default".clone_into(&mut self.ai.profile_id);
        }
        trim_url_in_place(&mut self.ai.endpoint);
        trim_string_in_place(&mut self.ai.model);
        self.ai.system_prompt = self.ai.system_prompt.trim().chars().take(16_384).collect();
        self.ai.connect_timeout_ms = self.ai.connect_timeout_ms.clamp(1_000, 60_000);
        self.ai.request_timeout_ms = self.ai.request_timeout_ms.clamp(5_000, 600_000);
        self.ai.max_context_bytes = self.ai.max_context_bytes.clamp(4_096, 2 * 1024 * 1024);
        self.ai.max_output_tokens = self.ai.max_output_tokens.clamp(256, 65_536);
        self.workspace_search.debounce_ms = self.workspace_search.debounce_ms.clamp(50, 2_000);
        self.workspace_search.max_results = self.workspace_search.max_results.clamp(10, 5_000);
        self.workspace_search.max_preview_kib =
            self.workspace_search.max_preview_kib.clamp(64, 16 * 1024);
        self.workspace_search.max_file_mib = self.workspace_search.max_file_mib.clamp(1, 64);
        self.workspace_search.timeout_ms = self.workspace_search.timeout_ms.clamp(100, 30_000);
        self.session_archive.max_archives = self.session_archive.max_archives.clamp(1, 500);
        self.session_archive.retention_days = self.session_archive.retention_days.clamp(1, 3650);
        self.session_archive.max_command_refs =
            self.session_archive.max_command_refs.clamp(1, 1_000);
        trim_string_in_place(&mut self.skills.catalog_url);
        self.skills.additional_roots.truncate(32);
        trim_string_in_place(&mut self.mcp.server.profile_id);
        if self.mcp.server.profile_id.is_empty() {
            "default".clone_into(&mut self.mcp.server.profile_id);
        }
        if self.mcp.server.protocol_baseline != "2025-11-25" {
            "2025-11-25".clone_into(&mut self.mcp.server.protocol_baseline);
        }
        self.mcp.server.max_items = self.mcp.server.max_items.clamp(1, 1_000);
        self.mcp.server.max_bytes = self.mcp.server.max_bytes.clamp(4 * 1024, 16 * 1024 * 1024);
        self.shell.integration_timeout_ms = self.shell.integration_timeout_ms.clamp(250, 15_000);
        self.ssh.connect_timeout_ms = self.ssh.connect_timeout_ms.clamp(1_000, 120_000);
        self.ssh.keepalive_interval_seconds = self.ssh.keepalive_interval_seconds.clamp(5, 600);
        self.ssh.keepalive_count_max = self.ssh.keepalive_count_max.clamp(1, 20);
        self.ssh.control_persist_seconds = self.ssh.control_persist_seconds.clamp(30, 86_400);
        self.ssh.idle_disconnect_seconds = self.ssh.idle_disconnect_seconds.clamp(30, 86_400);
        self.ssh.max_connections = self.ssh.max_connections.clamp(1, 256);
        self.ssh.max_transfers = self.ssh.max_transfers.clamp(1, 32);
        self.ssh.max_transfers_per_host = self.ssh.max_transfers_per_host.clamp(1, 16);
        self.ssh.transfer_chunk_bytes = self.ssh.transfer_chunk_bytes.clamp(8 * 1024, 1024 * 1024);
        self.logging = self.logging.clone().normalized();
        Ok(self)
    }

    pub fn save(&self) -> Result<PathBuf, ConfigError> {
        let path = Self::config_path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension("toml.tmp");
        let backup = path.with_extension("toml.last-good");
        if path.exists() {
            let _ = fs::copy(&path, &backup);
        }
        fs::write(&temp, toml::to_string_pretty(&self.clone().validated()?)?)?;
        fs::rename(temp, &path)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn config_engine_default_and_explicit_choice() {
        let default = AppConfig::default();
        assert_eq!(default.terminal.vt_engine, default_vt_engine());
        assert_eq!(
            default_vt_engine(),
            if VT_GHOSTTY_COMPILED {
                VtEngineKind::Ghostty
            } else {
                VtEngineKind::Alacritty
            }
        );

        let mut explicit = AppConfig::default();
        explicit.terminal.vt_engine = VtEngineKind::Alacritty;
        explicit.terminal.vt_engine_explicit = true;
        assert_eq!(
            explicit.validated().expect("valid").terminal.vt_engine,
            VtEngineKind::Alacritty
        );

        let mut ghostty = AppConfig::default();
        ghostty.terminal.vt_engine = VtEngineKind::Ghostty;
        ghostty.terminal.vt_engine_explicit = true;
        assert_eq!(
            ghostty.validated().expect("valid").terminal.vt_engine,
            if VT_GHOSTTY_COMPILED {
                VtEngineKind::Ghostty
            } else {
                VtEngineKind::Alacritty
            }
        );
    }

    #[test]
    fn a_pre_flip_config_without_the_explicit_flag_follows_the_build_default() {
        let decoded: AppConfig =
            toml::from_str("[terminal]\nvt_engine = \"alacritty\"\n").expect("parse");
        assert!(!decoded.terminal.vt_engine_explicit);
        assert_eq!(
            decoded.validated().expect("valid").terminal.vt_engine,
            default_vt_engine()
        );
    }

    #[test]
    fn unavailable_ghostty_is_clamped_at_the_config_boundary() {
        assert_eq!(
            VtEngineKind::Ghostty.effective(false),
            VtEngineKind::Alacritty
        );
        assert_eq!(VtEngineKind::Ghostty.effective(true), VtEngineKind::Ghostty);
        assert_eq!(
            VtEngineKind::Alacritty.effective(false),
            VtEngineKind::Alacritty
        );
        assert_eq!(VtEngineKind::Ghostty.label(), "libghostty-vt");
    }

    #[test]
    fn round_trip_default_config() {
        let value = AppConfig::default();
        let encoded = toml::to_string(&value).expect("serialize");
        let decoded: AppConfig = toml::from_str(&encoded).expect("parse");
        assert_eq!(decoded.terminal.term, "xterm-256color");
        assert_eq!(decoded.blocks.max_live_lines, 5_000);
        assert!(!decoded.blocks.show_syntax_selector);
        assert_eq!(decoded.ergonomics.history.max_entries, 1_000_000);
        assert!(decoded.git_review.enabled);
        assert!(!decoded.ai.enabled);
    }

    #[test]
    fn unsafe_limits_are_clamped() {
        let mut config = AppConfig::default();
        config.ergonomics.file_picker.max_candidates = usize::MAX;
        let config = config.validated().expect("valid");
        assert_eq!(config.ergonomics.file_picker.max_candidates, 1_000_000);
    }

    #[test]
    fn logging_defaults_are_off_with_a_bounded_ten_megabyte_ring() {
        let config = AppConfig::default();
        assert!(!config.logging.file_enabled);
        assert!(!config.logging.debug_enabled);
        assert_eq!(config.logging.level, LogLevel::Info);
        assert_eq!(config.logging.max_file_bytes, 10 * 1024 * 1024);
        assert_eq!(config.logging.max_files, 5);
        assert!(config.logging.stderr_enabled);
        assert_eq!(config.logging.ring_budget_bytes(), 50 * 1024 * 1024);
    }

    #[test]
    fn logging_rotation_limits_survive_a_hostile_config_file() {
        let mut config = AppConfig::default();
        config.logging.max_file_bytes = 1;
        config.logging.max_files = 0;
        let config = config.validated().expect("valid");
        assert_eq!(config.logging.max_file_bytes, LOGGING_MAX_FILE_BYTES_MIN);
        assert_eq!(config.logging.max_files, LOGGING_MAX_FILES_MIN);

        let mut config = AppConfig::default();
        config.logging.max_file_bytes = u64::MAX;
        config.logging.max_files = usize::MAX;
        let config = config.validated().expect("valid");
        assert_eq!(config.logging.max_file_bytes, LOGGING_MAX_FILE_BYTES_MAX);
        assert_eq!(config.logging.max_files, LOGGING_MAX_FILES_MAX);
    }

    #[test]
    fn debug_switch_wins_over_the_stored_level() {
        let mut config = AppConfig::default();
        config.logging.level = LogLevel::Warn;
        assert_eq!(config.logging.effective_level(), LogLevel::Warn);
        config.logging.debug_enabled = true;
        assert_eq!(config.logging.effective_level(), LogLevel::Debug);
        config.logging.debug_enabled = false;
        config.logging.level = LogLevel::Trace;
        assert_eq!(config.logging.effective_level(), LogLevel::Trace);
    }

    #[test]
    fn logging_section_round_trips_through_toml() {
        let mut config = AppConfig::default();
        config.logging.file_enabled = true;
        config.logging.debug_enabled = true;
        config.logging.level = LogLevel::Debug;
        let encoded = toml::to_string(&config).expect("serialize");
        assert!(encoded.contains("[logging]"), "{encoded}");
        let decoded: AppConfig = toml::from_str(&encoded).expect("parse");
        assert!(decoded.logging.file_enabled);
        assert!(decoded.logging.debug_enabled);
        assert_eq!(decoded.logging.level, LogLevel::Debug);
    }

    #[test]
    fn log_directory_is_a_child_of_the_application_data_directory() {
        let data_dir = AppConfig::data_dir().expect("data dir");
        let log_dir = AppConfig::log_dir().expect("log dir");
        assert_eq!(log_dir, data_dir.join("logs"));
    }

    #[test]
    fn named_ai_profiles_resolve_openrouter_and_keep_selectors_independent() {
        let mut config = AppConfig::default();
        config.ai.providers = vec![AiProviderProfile {
            id: "fallback".to_owned(),
            name: "OpenRouter fallback".to_owned(),
            kind: AiProviderProfileKind::OpenRouter,
            endpoint: String::new(),
            model: "example/model".to_owned(),
            require_api_key: true,
        }];
        config.ai.cactus_fallback_provider_id = Some("fallback".to_owned());
        let config = config.validated().expect("valid");
        assert!(config.ai.chat_provider_id.is_none());
        let runtime = config
            .ai
            .selected_cactus_fallback_runtime()
            .expect("fallback runtime");
        assert_eq!(runtime.provider, AiProviderKind::OpenAiCompatible);
        assert_eq!(runtime.profile_id, "fallback");
        assert_eq!(runtime.endpoint, "https://openrouter.ai/api/v1");
        assert_eq!(runtime.model, "example/model");
    }

    #[test]
    fn invalid_named_ai_selectors_are_cleared_without_legacy_fallback() {
        let mut config = AppConfig::default();
        config.ai.providers = vec![AiProviderProfile {
            id: "main".to_owned(),
            name: "Main".to_owned(),
            kind: AiProviderProfileKind::OpenAiCompatible,
            endpoint: "https://example.test/v1".to_owned(),
            model: "model".to_owned(),
            require_api_key: true,
        }];
        config.ai.chat_provider_id = Some("missing".to_owned());
        config.ai.cactus_fallback_provider_id = Some("missing".to_owned());
        config.ai.model = "legacy-model".to_owned();
        let config = config.validated().expect("valid");
        assert!(config.ai.chat_provider_id.is_none());
        assert!(config.ai.cactus_fallback_provider_id.is_none());
        assert!(config.ai.selected_chat_runtime().is_none());
        assert!(config.ai.selected_cactus_fallback_runtime().is_none());
    }

    #[test]
    fn legacy_typography_default_is_compacted_once() {
        let encoded = r"
[terminal]
font_size = 12.0
";
        let decoded: AppConfig = toml::from_str(encoded).expect("parse legacy config");
        let migrated = decoded.validated().expect("validate legacy config");
        assert!((migrated.terminal.font_size - 10.0).abs() < f32::EPSILON);

        let mut customized = migrated;
        customized.appearance.typography_customized = true;
        customized.terminal.font_size = 12.0;
        let custom_font_size = customized
            .validated()
            .expect("validate custom typography")
            .terminal
            .font_size;
        assert!((custom_font_size - 12.0).abs() < f32::EPSILON);
    }

    #[test]
    fn iteration_175_cursor_style_defaults_to_block_and_keeps_explicit_choice() {
        let default = AppConfig::default().validated().expect("default config");
        assert_eq!(default.terminal.cursor_style, CursorStyle::Block);
        assert!(!default.terminal.cursor_style_explicit);

        // A config saved before the explicitness marker follows the new Block default even when
        // it still carries the old beam value.
        let mut legacy = AppConfig::default();
        legacy.terminal.cursor_style = CursorStyle::Beam;
        let migrated = legacy.validated().expect("migrated config");
        assert_eq!(migrated.terminal.cursor_style, CursorStyle::Block);

        let mut explicit = AppConfig::default();
        explicit.terminal.cursor_style = CursorStyle::Beam;
        explicit.terminal.cursor_style_explicit = true;
        let kept = explicit.validated().expect("explicit config");
        assert_eq!(kept.terminal.cursor_style, CursorStyle::Beam);
    }

    #[test]
    fn iteration_113_prefers_hack_until_terminal_font_is_customized() {
        let default = AppConfig::default().validated().expect("default config");
        assert_eq!(default.terminal.resolved_font_family(), "Hack");
        assert!(!default.terminal.font_family_customized);

        let mut customized = AppConfig::default();
        customized.terminal.font_family = "PT Mono".to_owned();
        customized.terminal.font_family_customized = true;
        let customized = customized.validated().expect("custom font config");
        assert_eq!(customized.terminal.resolved_font_family(), "PT Mono");
        assert!(customized.terminal.font_family_customized);
    }

    #[test]
    fn iteration_113_zoom_scales_terminal_and_application_typography_coherently() {
        let mut config = AppConfig::default();
        config.terminal.font_size = 10.0;
        config.appearance.ui_font_size = 11.0;
        config.appearance.zoom = 1.25;
        assert!((config.effective_terminal_font_size() - 12.5).abs() < f32::EPSILON);
        assert!((config.effective_ui_font_size() - 13.75).abs() < f32::EPSILON);
    }

    #[test]
    fn iteration_116_line_height_step_snaps_to_grid() {
        assert!((step_terminal_line_height(1.17, 1) - 1.20).abs() < 0.001);
        assert!((step_terminal_line_height(1.17, -1) - 1.15).abs() < 0.001);
        assert!((step_terminal_line_height(1.20, 1) - 1.25).abs() < 0.001);
        assert_eq!(normalize_terminal_line_height(f32::NAN), None);
        assert_eq!(normalize_terminal_line_height(9.0), Some(2.50));
        assert_eq!(parse_terminal_line_height("1,33"), Some(1.33));
        assert_eq!(parse_terminal_line_height(" NaN "), None);
        assert_eq!(parse_terminal_line_height("not-a-number"), None);
    }

    #[test]
    fn iteration_113_line_height_and_zoom_are_bounded_by_validation() {
        let mut config = AppConfig::default();
        config.terminal.line_height = 99.0;
        config.appearance.zoom = 99.0;
        let config = config.validated().expect("bounded config");
        assert!((config.terminal.line_height - 2.5).abs() < f32::EPSILON);
        assert!((config.appearance.zoom - 3.0).abs() < f32::EPSILON);
    }

    #[test]
    fn iteration_113_update_channel_validation_does_not_invent_an_endpoint() {
        let config = AppConfig::default()
            .validated()
            .expect("default update config");
        assert_eq!(config.updates.channel, "stable");
        assert_eq!(config.updates.policy, UpdatePolicy::Manual);
        assert!(config.updates.manifest_url.is_empty());

        let mut invalid = AppConfig::default();
        invalid.updates.channel = "unknown".to_owned();
        assert!(matches!(
            invalid.validated(),
            Err(ConfigError::Validation(_))
        ));
    }

    #[test]
    fn iteration_24_running_surface_setting_is_migrated() {
        let encoded = r"
[terminal]
keep_command_bar_for_short_commands = false
";
        let decoded: AppConfig = toml::from_str(encoded).expect("parse legacy config");
        let migrated = decoded.validated().expect("validate legacy config");
        assert_eq!(
            migrated.terminal.running_command_presentation,
            RunningCommandPresentation::WarpLike
        );
        assert!(
            migrated
                .terminal
                .keep_command_bar_for_short_commands
                .is_none()
        );
        let saved = toml::to_string(&migrated).expect("serialize migrated config");
        assert!(!saved.contains("keep_command_bar_for_short_commands"));
        assert!(saved.contains("running_command_presentation = \"warp_like\""));
    }

    #[test]
    fn scrollback_budget_uses_real_cell_cost_not_a_flat_256_bytes() {
        let config = TerminalConfig::default();
        // 10 000 lines at 268 columns with a doubled capacity is 10 000 × 536 × 24 ≈ 128 MiB,
        // so the 64 MiB budget must select fewer rows instead of pretending 10 000 fits.
        let rows = config.effective_scrollback_lines(268 * 2);
        assert!(rows < 10_000, "unexpected rows: {rows}");
        let bytes = rows * (268 * 2 * TERMINAL_CELL_BYTES + TERMINAL_ROW_OVERHEAD_BYTES);
        assert!(
            bytes <= config.scrollback_budget_bytes(),
            "budget exceeded: {bytes} > {}",
            config.scrollback_budget_bytes()
        );
        // The old 256-byte formula would have admitted the full 100k line setting at any width.
        assert_eq!(config.effective_scrollback_lines(53 * 2), 10_000);
    }

    #[test]
    fn iteration_143_scrollback_and_block_limits_are_hard_capped() {
        let mut config = AppConfig::default();
        config.terminal.scrollback_lines = 2_000_000;
        config.terminal.scrollback_max_estimated_mib = 4_096;
        config.blocks.max_live_lines = 1_000_000;
        config.blocks.max_retained_blocks = 1_000_000;
        config.blocks.max_total_output_bytes = usize::MAX;
        let config = config.validated().expect("bounded config");
        assert_eq!(
            config.terminal.scrollback_lines,
            TERMINAL_SCROLLBACK_LINES_MAX
        );
        assert_eq!(
            config.terminal.scrollback_max_estimated_mib,
            TERMINAL_SCROLLBACK_MAX_ESTIMATED_MIB_MAX
        );
        assert_eq!(config.blocks.max_live_lines, 100_000);
        assert_eq!(config.blocks.max_retained_blocks, 10_000);
        assert_eq!(config.blocks.max_total_output_bytes, 512 * 1024 * 1024);
    }

    #[test]
    fn iteration_143_defaults_fit_the_memory_budget() {
        let config = AppConfig::default().validated().expect("default config");
        assert_eq!(config.terminal.scrollback_lines, 10_000);
        assert_eq!(config.terminal.scrollback_max_estimated_mib, 64);
        assert_eq!(config.blocks.max_live_lines, 5_000);
        assert_eq!(config.blocks.max_retained_blocks, 500);
        assert_eq!(config.blocks.max_total_output_bytes, 128 * 1024 * 1024);
    }

    #[test]
    fn iteration_154_defaults_use_merino_and_smooth_scrolling() {
        let config = AppConfig::default();
        assert!(config.appearance.theme.is_empty());
        assert_eq!(config.appearance.appearance_mode, AppearanceMode::Dark);
        assert_eq!(config.appearance.dark_theme, "merino-dark");
        assert_eq!(config.appearance.light_theme, "merino-light");
        assert_eq!(config.terminal.scroll_mode, ScrollMode::Smooth);
        assert!(!config.appearance.sync_with_os);
        assert!(!config.appearance.vertical_tabs);
        assert!((config.appearance.vertical_tabs_width - 200.0).abs() < f32::EPSILON);
        assert!(!config.appearance.tab_show_shell);
        assert!(!config.appearance.tab_running_spinner);
        assert!(!config.skills.enabled);
        assert_eq!(
            crate::theme::ThemeId::from_name("nexus-eva-dim"),
            crate::theme::ThemeId::Legacy
        );
    }

    #[test]
    fn iteration_154_legacy_theme_migrates_into_the_matching_slot() {
        let mut config = AppConfig::default();
        config.appearance.theme = "horizon".to_owned();
        let config = config.validated().expect("legacy horizon config");
        assert_eq!(config.appearance.dark_theme, "horizon");
        assert_eq!(config.appearance.appearance_mode, AppearanceMode::Dark);
        assert!(config.appearance.theme.is_empty());
        assert!(!config.appearance.sync_with_os);

        let mut config = AppConfig::default();
        config.appearance.theme = "horizon-bright".to_owned();
        config.appearance.sync_with_os = true;
        let config = config.validated().expect("legacy bright config");
        assert_eq!(config.appearance.light_theme, "horizon-bright");
        assert_eq!(config.appearance.appearance_mode, AppearanceMode::System);
    }

    #[test]
    fn iteration_154_unknown_legacy_theme_keeps_the_legacy_palette() {
        let mut config = AppConfig::default();
        config.appearance.theme = "some-removed-theme".to_owned();
        let config = config.validated().expect("unknown legacy theme config");
        assert_eq!(config.appearance.dark_theme, "nexus-eva-dim");
        assert_eq!(config.appearance.appearance_mode, AppearanceMode::Dark);
    }

    #[test]
    fn iteration_154_theme_keys_resolve_for_system_light_and_dark() {
        let mut config = AppConfig::default();
        config.appearance.dark_theme = "porcelain-morning".to_owned();
        config.appearance.light_theme = "buttercream-diner".to_owned();
        config.appearance.appearance_mode = AppearanceMode::System;
        assert_eq!(
            config.appearance.resolved_theme_key(true),
            "porcelain-morning"
        );
        assert_eq!(
            config.appearance.resolved_theme_key(false),
            "buttercream-diner"
        );
        config.appearance.appearance_mode = AppearanceMode::Light;
        assert_eq!(
            config.appearance.resolved_theme_key(true),
            "buttercream-diner"
        );
    }

    #[test]
    fn iteration_148_existing_theme_value_deserializes_as_legacy() {
        let config: AppearanceConfig =
            serde_json::from_str(r#"{"theme":"nexus-eva-dim"}"#).expect("legacy config");
        assert_eq!(config.theme, "nexus-eva-dim");
        assert_eq!(
            crate::theme::ThemeId::from_name(&config.theme),
            crate::theme::ThemeId::Legacy
        );
    }
}
