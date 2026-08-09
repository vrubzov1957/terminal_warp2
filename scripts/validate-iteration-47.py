#!/usr/bin/env python3
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def require(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


io = read("crates/nexus-session/src/io.rs")
session = read("crates/nexus-session/src/session.rs")
pane = read("crates/nexus-ui/src/pane.rs")
workspace = read("crates/nexus-ui/src/workspace.rs")
theme = read("crates/nexus-ui/src/theme.rs")
transcript = read("crates/nexus-terminal/src/transcript.rs")
changelog = read("CHANGELOG.md")

# The hidden terminal mirror keeps byte-for-byte state but is no longer allowed to wake GPUI
# once for every PTY chunk while semantic blocks own the visible surface.
for token in [
    "PASSIVE_COALESCE_WINDOW",
    "PASSIVE_COALESCE_LIMIT",
    "new_with_activity",
    "render_active.load(Ordering::Acquire)",
    "recv_timeout",
    "passive_reader_coalesces_queued_chunks_without_dropping_bytes",
    "active_reader_delivers_first_chunk_without_coalescing",
]:
    require(token in io, f"terminal mirror coalescing contract missing: {token}")
for token in [
    "pub terminal_render_active: Arc<AtomicBool>",
    "Arc::new(AtomicBool::new(false))",
    "ChannelReader::new_with_activity",
]:
    require(token in session, f"session activity gate missing: {token}")
for token in [
    "terminal_render_active: Option<Arc<AtomicBool>>",
    "render_active.store(capture_visible, Ordering::Release)",
    "if !active",
    "render_active.store(false, Ordering::Release)",
]:
    require(token in pane, f"pane terminal-mirror activity routing missing: {token}")

# PTY and block wrapping use the same exact column count and the actual 20 px per-side content inset.
wrap_start = pane.index("fn terminal_wrap_columns(")
wrap_end = pane.index("fn render_block(", wrap_start)
wrap = pane[wrap_start:wrap_end]
require("usize::from(dimensions.cols)" in wrap, "block wrapping no longer follows PTY columns")
require("saturating_sub(4)" not in wrap, "block wrapping still invents a four-column deficit")
require("let horizontal_inset = px(40.0);" in pane,
        "PTY width is not aligned to the virtual block's 20 px per-side inset")
require("exact_terminal_width_does_not_create_a_phantom_wrap_row" in pane,
        "exact-width wrap regression test is absent")

# Ordinary blocks are one background-continuous, vertically adjacent surface with internal padding.
header_start = pane.index("fn render_timeline_virtual_block_header(")
output_start = pane.index("fn render_timeline_virtual_output_line(", header_start)
footer_start = pane.index("fn render_timeline_virtual_block_footer(", output_start)
transcript_start = pane.index("fn render_timeline_virtual_transcript_line(", footer_start)
header = pane[header_start:output_start]
footer = pane[footer_start:transcript_start]
require(".mt_2()" not in header, "virtual blocks still add an inter-block top gap")
require(".mb_2()" not in footer, "virtual block footer still adds an inter-block bottom gap")
require(".bg(virtual_block_surface_color(record, state))" in footer,
        "empty footer no longer supplies bottom padding on the same block surface")
normal_surface = pane[pane.index("fn virtual_block_surface_color("):
                      pane.index("fn virtual_block_status_color(")]
require("Palette::background()" in normal_surface,
        "ordinary virtual blocks still differ from the session background")

# Completed full output is authoritative; transient metadata does not create a yellow phantom line.
require("fn virtual_output_total_lines" in pane, "completed-output total normalizer is absent")
require("materialized_end.saturating_add(1)" in pane,
        "completed output does not narrowly normalize the one-line cursor race")
require("newer lines are outside the retained transcript" not in pane,
        "false newer-line warning remains in the footer")
require("completed_virtual_output_uses_materialized_extent_as_authoritative_total" in pane,
        "completed-output off-by-one regression test is absent")

# Long setting descriptions shrink and wrap; controls retain a visible fixed footprint.
toggle_start = workspace.index("fn toggle_row(")
toggle_end = workspace.index("fn setting_value_row(", toggle_start)
toggle = workspace[toggle_start:toggle_end]
for token in [".w_full()", ".min_w_0()", ".flex_1()", ".pr_3()", ".flex_shrink_0()"]:
    require(token in toggle, f"responsive settings toggle row missing: {token}")
for function in ["fn setting_choice_row(", "fn setting_stepper_row(", "fn setting_value_row("]:
    start = workspace.index(function)
    next_start = workspace.find("\nfn ", start + len(function))
    section = workspace[start: next_start if next_start >= 0 else len(workspace)]
    require(".min_w_0()" in section and ".flex_shrink_0()" in section,
            f"responsive settings row contract missing in {function}")

# Tab output/running dots are removed; lifecycle remains represented by the left status dot.
require("unread_output" not in pane and "unread_output" not in workspace,
        "tab unread-output state or rendering remains")
require('.when(running, |this| this.child("◌"))' not in workspace,
        "running-circle tab marker remains")

# Git/CWD chips use low-opacity borders/text instead of saturated outlines.
for token in [
    "rgba_opacity_local(Palette::pastel_teal(), 0.18)",
    "rgba_opacity_local(color, 0.18)",
    "rgba_opacity_local(Palette::accent(), 0.24)",
    "rgba_opacity_local(Palette::surface_muted(), 0.45)",
]:
    require(token in pane, f"subdued chip styling missing: {token}")

# Terminal grid and semantic transcript share the Warp-reference base palette.
transcript_literal_view = transcript.replace("_", "")

require("Palette::terminal_foreground()" in pane,
        "unstyled semantic output does not use the terminal default foreground")
for token in [
    "pub const TERMINAL_FOREGROUND_HEX: u32 = 0x9fa3a7",
    ".background(0x2a, 0x3b, 0x4d)",
    ".green(0x5e, 0xe5, 0x61)",
    ".bright_green(0x5e, 0xe5, 0x61)",
    ".bright_cyan(0x17, 0xe1, 0xdc)",
]:
    require(token in theme, f"Warp-like terminal palette marker missing: {token}")
for token in ["0x7bad9b", "0x5ee561", "0x17e1dc", "0x9fa3a7"]:
    require(token.removeprefix("0x") in transcript_literal_view, f"semantic transcript palette marker missing: {token}")
require("standard_ansi_colors_match_the_warp_like_terminal_palette" in transcript,
        "terminal/transcript palette synchronization test is absent")

require("## 0.3.47" in changelog, "iteration-47 changelog entry is missing")
require((ROOT / "docs/ITERATION_47_TERMINAL_MIRROR_RENDER_BUDGET_GEOMETRY_2026-08-04.md").is_file(),
        "iteration-47 architecture document is missing")

print("Iteration 47 static validation passed")
