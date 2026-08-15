#!/usr/bin/env python3
from __future__ import annotations

import hashlib
import json
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(rel: str) -> str:
    return (ROOT / rel).read_text(encoding="utf-8")


session = read("crates/nexus-session/src/session.rs")
pane = read("crates/nexus-ui/src/pane.rs")
font_support = read("crates/nexus-ui/src/font_support.rs")
lib_rs = read("crates/nexus-ui/src/lib.rs")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))
manifest = tomllib.loads(read("assets/fonts/hack/manifest.toml"))
fixture = read("tests/fixtures/terminal-burst-atomicity-117.py")
perf = read("scripts/perf-iteration-117.sh")

checks: list[tuple[str, bool]] = []


def check(name: str, ok: bool) -> None:
    checks.append((name, ok))


# Producer/projection atomicity.
check(
    "PTY reader and projection burst are bounded",
    "const PTY_CHUNK_SIZE: usize = 64 * 1024" in session
    and "const PROJECTION_BURST_MAX_BYTES: usize = 256 * 1024" in session
    and "const PROJECTION_BURST_MAX_CHUNKS: usize = 32" in session
    and "const PROJECTION_PRESENTATION_SETTLE: Duration = Duration::from_millis(2)" in session
    and "const PROJECTION_PRESENTATION_MAX_DEFER: Duration = Duration::from_millis(17)" in session,
)
check(
    "queued PTY reads are coalesced before DEC framer/projection",
    "fn coalesce_projection_read(" in session
    and "bytes_rx.try_recv()" in session
    and session.index("let batch = coalesce_projection_read(")
    < session.index("let frames = synchronized_output.push(&batch.bytes)"),
)
check(
    "burst coalescing preserves physical-read and batch attribution",
    all(
        token in session
        for token in [
            "projection_read_batches",
            "projection_coalesced_chunks",
            "projection_batch_max_chunks",
            "projection_batch_max_bytes",
            "record_projection_batch",
        ]
    ),
)
check(
    "ordinary output gets a micro-settle window without a 30fps fallback",
    "fn projection_snapshot_wake_delay(" in session
    and "presentation_settled" in session
    and "max_defer_expired" in session
    and "(presentation_settled || max_defer_expired)" in session
    and "SNAPSHOT_FRAME_PERIOD: Duration = Duration::from_micros(16_667)" in session,
)
check(
    "burst behavior has lossless and bounded unit contracts",
    "projection_read_batch_coalesces_already_queued_chunks_without_byte_loss" in session
    and "projection_read_batch_is_bounded_and_marks_possible_backlog" in session,
)

# Paint hot path.
check(
    "direct selection paint no longer allocates one local Vec per live row segment",
    "let local_selection = scene" not in pane
    and "selection_row_base: u16" in pane
    and "&scene.selection_spans" in pane,
)
check(
    "pane canvas samples invariant paint geometry once per overlay paint",
    "let content_bounds = window.content_mask().bounds;" in pane
    and "content_bounds: gpui::Bounds<Pixels>" in pane
    and "horizontal_inset: Pixels" in pane,
)

# Deterministic fallback stack.
check(
    "terminal fallback stack exposes symbol emoji and Nerd families",
    "pub struct TerminalFallbackFontFamilies" in font_support
    and "Noto Sans Symbols 2" in font_support
    and "Noto Color Emoji" in font_support
    and "Hack Nerd Font" in font_support
    and "pub fn resolve_terminal_fallback_font_families" in font_support,
)
check(
    "terminal presentation classifies technical Braille emoji and PUA glyphs",
    "pub enum TerminalGlyphPresentation" in font_support
    and "0x2300..=0x23FF" in font_support
    and "0x2800..=0x28FF" in font_support
    and "0xE000..=0xF8FF" in font_support
    and "grapheme.contains('\\u{fe0f}')" in font_support,
)
check(
    "dynamic shaping requests the resolved fallback family while preserving cell geometry",
    "let presentation = terminal_glyph_presentation(glyph_text, glyph.cell_width);" in pane
    and "TerminalGlyphPresentation::TextSymbol => state.symbol_font_family.as_ref()" in pane
    and "TerminalGlyphPresentation::Emoji => state.emoji_font_family.as_ref()" in pane
    and "TerminalGlyphPresentation::NerdSymbol => state.nerd_font_family.as_ref()" in pane
    and "glyph.position.x -= shaped_first_x" in pane,
)
check(
    "fallback identities participate in glyph atlas typography invalidation",
    "self.terminal_fallback_fonts.symbols.hash(&mut hasher)" in pane
    and "self.terminal_fallback_fonts.emoji.hash(&mut hasher)" in pane
    and "self.terminal_fallback_fonts.nerd.hash(&mut hasher)" in pane,
)
check(
    "fallback policy is exported as a dedicated UI boundary",
    all(
        token in lib_rs
        for token in [
            "TerminalFallbackFontFamilies",
            "TerminalGlyphPresentation",
            "resolve_terminal_fallback_font_families",
            "terminal_glyph_presentation",
        ]
    ),
)

# Bundled Hack metadata must describe the authoritative archive, not the obsolete placeholder state.
faces = manifest.get("face", [])
face_ok = len(faces) == 4
for face in faces:
    path = ROOT / "assets/fonts/hack" / face.get("path", "")
    face_ok = face_ok and path.is_file() and path.stat().st_size == face.get("size_bytes")
    if path.is_file():
        face_ok = face_ok and hashlib.sha256(path.read_bytes()).hexdigest() == face.get("sha256")
check(
    "Hack manifest matches all four non-empty bundled faces by size and SHA-256",
    manifest.get("family") == "Hack"
    and manifest.get("upstream_version") == "3.003"
    and manifest.get("payload_state") == "bundled"
    and face_ok,
)

# Fixtures/docs/metadata.
check(
    "tiny-write fixture covers ordinary and DEC2026 multi-row redraw plus Braille spinner",
    "SPINNER = \"⠋⠙⠹" in fixture
    and "\\x1b[?2026h" in fixture
    and "\\x1b[?2026l" in fixture
    and "time.sleep(0.0008)" in fixture,
)
check(
    "performance protocol keeps TRACE off and records projection batch telemetry",
    "NEXUS_SEMANTIC_PAINT_TRACE" in perf
    and "NEXUS_TERMINAL_GLYPH_TRACE" in perf
    and "projection_read_batches" in perf
    and "projection_coalesced_chunks" in perf
    and "PTY-to-frame p95" in perf,
)
check(
    "iteration 117 metadata docs and check wiring are registered",
    project.get("project_id") == "nexus-terminal"
    and project.get("iteration") == 117
    and project.get("source", "").startswith("archive_v116.zip")
    and (ROOT / "docs/ITERATION_117_RICH_FRAME_ATOMICITY_AND_GLYPH_FALLBACK_2026-08-13.md").is_file()
    and (ROOT / "docs/iteration_reports/nexus-terminal-iteration-117-report.md").is_file()
    and "python3 scripts/validate-iteration-117.py" in check_sh
    and check_sh.index("python3 scripts/validate-iteration-117.py") < check_sh.index("cargo fmt"),
)

passed = 0
for name, ok in checks:
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
    passed += int(ok)
print(f"\nIteration 117 validation: {passed}/{len(checks)} passed")
raise SystemExit(0 if passed == len(checks) else 1)
