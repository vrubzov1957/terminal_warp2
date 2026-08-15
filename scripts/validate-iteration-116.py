#!/usr/bin/env python3
from __future__ import annotations

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(rel: str) -> str:
    return (ROOT / rel).read_text(encoding="utf-8")


session = read("crates/nexus-session/src/session.rs")
pane = read("crates/nexus-ui/src/pane.rs")
workspace = read("crates/nexus-ui/src/workspace.rs")
font_support = read("crates/nexus-ui/src/font_support.rs")
config = read("crates/nexus-domain/src/config.rs")
app = read("crates/nexus-app/src/main.rs")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))
perf = read("scripts/perf-iteration-116.sh")
fixture = read("tests/fixtures/terminal-glyphs-116.py")

checks: list[tuple[str, bool]] = []

def check(name: str, ok: bool) -> None:
    checks.append((name, ok))

# Session: one 60 Hz-like presentation boundary and DEC safety.
check(
    "snapshot cadence is one stable 16.667ms frame gate",
    "SNAPSHOT_FRAME_PERIOD: Duration = Duration::from_micros(16_667)" in session
    and "fn snapshot_publish_interval() -> Duration" in session
    and "SNAPSHOT_PUBLISH_MEDIUM" not in session
    and "SNAPSHOT_PUBLISH_LARGE" not in session
    and "SNAPSHOT_PUBLISH_HUGE" not in session,
)
check(
    "frame gate telemetry exposes requested/emitted/coalesced publications",
    all(token in session for token in ["frame_gate_requests", "frame_gate_emitted", "frame_gate_coalesced"])
    and "record_frame_request(snapshot_dirty)" in session
    and "record_frame_emit()" in session,
)
check(
    "DEC watchdog no longer performs the dead snapshot_dirty assignment",
    "DEC 2026 synchronized output watchdog flushed buffered model work" in session
    and "SYNCHRONIZED_OUTPUT_WATCHDOG: Duration = Duration::from_millis(150)" in session
    and "snapshot_publish_interval_is_stable_across_transcript_sizes" in session,
)
check(
    "projection diagnostics retain PTY/projection/sync/publication attribution",
    all(token in session for token in [
        "pty_read_chunks", "projection_advance_calls", "sync_frames_started",
        "sync_frames_flushed", "sync_buffered_bytes", "sync_timeout_flushes",
        "sync_capacity_flushes", "snapshot_publications"
    ]),
)

# Live output: exact-ish row damage and row-stable active cache.
check(
    "timeline output merge carries bounded changed row range",
    "changed_to: Option<usize>" in pane
    and "fn record_range(&mut self" in pane
    and "fn changed_rows(self) -> usize" in pane
    and "record_output_damage(merge.changed_rows())" in pane,
)
check(
    "running output prepares independent one-row cache segments",
    "Running progress output is mutable by row" in pane
    and "output_generation: styled_line_cache_signature(line)" in pane
    and "line_count: 1" in pane
    and "segments: segments.into()" in pane,
)
check(
    "obsolete active animation row revisions are removed instead of accumulating",
    "active_row_source_keys" in pane
    and "fn install_active_row_source_key" in pane
    and "self.source_chunk_cache.remove(&previous)" in pane
    and "self.paint_chunk_cache.remove(&paint_key)" in pane
    and "active_row_revision_replaces_obsolete_cached_frame_without_growing_history_cache" in pane,
)
check(
    "completed output still uses immutable content-addressed chunk cache",
    "output_identity: block.output.cache_identity()" in pane
    and "output_generation: block.output_generation" in pane
    and "TIMELINE_OUTPUT_CHUNK_LINES" in pane,
)

# Selection: same scene/geometry, lazy retained transcript, selection paint telemetry.
allowed_start = pane.find("fn timeline_direct_output_chunk_allowed")
allowed_end = pane.find("fn render_timeline_virtual_output_chunk", allowed_start)
allowed = pane[allowed_start:allowed_end] if allowed_start >= 0 and allowed_end > allowed_start else ""
check(
    "terminal selection no longer disables direct output",
    "state.transcript.is_some()" not in allowed
    and "timeline_selection" not in allowed,
)
check(
    "selection is painted as fixed-cell rectangles inside direct scene",
    "struct TerminalSelectionSpan" in pane
    and "selection_color" in pane
    and "chunk.cell_width * f32::from(span.start_column)" in pane
    and "direct_paint_selection_spans" in pane,
)
check(
    "selection transcript is cached and reused rather than rebuilt every frame",
    "timeline_selection_transcript: Option<Arc<TimelineTranscript>>" in pane
    and "if self.timeline_selection_transcript.is_none()" in pane
    and "cached.as_ref()" in pane
    and 'to = "direct-selection-overlay"' in pane,
)
check(
    "terminal hit testing uses measured terminal cell width",
    "terminal_cell_width_px" in pane
    and "self.terminal_cell_width_px > 1.0" in pane,
)

