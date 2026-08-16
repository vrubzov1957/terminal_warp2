#!/usr/bin/env python3
"""Dependency-free regression contracts for Nexus Terminal iteration 119."""
from __future__ import annotations

import hashlib
import json
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


domain_style = read("crates/nexus-domain/src/style.rs")
surface = read("crates/nexus-session/src/terminal_surface.rs")
transcript = read("crates/nexus-terminal/src/transcript.rs")
pane = read("crates/nexus-ui/src/pane.rs")
theme = read("crates/nexus-ui/src/theme.rs")
semantic = read("crates/nexus-ui/src/semantic_output.rs")
fallback_map = (read("crates/nexus-ui/src/font_fallback_map.rs") + "\n" + read("crates/nexus-domain/src/terminal_glyph.rs") + "\n" + read("crates/nexus-domain/src/terminal_glyph_ranges.rs"))
font_support = read("crates/nexus-ui/src/font_support.rs")
project = json.loads(read(".llm/project.json"))
check = read("scripts/check.sh")
manifest = tomllib.loads(read("assets/fonts/fallback/manifest.toml"))

expected_fonts = {
    "HackNerdFont-Regular.ttf": (2753768, "0b4da1253399c686cd1c060021d710dc4eebaa4a4e9d76cac9c62a287c9569ce"),
    "HackNerdFont-Bold.ttf": (2762164, "b15a33b0328a17737bc736c52e7508f0f1a7c328b51cc7418fdab9a2c8f97aff"),
    "HackNerdFont-Italic.ttf": (2761208, "9daf976dd2a05cd43c19c2cb5dc1f01e8c5f79b6da86049fa06ea62fbb0a0616"),
    "HackNerdFont-BoldItalic.ttf": (2767840, "b502d33b1fda2253e0d908e9d08ef65edd926429fdfee317df8a57bb350af3ec"),
    "NotoColorEmoji-Regular.ttf": (23746536, "105802ccd26ef5ef5ddb3bfa7ea43052d55eaaf09f74381320d044184931725a"),
    "NotoSansSymbols2-Regular.ttf": (1210572, "eef366001e4ac2bbccd9833dbbf388a80d7fbd87966f5026ec2d9883263f5ee9"),
}

font_payloads_present = [
    (ROOT / "assets/fonts/fallback" / name).is_file() for name in expected_fonts
]
font_payloads_valid = manifest.get("payload_state") == "bundled"
manifest_faces = {
    face.get("file"): (face.get("bytes"), face.get("sha256"))
    for family in manifest.get("family", [])
    for face in family.get("faces", [])
}
font_payloads_valid &= all(
    manifest_faces.get(name) == (size, digest)
    for name, (size, digest) in expected_fonts.items()
)
if any(font_payloads_present):
    # A working/source checkout that carries the managed fonts must carry the complete exact pack.
    font_payloads_valid &= all(font_payloads_present)
    for name, (size, digest) in expected_fonts.items():
        path = ROOT / "assets/fonts/fallback" / name
        font_payloads_valid &= path.stat().st_size == size and sha256(path) == digest
# User-facing result archives intentionally omit font binaries. In that delivery shape the exact
# manifest metadata remains the contract and target checkouts restore the payloads locally.

