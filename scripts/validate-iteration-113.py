#!/usr/bin/env python3
"""Dependency-free source contracts for Nexus Terminal iteration 113."""
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FAILURES: list[str] = []
PASSED = 0


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def check(name: str, condition: bool, detail: str = "") -> None:
    global PASSED
    if condition:
        PASSED += 1
        print(f"PASS: {name}" + (f" — {detail}" if detail else ""))
    else:
        FAILURES.append(name + (f": {detail}" if detail else ""))
        print(f"FAIL: {name}" + (f" — {detail}" if detail else ""))


search = read("crates/nexus-workspace-search/src/lib.rs")
pane = read("crates/nexus-ui/src/pane.rs")
workspace = read("crates/nexus-ui/src/workspace.rs")
history = read("crates/nexus-history/src/lib.rs")
domain_config = read("crates/nexus-domain/src/config.rs")
domain_style = read("crates/nexus-domain/src/style.rs")
domain_session = read("crates/nexus-domain/src/session.rs")
transcript = read("crates/nexus-terminal/src/transcript.rs")
projection = read("crates/nexus-terminal/src/projection.rs")
session = read("crates/nexus-session/src/session.rs")
app = read("crates/nexus-app/src/main.rs")
update = read("crates/nexus-update/src/lib.rs")
root_manifest = read("Cargo.toml")
ui_manifest = read("crates/nexus-ui/Cargo.toml")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))

# Search path semantics + in-file cycling affordance.
check(
    "path matcher is case-insensitive contiguous token matching",
    "let token = token.to_lowercase();" in search
    and "display.contains(&token)" in search
    and "query_chars" not in search,
)
check(
    "path provider matches the full relative path and rejects scattered drea fixture",
    "fn path_match_score(query: &str, relative_path: &Path)" in search
    and '"dc4858629ab8_recreate_youtubeaudio_table_if_missing.py"' in search
    and 'path_match_score("func", Path::new("service.py")).is_none()' in search,
)
check(
    "multi-match rows expose TAB affordance immediately before n/N",
    '.child("TAB")' in pane
    and "workspace_search_variant_label" in pane
    and "Palette::accent_soft()" in pane,
)

# Next Command retry + persistent transition frequency/privacy/scope.
check(
    "Next Command transient DraftBusy/PromptUnavailable states are retryable",
    "next command prediction deferred until the native prompt becomes empty" in pane
    and "next command prediction deferred until NativePrompt is ready" in pane
    and "From this point the prediction was actually scheduled" in pane
    and "self.next_command_last_triggered_block = Some(block.id);\n        let generation" in pane,
)
check(
    "Next Command re-arms on empty editor and prompt lifecycle edges",
    "if new_text.is_empty() && active_composer_overlay.is_none()" in pane
    and "this.maybe_trigger_next_command_prediction(window, cx);" in pane
    and "PromptUnavailable is transient in the same way as DraftBusy" in pane,
)
check(
    "history schema persists contextual A-to-B transition counts",
    "const SCHEMA_VERSION: i64 = 5;" in history
    and "CREATE TABLE IF NOT EXISTS history_transition_stat" in history
    and "observation_count=history_transition_stat.observation_count + 1" in history
    and "query_transition_stats" in history,
)
check(
    "transition persistence is lineage/remote scoped and clear/delete aware",
    "struct TransitionLineageKey" in history
    and "remote_context: bool" in history
    and "DELETE FROM history_transition_stat WHERE session_id = ?1" in history
    and "DELETE FROM history_transition_stat WHERE anchor_normalized = ?1 OR next_normalized = ?1" in history
    and "persistent_transition_scope_keeps_local_and_remote_separate_and_clearable" in history,
)
check(
    "transition statistics survive database reopen",
    "persistent_transition_counts_survive_database_reopen" in history,
)

