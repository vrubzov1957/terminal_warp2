#!/usr/bin/env python3
"""Dependency-free contracts for iteration 73 polish and iteration-72 QA repair."""
from pathlib import Path
import json
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
APP = (ROOT / "crates/nexus-app/src/main.rs").read_text()
ELIG = (ROOT / "crates/nexus-local-intent/src/eligibility.rs").read_text()
RETRIEVE = (ROOT / "crates/nexus-local-intent/src/retrieve.rs").read_text()
CATALOG_RS = (ROOT / "crates/nexus-local-intent/src/catalog.rs").read_text()
RECIPES = tomllib.loads((ROOT / "assets/intent/command-recipes.toml").read_text()).get("recipe", [])
MCP_TOML = (ROOT / "crates/nexus-mcp/Cargo.toml").read_text()
PROJECT_WS = (ROOT / "crates/nexus-project-workspace/src/service.rs").read_text()
POLICY = (ROOT / "crates/nexus-policy/src/lib.rs").read_text()
DOMAIN = (ROOT / "crates/nexus-domain/src/config.rs").read_text()
SKILL_CATALOG = (ROOT / "crates/nexus-skills/src/catalog.rs").read_text()
SKILL_DEV = (ROOT / "crates/nexus-skills/src/development.rs").read_text()
SKILL_MANIFEST = (ROOT / "crates/nexus-skills/src/manifest.rs").read_text()
SKILL_PACKAGE = (ROOT / "crates/nexus-skills/src/package.rs").read_text()
SKILL_PATH = (ROOT / "crates/nexus-skills/src/path_guard.rs").read_text()
SKILL_PROCESS = (ROOT / "crates/nexus-skills/src/process.rs").read_text()
SKILL_RUNTIME = (ROOT / "crates/nexus-skills/src/runtime.rs").read_text()
SKILL_SERVICE = (ROOT / "crates/nexus-skills/src/service.rs").read_text()
SKILL_BINARY = (ROOT / "crates/nexus-skills/src/binary.rs").read_text()
CHECK = (ROOT / "scripts/check.sh").read_text()
PROJECT = json.loads((ROOT / ".llm/project.json").read_text())
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DECISIONS = (ROOT / ".llm/decisions.md").read_text()
REPORT = ROOT / "docs/iteration_reports/nexus-terminal-iteration-73-report.md"

recipes_by_id = {recipe.get("id"): recipe for recipe in RECIPES}
ping = recipes_by_id.get("net.ping", {})
ssh = recipes_by_id.get("remote.ssh_connect", {})