checks = {
    "shared Nexus ANSI palette owns indices 0-15": (
        "pub struct TerminalPalette" in domain_style
        and "pub const ANSI: [RgbColor; 16]" in domain_style
        and "TerminalPalette::ansi(index)" in surface
        and "TerminalPalette::ansi" in transcript
        and "TerminalPalette::BACKGROUND.to_hex()" in theme
    ),
    "stock xterm ANSI table is removed from authoritative surface": "const ANSI: [(u8, u8, u8); 16]" not in surface,
    "live terminal frame carries authoritative columns": (
        "pub columns: u16" in surface
        and "columns: u16::try_from(state.term.columns())" in surface
        and "frame.columns" in pane
    ),
    "running physical grid rows use terminal columns rather than UI rewrap": (
        "fn direct_output_wrap_columns(" in pane
        and "terminal_columns.map_or(layout_wrap_columns, usize::from).max(1)" in pane
        and "terminal_columns: Option<u16>" in pane
        and "running_authoritative_rows_keep_the_terminal_column_geometry" in pane
    ),
    "completed output still retains responsive UI wrapping": (
        (
            project.get("iteration", 0) < 122
            and "if is_running && !is_filtered" in pane
            and "layout_wrap_columns.max(1)" in pane
        )
        or (
            project.get("iteration", 0) >= 122
            and "pub output_terminal_columns: Option<u16>" in read("crates/nexus-domain/src/block.rs")
            and "layout_wrap_columns.max(1)" in pane
        )
    ),
    "plain media controls use text symbols while explicit VS16 stays emoji": (
        (
            project.get("iteration", 0) < 122
            and "TEXT_PRESENTATION_MEDIA_CONTROLS" in fallback_map
            and "[(0x23E9, 0x23F3)]" in fallback_map
            and "TerminalGlyphPresentation::TextSymbol" in font_support
        )
        or (
            project.get("iteration", 0) >= 122
            and "(0x23E9, 0x23F3)" in fallback_map
            and 'fallback_role_for_grapheme("⏩")' in fallback_map
            and "Some(TerminalFallbackRole::Emoji)" in fallback_map
        )
        and "grapheme.contains('\\u{fe0f}')" in fallback_map
        and 'terminal_glyph_presentation("⏩", 1)' in font_support
    ),
    "real minimal fallback font pack is hash pinned": font_payloads_valid,
    "unused Nerd Mono/Propo distributions remain excluded": not any(
        (ROOT / "assets/fonts/fallback" / name).exists()
        for name in ("HackNerdFontMono-Regular.ttf", "HackNerdFontPropo-Regular.ttf")
    ),
    "iteration-118 production unused warnings are removed": (
        "Context, Edges, Entity" not in pane
        and "Live(Arc<VecDeque<StyledLine>>)" not in pane
        and "fn record_row(&mut self" not in pane
        and "fn record_structural_reset" not in pane
        and "pub fn terminal_palette()" not in theme
    ),
    "legacy IPv4 byte-stream colorizer is test-only": (
        "#[cfg(test)]\npub(crate) struct IpSemanticColorReader" in semantic
        and "#[cfg(test)]\nstruct AnsiIpv4Colorizer" in semantic
        and "#[cfg(test)]\nfn is_ipv4_bytes" in semantic
    ),
    "test-only display width helper no longer warns in production": "#[cfg(test)]\nfn styled_line_display_width" in pane,
    "base-font probe no longer binds an unused candidate": "for candidate in run" not in pane,
    "one authoritative terminal model remains intact": (
        "Term<SurfaceEvents>" in surface
        and "TerminalView" not in read("crates/nexus-session/src/session.rs")
        and "active_transcript" not in read("crates/nexus-terminal/src/projection.rs")
    ),
    "iteration-119 visual regression fixture covers palette wrap and glyphs": (
        (ROOT / "tests/fixtures/terminal-palette-wrap-119.py").is_file()
        and "GEOMETRY row=" in read("tests/fixtures/terminal-palette-wrap-119.py")
        and "MEDIA plain" in read("tests/fixtures/terminal-palette-wrap-119.py")
    ),
    "iteration-119 matched performance helper keeps traces disabled": (
        (ROOT / "scripts/iteration-119-performance.sh").is_file()
        and "unset NEXUS_SEMANTIC_TRACE NEXUS_SEMANTIC_PAINT_TRACE NEXUS_TERMINAL_GLYPH_TRACE"
        in read("scripts/iteration-119-performance.sh")
    ),
    "project metadata identifies iteration 119 or later": (
        project.get("project_id") == "nexus-terminal" and project.get("iteration", 0) >= 119
    ),
    "iteration-119 validator is wired into standard check": "python3 scripts/validate-iteration-119.py" in check,
}

failed = [name for name, passed in checks.items() if not passed]
for name, passed in checks.items():
    print(f"{'PASS' if passed else 'FAIL'}: {name}")
if failed:
    print(f"iteration 119 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 119 validation passed: {len(checks)}/{len(checks)}")