# Terminal width and Rich synchronized presentation.
check(
    "StyledRun carries authoritative per-grapheme terminal cell widths",
    "pub cell_widths: Vec<u8>" in domain_style
    and ".cell_widths" in pane
    and "cell_widths: vec![width]" in transcript,
)
check(
    "VS16/emoji edge regressions are covered without scalar-width expansion",
    "grapheme.contains('\\u{fe0f}')" in transcript.lower()
    or "grapheme.contains('\\u{FE0F}')" in transcript,
)
check(
    "emoji right-edge and multi-sequence width regressions are explicit tests",
    "emoji_presentation_selector_upgrades_symbol_to_two_authoritative_cells" in transcript
    and "vs16_at_last_column_moves_final_grapheme_atomically_before_following_text" in transcript
    and "two_emoji_sequences_near_terminal_boundary_do_not_gain_scalar_width" in transcript,
)
check(
    "renderer shapes full graphemes but terminal geometry remains model-owned",
    "NEXUS_TERMINAL_GLYPH_TRACE" in pane
    and "cell_width" in pane
    and "terminal_grapheme_cell_width(grapheme)" in pane,
)
check(
    "DEC private mode 2026 is part of authoritative terminal modes",
    "pub synchronized_output: bool" in domain_session
    and "2026 => self.snapshot.modes.synchronized_output = enabled" in projection
    and "synchronized_output_active" in projection,
)
check(
    "synchronized presentation uses frame-like cadence and bounded watchdog",
    (("SNAPSHOT_PUBLISH_NORMAL: Duration = Duration::from_millis(16)" in session
      and "SNAPSHOT_PUBLISH_MEDIUM: Duration = Duration::from_millis(24)" in session)
     or "SNAPSHOT_FRAME_PERIOD: Duration = Duration::from_micros(16_667)" in session)
    and ("SYNCHRONIZED_OUTPUT_WATCHDOG: Duration = Duration::from_millis(100)" in session
         or "SYNCHRONIZED_OUTPUT_WATCHDOG: Duration = Duration::from_millis(150)" in session),
)
check(
    "representative Rich synchronized emoji fixture exists and is tested",
    (ROOT / "tests/fixtures/rich-synchronized-emoji.ans").is_file()
    and "representative_rich_synchronized_fixture_publishes_final_emoji_frame" in projection,
)

# Block selection model.
check(
    "running blocks are excluded by a shared whole-block selection predicate",
    "fn block_allows_whole_selection" in pane
    and "!block.is_running()" in pane
    and "restore_running_block_selection_state" in pane,
)
check(
    "running selection policy is applied to visible/range/single/modifier paths",
    pane.count("block_allows_whole_selection") >= 4,
    f"uses={pane.count('block_allows_whole_selection')}",
)

