#!/usr/bin/env python3
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def text(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def require(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


pane = text("crates/nexus-ui/src/pane.rs")
workspace = text("crates/nexus-ui/src/workspace.rs")
check_sh = text("scripts/check.sh")
project = json.loads(text(".llm/project.json"))

sync_start = pane.index("fn sync_pty_dimensions(")
sync_end = pane.index("fn attach_session_io(", sync_start)
sync = pane[sync_start:sync_end]
callback_start = pane.index(".with_resize_callback(move |cols, rows|")
callback_end = pane.index(".with_key_handler", callback_start)
callback = pane[callback_start:callback_end]
capture_start = pane.index("fn render_capture(")
capture_end = pane.index("fn render_forced_classic_capture", capture_start)
capture = pane[capture_start:capture_end]

# One shared record follows PTY winsize changes made by either geometry owner.
for token in [
    "pty_dimensions_state: Arc<Mutex<Option<TerminalDimensions>>>",
    "Arc::new(Mutex::new(None))",
    "let terminal_dimensions_state = self.pty_dimensions_state.clone();",
    "*terminal_dimensions_state.lock() = Some(dimensions);",
]:
    require(token in pane, f"shared PTY geometry tracker missing: {token}")

# Capture remains the sole PTY geometry owner while visible, but PaneView imports the
# last callback-issued size first so capture -> block mode cannot skip the return resize.
require(
    sync.index("if let Some(dimensions) = *self.pty_dimensions_state.lock()")
    < sync.index("if capture_visible")
    < sync.index("self.timeline_list.viewport_bounds().size"),
    "capture/block PTY ownership ordering regressed",
)
require("tracked_pty_dimensions != Some(dimensions)" in sync,
        "block-mode resize still compares only against stale pane-local geometry")
require("*self.pty_dimensions_state.lock() = Some(dimensions);" in sync,
        "block-mode PTY resize does not update the shared winsize tracker")

# Hidden TerminalView must mirror block-mode rows/cols. gpui-terminal's canvas callback
# is conditional on its internal grid changing, so a stale hidden grid can suppress the
# resize needed when Vim/tmux takes over the alternate screen.
for token in [
    "fn terminal_grid_needs_sync(",
    "terminal.read(cx).dimensions()",
    "terminal_grid_needs_sync(terminal_cols, terminal_rows, dimensions)",
    "terminal.resize(usize::from(dimensions.cols), usize::from(dimensions.rows));",
    "hidden_terminal_grid_tracks_block_pty_before_capture_handoff",
]:
    require(token in pane, f"hidden TerminalView handoff contract missing: {token}")
require("terminal_resize.resize(dimensions);" in callback,
        "visible TerminalView no longer owns capture PTY resize")

# Do not regress measured block geometry or add a competing capture estimate.
for token in [
    "self.timeline_list.viewport_bounds().size",
    "let horizontal_inset = px(40.0);",
    "single_line_text_width(",
    "TerminalView owns the geometry for real grid/capture surfaces",
]:
    require(token in sync, f"existing block/capture geometry invariant missing: {token}")
require(".min_w_0()" in capture and ".w_full()" in capture and ".flex_1()" in capture,
        "capture flex surface is not width-safe")

# The supplied current screenshot has the persistent side panel open. Preserve that state, but do
# not occlude a true alternate-screen app; the panel must reappear after the TUI exits.
for token in [
    "pub fn alternate_screen_capture_active(&self) -> bool",
    "InteractionMode::AlternateScreenCapture",
]:
    require(token in pane, f"alternate-screen chrome contract missing: {token}")
for token in [
    "pane.read(cx).alternate_screen_capture_active()",
    "side_panel_visible_for_terminal_surface(",
    "alternate_screen_temporarily_suppresses_side_panel_without_changing_normal_modes",
]:
    require(token in workspace, f"alternate-screen side-panel suppression missing: {token}")

require(project.get("iteration", 0) >= 108, "project metadata predates iteration 108")
require("validate-iteration-108.py" in check_sh, "check pipeline does not include iteration 108")
require(
    (ROOT / "docs/ITERATION_108_FULLSCREEN_CAPTURE_PTY_GEOMETRY_2026-08-12.md").is_file(),
    "iteration-108 architecture note is missing",
)

print("Iteration 108 static validation passed")