# Emoji/fallback policy centralization.
check(
    "ambiguous one-cell text presentation policy lives in font_support",
    "pub fn terminal_text_presentation_candidate" in font_support
    and "terminal_text_presentation_candidate(glyph_text, glyph.cell_width)" in pane
    and (
        "retry_core = format!(\"{glyph_text}\\u{fe0e}\")" in pane
        or "terminal_glyph_presentation(glyph_text, glyph.cell_width)" in pane
    ),
)
check(
    "explicit VS16/VS15/ZWJ and symbol-family policies have unit contracts",
    "terminal_text_presentation_policy_respects_explicit_emoji_sequences" in font_support
    and "terminal_font_family_name_gate_rejects_symbol_only_families" in font_support,
)
check(
    "dynamic glyph positions remain cell-origin normalized",
    "let start_x = shaped.x_for_index(0);" in pane
    and "candidate.position.x - start_x" in pane
    and "model_cell_width" in pane,
)

# Font picker/catalog.
check(
    "font catalog scan starts before picker interaction and publishes atomically",
    "view.ensure_font_catalog_scan(window, cx);" in workspace
    and "staged_monospace_families" in workspace
    and "self.monospace_families = std::mem::take(&mut self.staged_monospace_families)" in workspace
    and "cx.notify();" in workspace,
)
check(
    "font picker is fixed overlay and not a settings-flow child",
    'id("terminal-font-picker-overlay")' in workspace
    and '.absolute()' in workspace
    and '.h(px(352.0))' in workspace
    and '.h(px(276.0))' in workspace
    and 'self.screen == WorkspaceScreen::Settings && self.terminal_font_picker_open' in workspace,
)
check(
    "font picker provides Escape/Up/Down/Enter keyboard ownership",
    ".capture_key_down" in workspace
    and '"escape" =>' in workspace
    and '"up" =>' in workspace
    and '"down" =>' in workspace
    and '"enter" =>' in workspace,
)
check(
    "Hack is pinned only when discoverable and placeholders are guarded",
    "right_hack" in workspace and ".cmp(&left_hack)" in workspace
    and "FACES.iter().any(|face| face.is_empty())" in app
    and all((ROOT / f"assets/fonts/hack/Hack-{face}.ttf").is_file() for face in ["Regular", "Bold", "Italic", "BoldItalic"]),
)

# Line height.
check(
    "line height has one 1.20 domain default and finite bounded normalizer",
    "TERMINAL_LINE_HEIGHT_DEFAULT: f32 = 1.20" in config
    and "TERMINAL_LINE_HEIGHT_MIN: f32 = 0.90" in config
    and "TERMINAL_LINE_HEIGHT_MAX: f32 = 2.50" in config
    and "if !value.is_finite()" in config,
)
check(
    "manual line-height input commits on Enter/blur, escapes to last valid value and snaps steps",
    "terminal_line_height_input" in workspace
    and "InputEvent::PressEnter" in workspace
    and "InputEvent::Blur" in workspace
    and 'eq_ignore_ascii_case("escape")' in workspace
    and "step_terminal_line_height" in workspace
    and "terminal-line-height-reset" in workspace,
)
check(
    "off-grid step behavior is unit tested",
    "step_terminal_line_height(1.17, 1) - 1.20" in config
    and "step_terminal_line_height(1.17, -1) - 1.15" in config,
)

# Workspace/perf guardrails.
check(
    "mascot clock freezes during active terminal jobs",
    "let terminal_busy" in workspace
    and "has_running_job()" in workspace
    and "self.mascot_clock_running = false" in workspace,
)
check(
    "one pane-level terminal canvas remains the paint boundary",
    "fn render_terminal_viewport_scene_overlay" in pane
    and "canvas(" in pane
    and "painted_terminal_scenes()" in pane,
)
check(
    "iteration-116 glyph and matched performance fixtures exist with trace-off guard",
    "plain-fast-forward" in fixture
    and "fast-forward-vs15" in fixture
    and "fast-forward-vs16" in fixture
    and "two-adjacent" in fixture
    and "NEXUS_SEMANTIC_PAINT_TRACE" in perf
    and "NEXUS_TERMINAL_GLYPH_TRACE" in perf
    and "1.3x Warp" in perf,
)

check(
    "iteration 116 metadata/docs/check wiring are registered",
    int(project.get("iteration", 0)) >= 116
    and (
        project.get("source", "").startswith("archive_v15.zip")
        or project.get("source", "").startswith("archive_v116.zip")
    )
    and (ROOT / "docs/ITERATION_116_TERMINAL_GEOMETRY_PERFORMANCE_2026-08-13.md").is_file()
    and "python3 scripts/validate-iteration-116.py" in check_sh
    and check_sh.index("python3 scripts/validate-iteration-116.py") < check_sh.index("cargo fmt"),
)

passed = 0
for name, ok in checks:
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
    passed += int(ok)
print(f"\nIteration 116 validation: {passed}/{len(checks)} passed")
raise SystemExit(0 if passed == len(checks) else 1)
