mod actions;
pub mod build_info;
mod desktop_notifications;
mod diagnostics;
mod font_fallback_map;
mod font_support;
mod heartbeat;
mod keymap;
mod launch;
mod motion;
mod native_window;
mod pane;
mod semantic_output;
mod services;
mod split_tree;
mod terminal_batch;
mod terminal_keys;
mod terminal_mouse;
mod theme;
// With the `side-panel` feature off the product build has no side panel surface. A large amount
// of SSH/project-workspace UI state remains in this module because the same data drives the Hosts
// page, restore and the SSH auth sheet; allow the now-unreachable side-panel-only items so the
// default build stays warning-clean.
#[cfg_attr(not(feature = "side-panel"), allow(dead_code, unused_imports))]
mod workspace;

pub use actions::{COMMANDS, CommandSpec, OpenSettings, command_for, dispatch_named_action, init};
pub use font_support::{
    TerminalFallbackFontFamilies, TerminalGlyphPresentation, font_family_available,
    normalized_font_family_names, resolve_runtime_terminal_font_family,
    resolve_terminal_fallback_font_families, terminal_font_family_name_is_usable,
    terminal_glyph_presentation, terminal_text_presentation_candidate,
};
pub use heartbeat::{note_ui_frame, spawn_ui_stall_watchdog};
pub use launch::LaunchRequest;
pub use pane::{PaneView, RestoredSessionContext};
pub use services::AppServices;
pub use theme::apply_component_theme;
pub use workspace::{WorkspaceView, focus_notification_target};