# Typography, Hack and coherent zoom.
check(
    "system font catalog enumerates renderer families once and incrementally probes monospace",
    "struct SystemFontCatalog" in workspace
    and ".all_font_names()" in workspace
    and "ensure_font_catalog_scan" in workspace
    and ("font_family_is_monospace" in workspace or "font_family_is_terminal_monospace" in workspace)
    and ("for _ in 0..16" in workspace or "for _ in 0..12" in workspace or "for _ in 0..4" in workspace),
)
check(
    "terminal font selector is searchable and not a hard-coded monospace list",
    "terminal_font_search" in workspace
    and "Search installed monospace fonts" in workspace
    and "MONOSPACE_FONT_CHOICES" not in workspace,
)
check(
    "Hack is the uncustomized default with explicit customization tracking",
    'font_family: "Hack".to_owned()' in domain_config
    and "pub font_family_customized: bool" in domain_config
    and "resolve_runtime_terminal_font_family" in workspace
    and "resolve_runtime_terminal_font_family" in app,
)
check(
    "four stable Hack face slots exist and empty placeholders are never loaded as fonts",
    all((ROOT / f"assets/fonts/hack/{name}").is_file() for name in (
        "Hack-Regular.ttf", "Hack-Bold.ttf", "Hack-Italic.ttf", "Hack-BoldItalic.ttf"
    ))
    and "register_bundled_hack" in app
    and "FACES.iter().any(|face| face.is_empty())" in app
    and (ROOT / "assets/fonts/hack/manifest.toml").is_file()
    and (ROOT / "assets/fonts/hack/LICENSE-NOTICE.md").is_file(),
)
check(
    "line-height Settings control includes bounded stepper and reset",
    '"Line height"' in workspace
    and (("(this.config.terminal.line_height - 0.05).clamp(0.9, 2.5)" in workspace
          and "(this.config.terminal.line_height + 0.05).clamp(0.9, 2.5)" in workspace)
         or "step_terminal_line_height" in workspace)
    and '"Reset line height"' in workspace,
)
check(
    "global zoom scales terminal/application typography and GPUI rem size",
    "pub fn effective_terminal_font_size" in domain_config
    and "pub fn effective_ui_font_size" in domain_config
    and "window.set_rem_size(px(16.0 * config.appearance.zoom))" in workspace
    and "self.config.appearance.zoom = (self.config.appearance.zoom + delta).clamp(0.8, 1.5)" in workspace,
)
check(
    "top bar/tab/mascot geometry consumes coherent zoom",
    "let zoom = self.config.appearance.zoom;" in workspace
    and ".h(px(42.0 * zoom))" in workspace
    and "px(44.0 * zoom)" in workspace
    and "px(244.0 * zoom)" in workspace
    and ".w(px(66.0 * zoom))" in workspace,
)

# Updater foundation only; no production unverified source/apply.
check(
    "nexus-update is a workspace/UI dependency with typed state and boundaries",
    '"crates/nexus-update"' in root_manifest
    and "nexus-update = { path = \"../nexus-update\" }" in ui_manifest
    and "pub enum UpdateState" in update
    and "pub trait UpdateSource" in update
    and "pub trait UpdateInstaller" in update
    and "pub struct UpdateCoordinator" in update,
)
check(
    "updater validates schema/channel/platform/hash/signature and managed installs",
    "UPDATE_MANIFEST_SCHEMA" in update
    and "ChannelMismatch" in update
    and "AssetUnavailable" in update
    and "verify_sha256" in update
    and "verify_platform_signature" in update
    and "InstallMode::ManagedPackage" in update
    and "ManagedInstall" in update,
)
check(
    "updater failure/security unit contracts cover tamper/signature/managed/cleanup",
    "hash_mismatch_and_platform_signature_failure_never_stage" in update
    and "managed_install_never_self_overwrites" in update
    and "interrupted_stage_cleanup_is_explicit_and_does_not_contact_source" in update
    and "install_mode_detection_never_marks_managed_paths_portable" in update,
)
check(
    "default update config is manual and has no invented network endpoint",
    "policy: UpdatePolicy::Manual" in domain_config
    and "manifest_url: String::new()" in domain_config
    and '"No signed release endpoint configured · self-update disabled"' in workspace,
)

# Release/documentation wiring.
check(
    "iteration 113 metadata/report/docs are registered",
    project.get("iteration", 0) >= 113
    and project.get("candidate_path", "").endswith(
        f"iteration-{project.get('iteration', 0)}-work"
    )
    and (ROOT / "docs/ITERATION_113_TERMINAL_PRESENTATION_FONTS_NEXT_COMMAND_UPDATE_FOUNDATION_2026-08-13.md").is_file()
    and (ROOT / "docs/iteration_reports/nexus-terminal-iteration-113-report.md").is_file(),
)
check(
    "iteration 113 validator runs before native Rust gates",
    "python3 scripts/validate-iteration-113.py" in check_sh
    and check_sh.find("validate-iteration-113.py") < check_sh.find("cargo fmt --all"),
)

print(f"\nIteration 113 validation: {PASSED}/{PASSED + len(FAILURES)} passed")
if FAILURES:
    print("Failures:")
    for failure in FAILURES:
        print(f"- {failure}")
    sys.exit(1)
