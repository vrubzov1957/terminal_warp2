#!/usr/bin/env python3
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def require(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


projection = read("crates/nexus-terminal/src/projection.rs")
transcript = read("crates/nexus-terminal/src/transcript.rs")
session_domain = read("crates/nexus-domain/src/session.rs")
config = read("crates/nexus-domain/src/config.rs")
session = read("crates/nexus-session/src/session.rs")
pane = read("crates/nexus-ui/src/pane.rs")
workspace = read("crates/nexus-ui/src/workspace.rs")
actions = read("crates/nexus-ui/src/actions.rs")
semantic = read("crates/nexus-ui/src/semantic_output.rs")
example = read("config/nexus.example.toml")

# Compiler and test corrections supplied by the target-macOS build.
require("BlockStatus, CommandSource" in projection, "CommandSource import regression remains")
require("block_syntax_modes: HashMap::new()" in pane,
        "PaneView does not initialize per-block syntax state")
require("Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize" in session_domain,
        "TerminalDimensions is not cheaply comparable/copyable")
require("Notification detail copied" in workspace and "this.push_notification(" in workspace,
        "notification copy still writes a non-existent WorkspaceView status field")
require("IntegrationTrust::ThirdPartyOsc133" in projection,
        "advisory OSC 133 trust regression expectation is absent")
require("WaitingForPrompt => \"Waiting for prompt\"" in pane,
        "bootstrap phase label/test mismatch remains")

# The critical large-output fix: retain the bounded transcript without rebuilding its
# complete styled history for every publication. Iteration 45 supersedes the 256-line
# live tail with ordered incremental slices, while retaining the iteration-44 fallback.
for token in ["styled_tail_lines", "styled_lines_from", "line_count"]:
    require(token in transcript, f"bounded transcript materialization missing: {token}")
incremental_projection = (
    "snapshot_output_cursor" in projection
    and "flush_snapshot_output_from" in projection
    and "styled_lines_from_absolute" in transcript
    and "flume::unbounded()" in session
)
legacy_tail_projection = (
    "flush_snapshot_output(MAX_SNAPSHOT_LINES_PER_BLOCK)" in projection
    and "MAX_SNAPSHOT_OUTPUT_LINES: usize = 8_000" in projection
    and "MAX_SNAPSHOT_LINES_PER_BLOCK: usize = 256" in projection
)
require(incremental_projection or legacy_tail_projection,
        "live projection snapshots still materialize complete transcripts")
require("active_transcript.line_count()" in projection,
        "snapshot cadence no longer observes the real retained output size")
for token in ["Duration::from_millis(64)", "Duration::from_millis(125)", "Duration::from_millis(250)"]:
    require(token in session, f"large-output publication cadence missing: {token}")
require("raw: vec![0_u8; READ_CHUNK]" in semantic,
        "IP semantic reader still allocates a fresh 32 KiB input buffer per read")

# Rendering uses terminal-column hard wrapping. Iteration 45 replaces the bounded
# materialized tail with a GPUI variable-height list while preserving a diagnostic legacy path.
for token in ["terminal_hard_wrap_ranges", "styled_line_slice"]:
    require(token in pane, f"render-bound/wrapping primitive missing: {token}")
virtual_timeline = all(token in pane for token in [
    "TimelineVirtualModel", "ListState", "render_timeline_virtual_item",
    "NEXUS_LEGACY_TIMELINE",
])
legacy_materialization = (
    "effective_materialized_block_limit" in pane
    and "effective_materialized_line_limit" in pane
    and "configured.min(adaptive)" in pane
    and "self.composer_focused" in pane
)
require(virtual_timeline or legacy_materialization,
        "timeline output is neither virtualized nor bounded")
require("wrappable_text_chunks" not in pane and "extend_wrap_breaks" not in pane,
        "obsolete word/flex wrapping remains")
require("workspace-search-preview-hunk" in pane and ".w_full()" in pane and ".min_w_0()" in pane,
        "Search Review preview rows do not reserve full available width")
require("workspace_search_wraps_every_long_context_line" in pane,
        "Search Review hard-wrap regression test is absent")

# Compact typography, migration, live controls and shortcuts.
require("font_size: 10.0" in config and "ui_font_size: 10.5" in config,
        "compact typography defaults are absent")
require("typography_customized" in config and "legacy_typography_default_is_compacted_once" in config,
        "existing 12px configs are not migrated safely")
for token in ["MONOSPACE_FONT_CHOICES", "UI_FONT_CHOICES", "setting_stepper_row",
              "Terminal font size", "Interface font size"]:
    require(token in workspace, f"typography settings are incomplete: {token}")
for token in ["IncreaseTextSize", "DecreaseTextSize", "ResetTextSize", 'KeyBinding::new("ctrl-="',
              'KeyBinding::new("ctrl--"', 'KeyBinding::new("ctrl-0"']:
    require(token in actions, f"text zoom action/binding missing: {token}")
require("pane.apply_config(value.clone(), window, cx)" in workspace,
        "font changes are not applied to already-open panes")
require("font_size = 10.0" in example and "ui_font_size = 10.5" in example,
        "example typography configuration is stale")

# Notifications use a native drawn icon and quiet accent unread marker.
require("notification_bell_icon" in workspace,
        "native notification bell icon is absent")
require('child("🔔")' not in workspace,
        "emoji notification bell remains")
require(".size(px(6.0))" in workspace and ".bg(Palette::accent())" in workspace,
        "accent unread indicator is absent")

require((ROOT / "docs/ITERATION_44_RENDER_VIRTUALIZATION_TYPOGRAPHY_SEARCH_REVIEW_2026-08-03.md").is_file(),
        "iteration-44 architecture document is missing")

print("Iteration 44 static validation passed")