# Keep source checks deliberately architectural rather than line-number-sensitive.
checks = {
    "iteration-72 cargo check/test blockers are repaired in source": (
        'nexus-history = { path = "../nexus-history" }' in MCP_TOML
        and 'file.description = "preserve me".to_owned();' in PROJECT_WS
        and 'assert_eq!(persisted.description, "preserve me");' in PROJECT_WS
        and "virtual_output_total_lines," in PANE
        and "exact_timeline_tail_offset," in PANE
        and "styled_line_display_width," in PANE
        and "SharedString" in PANE and "bounds" in PANE
    ),
    "iteration-72 clippy findings have concrete source fixes without broad workspace suppression": (
        "CapabilityClass::Process | CapabilityClass::Network | CapabilityClass::RemoteSession" in POLICY
        and "#[must_use]\n    pub fn resolved_font_family" in DOMAIN
        and ".any(char::is_control)" in SKILL_CATALOG
        and "if let Some(start) = integrity_start" in SKILL_DEV
        and "clippy::struct_excessive_bools," in SKILL_MANIFEST
        and "eq_ignore_ascii_case(\"lua\")" in SKILL_MANIFEST
        and ".map_or_else(" in SKILL_PACKAGE
        and "clippy::unused_self," in SKILL_PATH
        and "impl WorkspacePathGuard" in SKILL_PATH
        and "if let Some(status) = child.wait_timeout(timeout)?" in SKILL_PROCESS
        and "pub(crate) fn execute(\n    package: &SkillPackage" in SKILL_RUNTIME
        and "fn lua_array_to_strings(table: &Table)" in SKILL_RUNTIME
        and "fn install_loaded_package(&self, package: &SkillPackage)" in SKILL_SERVICE
        and "static BINARY_CHECK_CACHE: LazyLock" in SKILL_BINARY
    ),
    "duplicate full-command ghosts are rejected before presentation": (
        "suggestion_full_command_is_duplicated" in PANE
        and "buffer.split_whitespace().eq(suffix.split_whitespace())" in PANE
        and "uv run start_server --port 8001uv run start_server --port 8001" in PANE
    ),
    "initial GPUI launch explicitly activates the native macOS application": (
        "open_main_window(cx).expect(\"failed to open Nexus Terminal window\");" in APP
        and "cx.activate(true);" in APP
        and APP.count("cx.activate(true);") >= 2
        and 'app_id: Some("dev.nexus.NexusTerminal".to_owned())' in APP
    ),
    "newest-block down control uses GPUI exact-tail sentinel for live follow": (
        "let (footer_index, is_latest_block)" in PANE
        and "if is_latest_block" in PANE
        and "exact_timeline_tail_offset(self.timeline_list.item_count())" in PANE
        and "Older block controls remain block-scoped below" in PANE
    ),
    "pinned Interrupt control uses the existing soft danger palette": (
        'interrupt_action_button(\n                                "interrupt-inline-capture"' in PANE
        and ".text_color(Palette::danger())" in PANE
        and ".bg(Palette::danger_soft())" in PANE
    ),
    "Cactus tip is content-sized with a viewport guard instead of full-width right anchoring": (
        ".left(px(COMPOSER_PROMPT_COLUMN_WIDTH + 4.0))\n                                .max_w(pixels_max(" in PANE
        and "window.viewport_size().width" in PANE
        and ".right(px(2.0))" not in PANE[PANE.find(".when_some(command_tip.clone()") : PANE.find(".child(editor_surface)", PANE.find(".when_some(command_tip.clone()"))]
    ),
    "captured Tab action prioritizes a visible Cactus tip before completion": (
        "fn capture_input_indent_inline" in PANE
        and "if !self.accept_intent_tip(window, cx)" in PANE[PANE.find("fn capture_input_indent_inline") : PANE.find("fn capture_input_move_up")]
        and "self.open_completion_with_trigger(CompletionTrigger::Tab, window, cx);" in PANE[PANE.find("fn capture_input_indent_inline") : PANE.find("fn capture_input_move_up")]
    ),
    "Cactus lexical gate preserves dotted address intent and includes SSH DevOps routing": (
        (
            '"пропинг"' in ELIG
            and '"подключ"' in ELIG
            and '"ssh"' in ELIG
            and "Numeric hosts, ports and file extensions are context hints, not semantic intent" in RETRIEVE
        )
        or (
            "DottedNumericHost" in (ROOT / "crates/nexus-local-intent/src/entities.rs").read_text()
            and "bare_port_can_never_offer_ssh_but_keeps_port_inspection" in RETRIEVE
            and "remote.ssh_connect" in RETRIEVE
            and "no human-language imperative dictionary" in ELIG
        )
    )
        and len(RECIPES) >= 26
        and (
            ssh.get("tool_name") == "remote_ssh_connect"
            or ssh.get("semantic_tool_name") == "remote_open_ssh_session"
        )
        and any(renderer.get("program") == "ssh" for renderer in ssh.get("renderer", []))
        and (
            'assert!(catalog.recipes().len() >= 37);' in CATALOG_RS
            or 'assert!(catalog.recipes().len() >= 42);' in CATALOG_RS
        ),
    "iteration-59/69 timeline performance invariants remain intact across cache/scene evolution": (
        "const TIMELINE_OUTPUT_CHUNK_LINES: usize = 24;" in PANE
        and (
            "const TIMELINE_VIEWPORT_CACHE_LIMIT: usize = 256;" in PANE
            or ("struct TerminalChunkSourceKey" in PANE and "render_terminal_viewport_scene_overlay" in PANE)
        )
        and "snapshot_unchanged_presentation_updates" in PANE
    ),
    "iteration-73 records and validation wiring are present": (
        "python3 scripts/validate-iteration-73.py" in CHECK
        and PROJECT.get("project_id") == "nexus-terminal"
        and PROJECT.get("iteration", 0) >= 73
        and (
            PROJECT.get("iteration") > 73
            or PROJECT.get("candidate_path", "").endswith("iteration-73-work")
        )
        and (
            PROJECT.get("iteration") > 73
            or "archive_v72.zip" in PROJECT.get("source", "")
        )
        and REPORT.is_file()
        and "## 0.3.73 — 2026-08-09" in CHANGELOG
        and "## Iteration 73 polish and iteration-72 QA repair" in BUILD
        and "## Iteration 73 — polish and iteration-72 QA repair" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 73 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 73 validation passed: {len(checks)}/{len(checks)}")
