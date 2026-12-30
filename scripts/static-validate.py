#!/usr/bin/env python3
"""Dependency-free static validation for source archives.

This does not replace cargo check or macOS runtime testing. It catches malformed
metadata, missing local crates, unfinished macros, common source corruption and
packaging errors before the Rust toolchain is invoked.
"""

from __future__ import annotations

import hashlib
import json
import os
import plistlib
import re
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ERRORS: list[str] = []

# A Rust character literal, recognised as a whole: a single character (or one escape, including
# `\u{…}`) between single quotes on one line. Used by `check_balanced_rust` so that lifetimes and
# stray apostrophes are never mistaken for an unterminated literal.
CHAR_LITERAL = re.compile(
    r"'(?:\\u\{[0-9a-fA-F]{1,6}\}|\\x[0-9a-fA-F]{2}|\\o[0-7]{1,3}|\\.|[^\\'\n])'"
)


def fail(message: str) -> None:
    ERRORS.append(message)


def parse_toml() -> None:
    for path in sorted(ROOT.rglob("*.toml")):
        if ".git" in path.parts:
            continue
        try:
            with path.open("rb") as stream:
                tomllib.load(stream)
        except Exception as error:  # noqa: BLE001 - diagnostic tool
            fail(f"TOML {path.relative_to(ROOT)}: {error}")


def parse_plists() -> None:
    for path in sorted(ROOT.rglob("*.plist")):
        try:
            with path.open("rb") as stream:
                plistlib.load(stream)
        except Exception as error:  # noqa: BLE001
            fail(f"plist {path.relative_to(ROOT)}: {error}")


def local_dependencies() -> None:
    for manifest in sorted((ROOT / "crates").glob("*/Cargo.toml")):
        try:
            data = tomllib.loads(manifest.read_text(encoding="utf-8"))
        except Exception:
            continue
        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            for name, value in data.get(section, {}).items():
                if isinstance(value, dict) and "path" in value:
                    target = (manifest.parent / value["path"]).resolve()
                    if not (target / "Cargo.toml").is_file():
                        fail(
                            f"{manifest.relative_to(ROOT)}: missing local dependency {name} -> {target}"
                        )


def direct_namespace_dependencies() -> None:
    """Catch direct crate namespace use without the matching Cargo dependency.

    This deliberately covers only namespaces whose Rust path is unambiguous in this
    repository. Cargo remains the authoritative dependency resolver; this is an early
    source-archive guard for mistakes such as using `tracing::info!` without declaring
    `tracing` in that crate.
    """
    namespace_to_dependency = {
        "tracing": "tracing",
    }
    for manifest in sorted((ROOT / "crates").glob("*/Cargo.toml")):
        try:
            data = tomllib.loads(manifest.read_text(encoding="utf-8"))
        except Exception:
            continue
        declared = set()
        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            declared.update(data.get(section, {}).keys())
        source_dir = manifest.parent / "src"
        if not source_dir.is_dir():
            continue
        source = "\n".join(
            path.read_text(encoding="utf-8", errors="replace")
            for path in sorted(source_dir.rglob("*.rs"))
        )
        for namespace, dependency in namespace_to_dependency.items():
            if (
                re.search(rf"(?<![A-Za-z0-9_]){re.escape(namespace)}::", source)
                and dependency not in declared
            ):
                fail(
                    f"{manifest.relative_to(ROOT)}: source uses {namespace}:: but Cargo dependency {dependency!r} is missing"
                )


def local_package_lock_dependencies() -> None:
    """Keep Cargo.lock local-package dependency lists aligned with manifests.

    Cargo will normally refresh these entries, but a source archive intended for
    `--locked` verification should not ship a manifest/lock mismatch.
    """
    lock_path = ROOT / "Cargo.lock"
    if not lock_path.is_file():
        return
    try:
        lock = tomllib.loads(lock_path.read_text(encoding="utf-8"))
    except Exception as error:  # noqa: BLE001
        fail(f"Cargo.lock parse failed: {error}")
        return
    workspace_renames: dict[str, str] = {}
    try:
        root_manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        for name, value in (
            root_manifest.get("workspace", {}).get("dependencies", {}).items()
        ):
            if isinstance(value, dict) and "package" in value:
                workspace_renames[name] = value["package"]
    except Exception:  # noqa: BLE001
        workspace_renames = {}
    locked_by_name = {
        package.get("name"): package
        for package in lock.get("package", [])
        if package.get("source") is None
    }
    for manifest in sorted((ROOT / "crates").glob("*/Cargo.toml")):
        try:
            data = tomllib.loads(manifest.read_text(encoding="utf-8"))
        except Exception:
            continue
        package_name = data.get("package", {}).get("name")
        locked = locked_by_name.get(package_name)
        if not package_name or locked is None:
            continue
        expected = set()
        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            for name, value in data.get(section, {}).items():
                # Optional dependencies are resolved only when their feature is enabled, so a
                # default resolution legitimately omits them from Cargo.lock.
                if isinstance(value, dict) and value.get("optional") is True:
                    continue
                # A `dep.workspace = true` entry inherits the rename declared by the workspace
                # manifest (for example `gpui-platform = { package = "gpui_platform", ... }`), and
                # Cargo.lock records the real package name, so the rename has to be resolved here
                # too.
                package = (
                    value.get("package") if isinstance(value, dict) else None
                ) or workspace_renames.get(name, name)
                expected.add(package)
        locked_names = {
            str(item).split(" ", 1)[0] for item in locked.get("dependencies", [])
        }
        missing = sorted(expected - locked_names)
        if missing:
            fail(
                f"Cargo.lock local package {package_name}: missing dependency entries {', '.join(missing)}"
            )


def iteration_148_contracts() -> None:
    """Guard the 148 product contract: minimal chrome, theme registry, vertical tabs, skills flag."""
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    ui_theme = (ROOT / "crates/nexus-ui/src/theme.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    style = (ROOT / "crates/nexus-domain/src/style.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    theme = (ROOT / "crates/nexus-domain/src/theme.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    config = (ROOT / "crates/nexus-domain/src/config.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    ui_manifest = (ROOT / "crates/nexus-ui/Cargo.toml").read_text(
        encoding="utf-8", errors="replace"
    )
    app_manifest = (ROOT / "crates/nexus-app/Cargo.toml").read_text(
        encoding="utf-8", errors="replace"
    )

    # The theme registry is the only owner of both UI and terminal colors; the accessors must
    # keep delegating so a new theme stays a data change.
    for marker in (
        "pub enum ThemeId",
        "HorizonBright",
        "pub fn active_theme",
        "active_border",
    ):
        if marker not in theme:
            fail(f"iteration-148 contract: theme registry lost marker {marker!r}")
    if "0x00ec_697a" not in theme:
        fail(
            "iteration-148 contract: Horizon accent #EC697A is missing from the registry"
        )
    for marker in ("active_theme().ui",):
        if marker not in ui_theme:
            fail(
                f"iteration-148 contract: nexus-ui Palette no longer delegates to the registry ({marker!r})"
            )
    for marker in ("active_theme",):
        if marker not in style:
            fail(
                "iteration-148 contract: TerminalPalette no longer reads the active theme"
            )
    for marker in (
        "theme: String",
        "vertical_tabs: bool",
        "vertical_tabs_width: f32",
        "composer_height: Option<f32>",
    ):
        if marker not in config:
            fail(f"iteration-148 contract: appearance config lost marker {marker!r}")

    # Skills are compile-time opt-in. The default binary must not link the runtime.
    for marker in ('skills = ["dep:nexus-skills"]', "optional = true"):
        if marker not in ui_manifest:
            fail(
                f"iteration-148 contract: skills feature lost manifest marker {marker!r}"
            )
    if 'skills = ["nexus-ui/skills"]' not in app_manifest:
        fail("iteration-148 contract: nexus-app no longer forwards the skills feature")
    if '#[cfg(feature = "skills")]' not in pane:
        fail("iteration-148 contract: the skill runtime is no longer gated in the pane")

    # The composer is one compact row again: no hint row, no branch/cwd chips.
    for marker in ("COMPOSER_CHROME_HEIGHT", "COMPOSER_MIN_EDITOR_HEIGHT"):
        if marker not in pane:
            fail(f"iteration-148 contract: compact composer lost marker {marker!r}")
    for forbidden in (
        "Tab complete",
        "ask Cactus",
        "^R history",
        "Input is owned by the running command",
    ):
        if forbidden in pane:
            fail(
                f"iteration-148 contract: composer shortcut/metadata hint returned {forbidden!r}"
            )

    # The pane header owns the metadata and the running affordance; the top bar is 28 px and the
    # vertical rail reuses tab items in the normal flex flow.
    for marker in (
        "render_pane_header",
        '"Running"',
        '"Interrupt"',
        "render_vertical_tabs",
        "vertical_tabs_width",
        "show_controls",
        "active || hovered",
    ):
        if marker not in workspace:
            fail(f"iteration-148 contract: workspace chrome lost marker {marker!r}")
    if ".h(px(28.0 * zoom))" not in workspace:
        fail("iteration-148 contract: the compact 28 px top bar is missing")

    # A tab is named after its focused pane on every surface: definition plus two call sites.
    if workspace.count("focused_pane_tab_title(") < 3:
        fail(
            "iteration-148 contract: tab titles no longer resolve from the focused pane"
        )


def iteration_149_contracts() -> None:
    """Guard the line-exact timeline: one row per item, no chunk ranges, no placeholder rows."""
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )

    for marker in (
        "BlockOutputRow",
        "fn item_index_for_line",
        "virtual-block-footer-details",
    ):
        if marker not in pane:
            fail(f"iteration-149 contract: line timeline lost marker {marker!r}")
    for forbidden in (
        "TIMELINE_OUTPUT_CHUNK_LINES",
        "logical_output_chunks",
        "BlockOutputChunk",
        "output_chunks",
        "output_chunk_range",
        "rebuild_output_chunks",
    ):
        if forbidden in pane:
            fail(
                f"iteration-149 contract: the old 24-row chunk model returned ({forbidden!r})"
            )
    for forbidden in (
        "retained but not materialized",
        "retained output lines are not materialized",
        "Loading history",
    ):
        if forbidden in pane:
            fail(
                f"iteration-149 contract: a height-changing placeholder row returned ({forbidden!r})"
            )


def iteration_151_contracts() -> None:
    """Guard the Rex-style chrome, palette focus ownership and the opt-in Cactus surface."""
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    theme = (ROOT / "crates/nexus-ui/src/theme.rs").read_text(
        encoding="utf-8", errors="replace"
    )

    for marker in (
        "traffic_light_inset",
        "ellipsize_end",
        "open_git_review_split",
        "closing_tab_slot",
        # Iteration 166 replaced the outline helper (`strip`) with the icon tint helper.
        "fn tint",
        "action_icon",
        "apply_component_theme(cx)",
        "split_grow_factors",
        "SPLIT_GROW_TOTAL",
        "pane_header_fit",
        "finalize_pending_pane_closes",
        "seed_restore_springs",
        "closing_divider_factor",
        "closing_tab_row",
        "tab_widths",
        # Iteration 167 keeps the native Windows caption buttons in vertical-tab mode.
        "windows_vertical_caption_band",
    ):
        if marker not in workspace:
            fail(f"iteration-151 contract: chrome marker lost ({marker!r})")
    for forbidden in (
        "fn render_compact_top_bar",
        "Toggle Terminal / Blocks",
        # Iteration 167: custom colour tints the vertical icon, never its outline.
        "let tint = color.tint();",
    ):
        if forbidden in workspace:
            fail(
                f"iteration-151 contract: the old title strip/name returned ({forbidden!r})"
            )
    for marker in (
        "chrome_overlay_owns_focus",
        "set_chrome_overlay_focus",
        "open_git_review_at",
        "git_repository_root",
        "CACTUS_RECOMMENDATIONS",
        "restored_session",
    ):
        if marker not in pane:
            fail(f"iteration-151 contract: pane marker lost ({marker!r})")
    if "apply_component_theme" not in theme:
        fail("iteration-151 contract: the palette theme sync disappeared")
    ui_manifest = (ROOT / "crates/nexus-ui/Cargo.toml").read_text(encoding="utf-8")
    app_manifest = (ROOT / "crates/nexus-app/Cargo.toml").read_text(encoding="utf-8")
    if "cactus = []" not in ui_manifest:
        fail("iteration-151 contract: the nexus-ui cactus feature is missing")
    if 'cactus = ["nexus-ui/cactus"]' not in app_manifest:
        fail("iteration-151 contract: the app no longer forwards the cactus feature")
    for asset in (
        "split-right.svg",
        "split-down.svg",
        "duplicate.svg",
        "maximize.svg",
        "close.svg",
        "palette.svg",
        "session.svg",
    ):
        if not (ROOT / "crates/nexus-ui/assets/icons" / asset).is_file():
            fail(f"iteration-151 contract: missing chrome icon {asset!r}")


def iteration_152_contracts() -> None:
    """Guard kind-aware splits, restore, the Hosts page, harness and compact search."""
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    actions = (ROOT / "crates/nexus-ui/src/actions.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    split_tree = (ROOT / "crates/nexus-ui/src/split_tree.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    visual_test = (ROOT / "scripts/visual_test.py").read_text(
        encoding="utf-8", errors="replace"
    )

    for marker in (
        "restore_ssh_split_tab",
        "restore_project_split_tab",
        "install_restored_split",
        "write_visual_test_topology",
        "open_history_action",
        "open_quick_open_action",
        "begin_async_ssh_split",
        "new_pane_like",
        "ssh_connection_status",
        "ssh_pane_label_for_connection",
        "reconnect_ssh_pane",
        "replace_pane_entity",
        "save_config_async",
    ):
        if marker not in workspace:
            fail(f"iteration-152 contract: workspace marker lost ({marker!r})")
    for marker in (
        "picker_is_composer_inverted",
        "open_history_overlay",
        "open_quick_open_overlay",
        "session_command",
        "native-picker-overlay",
        "INSTALLED_FONT_FAMILIES",
    ):
        if marker not in pane:
            fail(f"iteration-152 contract: pane marker lost ({marker!r})")
    if "picker-centered-scrim" in pane:
        fail(
            "iteration-152 contract: the centered search scrim returned; search is composer-attached"
        )
    for marker in ("OpenHostsManager", '"open-hosts"'):
        if marker not in actions:
            fail(f"iteration-152 contract: action marker lost ({marker!r})")
    ssh_model = (ROOT / "crates/nexus-ssh/src/model.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    if "pub connection_id: Option<ConnectionId>" not in ssh_model:
        fail("iteration-152 contract: AuthPrompt lost its connection id")
    for marker in (
        "split_at",
        "begin_close",
        "closing_flex_targets",
        "sibling_flex_plan",
        "flexes_after_removal",
        "SplitOutcome",
        "replace_pane",
    ):
        if marker not in split_tree:
            fail(f"iteration-152 contract: split marker lost ({marker!r})")
    for surface in (
        "crates/nexus-session/src/terminal_surface.rs",
        "crates/nexus-session/src/ghostty_surface.rs",
    ):
        text = (ROOT / surface).read_text(encoding="utf-8", errors="replace")
        for marker in ("try_frame_for_active_block", "try_frame_for_viewport"):
            if marker not in text:
                fail(
                    f"iteration-152 contract: non-blocking frame read lost in {surface!r}"
                )
    for marker in ("--relaunch", "--seed-history", "topology-run2.json"):
        if marker not in visual_test:
            fail(f"iteration-152 contract: harness marker lost ({marker!r})")
    if not (ROOT / "crates/nexus-ui/assets/icons/tab-project.svg").is_file():
        fail("iteration-152 contract: missing project tab icon")


def iteration_153_contracts() -> None:
    """Guard the Ghostty default flip, the differential corpus and the benchmark harness."""
    config = (ROOT / "crates/nexus-domain/src/config.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "VT_GHOSTTY_COMPILED",
        "default_vt_engine",
        "pub const fn effective",
        "vt_engine_explicit",
        "libghostty-vt",
    ):
        if marker not in config:
            fail(f"iteration-153 contract: config marker lost ({marker!r})")

    domain_manifest = (ROOT / "crates/nexus-domain/Cargo.toml").read_text(
        encoding="utf-8", errors="replace"
    )
    session_manifest = (ROOT / "crates/nexus-session/Cargo.toml").read_text(
        encoding="utf-8", errors="replace"
    )
    ui_manifest = (ROOT / "crates/nexus-ui/Cargo.toml").read_text(
        encoding="utf-8", errors="replace"
    )
    if "vt-ghostty = []" not in domain_manifest:
        fail("iteration-153 contract: nexus-domain lost its vt-ghostty feature")
    if "nexus-domain/vt-ghostty" not in session_manifest:
        fail(
            "iteration-153 contract: nexus-session does not forward vt-ghostty to the domain"
        )
    if "nexus-session/vt-ghostty" not in ui_manifest:
        fail("iteration-153 contract: nexus-ui does not forward vt-ghostty")

    corpus = ROOT / "crates/nexus-vt-ghostty/tests/conformance.rs"
    if not corpus.is_file():
        fail("iteration-153 contract: missing differential conformance test")
    else:
        text = corpus.read_text(encoding="utf-8", errors="replace")
        for marker in ('#![cfg(feature = "libghostty-vt")]', "cases()", "difference("):
            if marker not in text:
                fail(
                    f"iteration-153 contract: conformance test marker lost ({marker!r})"
                )

    ghostty = (ROOT / "crates/nexus-vt-ghostty/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "rows_in_screen_range",
        "render_state_row_iterator_new",
        "viewport_rows",
    ):
        if marker not in ghostty:
            fail(
                f"iteration-153 contract: Ghostty bulk snapshot marker lost ({marker!r})"
            )
    surface = (ROOT / "crates/nexus-session/src/ghostty_surface.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "rebalance_grid_budget",
        "enter_grid_surface",
        "reserved_grid_cells",
    ):
        if marker not in surface:
            fail(
                f"iteration-153 contract: Ghostty grid budget marker lost ({marker!r})"
            )

    bench = (ROOT / "tools/nexus-vt-bench/src/main.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "parse-mixed",
        "snapshot-warm",
        "snapshot-nonblocking",
        "completed-1m",
        "resize-storm",
        "memory-8x100k",
        "trim",
    ):
        if marker not in bench:
            fail(f"iteration-153 contract: benchmark scenario lost ({marker!r})")
    wrapper = (ROOT / "scripts/bench-vt-engines.sh").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in ("nexus-vt-bench", "pane performance sample", "summary.md"):
        if marker not in wrapper:
            fail(f"iteration-153 contract: benchmark wrapper marker lost ({marker!r})")

    ci = (ROOT / ".github/workflows/ci.yml").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in ("vt-ghostty", "libghostty-vt", "NEXUS_LIBGHOSTTY_VT=1"):
        if marker not in ci:
            fail(f"iteration-153 contract: CI marker lost ({marker!r})")
    if "TODO(iteration 146" in ci:
        fail("iteration-153 contract: the stale iteration-146 CI TODO is back")

    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in ("terminal-vt-engine-toggle", "VtEngineKind", "libghostty-vt engine"):
        if marker not in workspace:
            fail(f"iteration-153 contract: Settings engine marker lost ({marker!r})")


def iteration_155_contracts() -> None:
    """Guard session-first workspaces: the record, schema 4, pill, switcher and shortcuts."""

    domain = (ROOT / "crates/nexus-domain/src/workspace_session.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "pub struct SessionRecord",
        "pub enum SessionEndpoint",
        "RemoteDaemon",
        "generated_session_label",
        "tabs: Vec<TabId>",
        "active_tab: Option<TabId>",
    ):
        if marker not in domain:
            fail(f"iteration-155 contract: session record marker lost ({marker!r})")

    activity = (ROOT / "crates/nexus-activity/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "TOPOLOGY_SCHEMA_VERSION: u32 = 4",
        "pub struct PersistedSessionState",
        "pub active_session: Option<String>",
        "session_id: Option<String>",
        "fn migrate_topology",
        "LEGACY_SESSION_ID",
    ):
        if marker not in activity:
            fail(
                f"iteration-155 contract: session persistence marker lost ({marker!r})"
            )

    actions = (ROOT / "crates/nexus-ui/src/actions.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "OpenSessionSwitcher",
        "NewSession",
        "RenameSession",
        "CloseSession",
        "SelectSession1",
        '"open-session-switcher"',
        '"new-session"',
        'KeyBinding::new("cmd-k", OpenSessionSwitcher',
        'KeyBinding::new("cmd-alt-n", NewSession',
        'KeyBinding::new("cmd-n", NewTab',
    ):
        if marker not in actions:
            fail(f"iteration-155 contract: session command marker lost ({marker!r})")

    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "workspace-session-pill",
        "render_session_switcher",
        "render_session_context_menu",
        "render_session_close_confirmation",
        "fn switch_session",
        "fn create_generated_session",
        "generated_session_label",
        "session_id: SessionId",
        "This Mac",
        "Add Remote Host…",
    ):
        if marker not in workspace:
            fail(f"iteration-155 contract: session UI marker lost ({marker!r})")

    visual = (ROOT / "scripts/visual_test.py").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in ("active_session_label", "active_session_tab_count", "session_count"):
        if marker not in visual:
            fail(f"iteration-155 contract: visual harness marker lost ({marker!r})")


def iteration_156_contracts() -> None:
    """Guard the local daemon split: IPC contract, daemon/client crates, stable pane identity."""

    ipc = (ROOT / "crates/nexus-ipc/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "PROTOCOL_VERSION",
        "pub enum ClientMessage",
        "pub enum ServerMessage",
        "pub struct PaneAttached",
        "pub struct PaneMeta",
        "pub enum PaneSpawnSpec",
    ):
        if marker not in ipc:
            fail(f"iteration-156 contract: IPC marker lost ({marker!r})")

    client = (ROOT / "crates/nexus-client/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "pub fn connect_or_spawn",
        "pub fn connect_to",
        "pub fn attach_or_create",
        "pub fn kill_all",
        "SessionBackendKind::Daemon",
        "pub fn close",
        "pub fn start_global",
        "pub fn stop_global",
        "pub fn restart_global",
        "pub fn reconnect_global",
    ):
        if marker not in client:
            fail(f"iteration-156 contract: client marker lost ({marker!r})")

    paths = (ROOT / "crates/nexus-ipc/src/paths.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "runtime_endpoint_directory",
        'join("d.sock")',
        "endpoint_directory",
    ):
        if marker not in paths:
            fail(f"iteration-156 contract: short socket path marker lost ({marker!r})")

    daemon = (ROOT / "crates/nexus-daemon/src/main.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "ShutdownMode::KillAll",
        "install_default",
        "idle_timeout",
        "PaneFrame",
        "PaneSnapshot",
    ):
        if marker not in daemon:
            fail(f"iteration-156 contract: daemon marker lost ({marker!r})")

    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "fn spawn_pane_io",
        "SessionBackend",
        "pub fn pane_key",
        "PaneSpawnSpec::LocalShell",
    ):
        if marker not in pane:
            fail(f"iteration-156 contract: pane backend marker lost ({marker!r})")

    activity = (ROOT / "crates/nexus-activity/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "pub pane_key: String",
        'skip_serializing_if = "String::is_empty"',
    ):
        if marker not in activity:
            fail(
                f"iteration-156 contract: pane identity persistence marker lost ({marker!r})"
            )

    app = (ROOT / "crates/nexus-app/src/main.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in ("QuitAndKillBackground", "initialize_global", "stop_global(true)"):
        if marker not in app:
            fail(f"iteration-156 contract: app lifecycle marker lost ({marker!r})")

    packaging = (ROOT / "scripts/package-macos.sh").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in ("build -p nexus-daemon", "MacOS/nexus-daemon"):
        if marker not in packaging:
            fail(f"iteration-156 contract: daemon packaging marker lost ({marker!r})")

    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "BackgroundSessionsStatus",
        "pending_background_command",
    ):
        if marker not in workspace:
            fail(f"iteration-156 contract: lifecycle control marker lost ({marker!r})")

    actions = (ROOT / "crates/nexus-ui/src/actions.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "background-sessions-status",
        "start-background-sessions",
        "stop-background-sessions",
        "restart-background-sessions",
        "reconnect-background-sessions",
    ):
        if marker not in actions:
            fail(f"iteration-156 contract: palette control marker lost ({marker!r})")

    visual = (ROOT / "scripts/visual_test.py").read_text(
        encoding="utf-8", errors="replace"
    )
    if "def stop_daemon" not in visual:
        fail("iteration-156 contract: visual harness must stop the isolated daemon")


def iteration_156a_contracts() -> None:
    """Guard the 156A CLI: thin client, read-only capture/watch, target and PATH contracts."""

    cli = ROOT / "crates/nexus-cli"
    for name in ("Cargo.toml", "src/main.rs", "src/target.rs", "src/commands/mod.rs"):
        if not (cli / name).is_file():
            fail(f"iteration-156A contract: missing CLI file crates/nexus-cli/{name}")

    manifest = (cli / "Cargo.toml").read_text(encoding="utf-8", errors="replace")
    for forbidden in ("nexus-ui", "gpui"):
        if forbidden in manifest:
            fail(
                f"iteration-156A contract: the CLI must stay a thin client (found {forbidden!r})"
            )

    main = (cli / "src/main.rs").read_text(encoding="utf-8", errors="replace")
    whoami = (cli / "src/commands/whoami.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        '"nexus"',
        "Whoami",
        "Capture",
        "Wait",
        "Events",
        "Completion",
        "NEXUS_PANE_KEY",
    ):
        if marker not in main and marker not in whoami:
            fail(f"iteration-156A contract: CLI marker lost ({marker!r})")

    ipc = (ROOT / "crates/nexus-ipc/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "pub struct PaneCapture",
        "Subscribe {",
        "CapturePane {",
        "WaitPane {",
        "Capture(Box<PaneCapture>)",
    ):
        if marker not in ipc:
            fail(f"iteration-156A contract: IPC marker lost ({marker!r})")

    client = (ROOT / "crates/nexus-client/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "connect_to_as",
        "take_events",
        "pub fn subscribe",
        "pub fn capture_pane",
        "pub fn wait_pane",
        "pub fn submit",
        "pub fn write_raw",
        "pub fn set_pane_meta",
    ):
        if marker not in client:
            fail(f"iteration-156A contract: client marker lost ({marker!r})")

    daemon = (ROOT / "crates/nexus-daemon/src/main.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "Request::Subscribe",
        "Request::CapturePane",
        "Request::WaitPane",
        "last_exit",
        "NEXUS_BIN_DIR",
        "NEXUS_TAB_ID",
        '"PATH"',
    ):
        if marker not in daemon:
            fail(f"iteration-156A contract: daemon marker lost ({marker!r})")

    packaging = (ROOT / "scripts/package-macos.sh").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "build -p nexus-cli",
        "MacOS/nexus",
        "SERVER_APP/Contents/MacOS/nexus",
    ):
        if marker not in packaging:
            fail(f"iteration-156A contract: CLI packaging marker lost ({marker!r})")

    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "workspace_meta: PaneMeta",
        "pub fn set_workspace_session",
        "publish_meta_async",
    ):
        if marker not in pane:
            fail(
                f"iteration-156A contract: pane session metadata marker lost ({marker!r})"
            )

    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in ("session_meta_signature", "publish_session_metadata"):
        if marker not in workspace:
            fail(
                f"iteration-156A contract: workspace session publication marker lost ({marker!r})"
            )

    app = (ROOT / "crates/nexus-app/src/main.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    if "cli_path::spawn_install" not in app:
        fail("iteration-156A contract: app no longer publishes the CLI in PATH")

    for adr in (
        "docs/adr/0049-nexus-cli-thin-client.md",
        "docs/adr/0050-layout-ownership-before-cli-mutation.md",
    ):
        if not (ROOT / adr).is_file():
            fail(f"iteration-156A contract: missing decision record {adr}")

    for worklog in (
        "docs/working/nexus-terminal-iteration-156B-working.md",
        "docs/working/nexus-terminal-iteration-156C-working.md",
    ):
        if not (ROOT / worklog).is_file():
            fail(f"iteration-156A contract: missing follow-up worklog {worklog}")

    cli_path = (ROOT / "crates/nexus-app/src/cli_path.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (".local", 'join("bin")', "symlink"):
        if marker not in cli_path:
            fail(f"iteration-156A contract: PATH installer marker lost ({marker!r})")

    ci = (ROOT / ".github/workflows/ci.yml").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in ("cli-portable", "check -p nexus-cli --all-targets"):
        if marker not in ci:
            fail(
                f"iteration-156A contract: cross-platform CLI CI marker lost ({marker!r})"
            )

    cli_daemon_test = (cli / "tests/cli_daemon.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    # 156FG made the daemon and CLI native on Windows, so the CLI daemon e2e test must run on
    # every supported OS. It used to be Unix-gated; keep it from regressing back to a Unix-only
    # test that would hide Windows breakage.
    if "#![cfg(unix)]" in cli_daemon_test:
        fail(
            "iteration-156A contract: the CLI daemon e2e test must run on every supported OS"
        )
    for marker in ("powershell", "cfg(windows)", "NEXUS_DATA_DIR"):
        if marker not in cli_daemon_test:
            fail(
                f"iteration-156A contract: cross-platform CLI daemon test marker lost ({marker!r})"
            )


def iteration_156c_lifecycle_contracts() -> None:
    """Guard the version-independent lifecycle path and the local/remote update surface."""

    ipc = (ROOT / "crates/nexus-ipc/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "CONTROL_API_VERSION",
        "pub enum ControlAction",
        "ShutdownIfIdle",
        "Control(ControlReply)",
    ):
        if marker not in ipc:
            fail(f"iteration-156C lifecycle contract: IPC marker lost ({marker!r})")

    daemon = (ROOT / "crates/nexus-daemon/src/main.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "ClientMessage::Control",
        "fn handle_control",
        '"--exit-empty"',
        "NEXUS_DAEMON_PROTOCOL_OVERRIDE",
    ):
        if marker not in daemon:
            fail(f"iteration-156C lifecycle contract: daemon marker lost ({marker!r})")

    client = (ROOT / "crates/nexus-client/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "pub fn connect_or_spawn_for_app",
        "pub fn inspect_daemon",
        "pub fn stop_daemon",
        "pub fn control_daemon",
        "LEGACY_MAX_PROTOCOL",
        "StalePolicy::ReplaceOutdated",
    ):
        if marker not in client:
            fail(f"iteration-156C lifecycle contract: client marker lost ({marker!r})")

    keymap = (ROOT / "crates/nexus-ui/src/keymap.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "pub struct CustomAction",
        "pub fn run_custom_action(",
    ):
        if marker not in keymap:
            fail(f"iteration-165 contract: keymap marker lost ({marker!r})")

    config = (ROOT / "crates/nexus-config/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "pub struct LuaAction",
        "pub fn run_action(",
        'nexus.set("action", action)',
        'nexus.set("invoke", invoke)',
    ):
        if marker not in config:
            fail(f"iteration-165 contract: nexus-config marker lost ({marker!r})")

    remote = (ROOT / "crates/nexus-client/src/remote.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "HelperUpdatePolicy",
        "pub fn update_remote_helper",
        "pub fn spawn_remote_helper_updater",
        "fn sha256_file",
    ):
        if marker not in remote:
            fail(
                f"iteration-156C lifecycle contract: helper update marker lost ({marker!r})"
            )

    cli_main = (ROOT / "crates/nexus-cli/src/main.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in ("ServerCommand::Restart", "if_idle", "ServerCommand::Update"):
        if marker not in cli_main:
            fail(f"iteration-156C lifecycle contract: CLI marker lost ({marker!r})")

    server = (ROOT / "crates/nexus-cli/src/commands/server.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "pub fn update(",
        "nexus_client::update_remote_helper",
        "pub fn restart(",
    ):
        if marker not in server:
            fail(
                f"iteration-156C lifecycle contract: server command marker lost ({marker!r})"
            )

    app = (ROOT / "crates/nexus-app/src/main.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    if "spawn_remote_helper_updater" not in app:
        fail(
            "iteration-156C lifecycle contract: the app no longer starts the helper updater"
        )

    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    if "inspect_local_daemon" not in workspace:
        fail(
            "iteration-156C lifecycle contract: Background Sessions stopped reporting old daemons"
        )

    worklog = (
        ROOT / "docs/working/nexus-terminal-iteration-156C-working.md"
    ).read_text(encoding="utf-8", errors="replace")
    for marker in ("C-D11", "C-D17", "CONTROL_API_VERSION"):
        if marker not in worklog:
            fail(f"iteration-156C lifecycle contract: worklog marker lost ({marker!r})")

    if not (ROOT / "docs/adr/0055-daemon-and-helper-updates.md").is_file():
        fail("iteration-156C lifecycle contract: missing ADR-0055")


def iteration_154_contracts() -> None:
    """Guard the Rex-feel pass: line scrolling, the theme data file, and the settings screens."""
    config = (ROOT / "crates/nexus-domain/src/config.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "pub enum ScrollMode",
        "scroll_mode",
        "NEXUS_SCROLL_MODE",
        "pub enum AppearanceMode",
        "appearance_mode",
        "dark_theme",
        "light_theme",
    ):
        if marker not in config:
            fail(f"iteration-154 contract: config marker lost ({marker!r})")

    theme = (ROOT / "crates/nexus-domain/src/theme.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "include_str!",
        "nexus-terminal-themes/1",
        '"merino-dark"',
        '"merino-light"',
        "pub fn theme_list",
        "pub fn theme_by_key",
        "pub fn set_active_theme_key",
    ):
        if marker not in theme:
            fail(f"iteration-154 contract: theme registry marker lost ({marker!r})")

    theme_data = json.loads(
        (ROOT / "assets/themes/nexus-themes.json").read_text(
            encoding="utf-8", errors="replace"
        )
    )
    if theme_data.get("schema") != "nexus-terminal-themes/1":
        fail("iteration-154 contract: theme data schema changed")
    entries = theme_data.get("themes", [])
    legacy = {"nexus-eva-dim", "horizon", "horizon-bright"}
    rex = [entry for entry in entries if entry.get("key") not in legacy]
    if len(rex) != 41:
        fail(f"iteration-154 contract: expected 41 Rex themes, found {len(rex)}")
    keys = {entry.get("key") for entry in entries}
    missing_legacy = legacy - keys
    if missing_legacy:
        fail(
            f"iteration-154 contract: compatibility palettes lost ({sorted(missing_legacy)!r})"
        )
    for entry in entries:
        if entry.get("appearance") not in {"dark", "light"}:
            fail(
                f"iteration-154 contract: theme {entry.get('key')!r} has no appearance"
            )
        if len(entry.get("terminal", {}).get("ansi", [])) != 16:
            fail(
                f"iteration-154 contract: theme {entry.get('key')!r} lost its 16 ANSI colors"
            )
        if not entry.get("ui"):
            fail(
                f"iteration-154 contract: theme {entry.get('key')!r} lost its UI tokens"
            )

    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "line_scroll_step",
        "handle_line_wheel",
        "line_scroll_remainder",
        "snap_scroll_offset",
        "terminal_scene_viewport_bottom",
        "TIMELINE_BOTTOM_AIR_ROWS",
        "schedule_row_snap",
        "timeline_chrome_height",
        "timeline_row_span",
        "normalize_terminal_row_height",
        "TIMELINE_BLOCK_HEADER_STATUS_ROWS",
        "TIMELINE_BLOCK_COMMAND_GAP_ROWS",
        "set_follow_mode",
        "is_following_tail",
        "pause_following_tail",
    ):
        if marker not in pane:
            fail(f"iteration-154 contract: line scrolling marker lost ({marker!r})")

    ghostty = (ROOT / "crates/nexus-session/src/ghostty_surface.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "floor_absolute_line",
        "trust_damage_rows",
        "scrolling_output_never_steals_rows_above_the_command",
    ):
        if marker not in ghostty:
            fail(
                f"iteration-154 contract: running-block extent marker lost ({marker!r})"
            )

    terminal_surface = (
        ROOT / "crates/nexus-session/src/terminal_surface.rs"
    ).read_text(encoding="utf-8", errors="replace")
    for marker in (
        "scrolled > 0 || damage_full",
        "!damage_full && scrolled == 0",
    ):
        if marker not in terminal_surface:
            fail(f"iteration-154 contract: alacritty extent guard lost ({marker!r})")

    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "render_theme_rail",
        "theme-rail-dark",
        "theme-rail-light",
        "render_terminal_typography",
        "appearance_mode_card",
        "appearance_mode_preview",
        "SettingsSection::Themes =>",
        "settings_section_icon",
        'if force_classic {',
        'nexus_i18n::tr("Classic")',
        'nexus_i18n::tr("Blocks")',
    ):
        if marker not in workspace:
            fail(f"iteration-154 contract: settings marker lost ({marker!r})")

    icons = sorted((ROOT / "crates/nexus-ui/assets/icons").glob("settings-*.svg"))
    if len(icons) != 12:
        fail(f"iteration-154 contract: expected 12 settings icons, found {len(icons)}")
    for icon in icons:
        if "<svg" not in icon.read_text(encoding="utf-8", errors="replace"):
            fail(f"iteration-154 contract: {icon.relative_to(ROOT)} is not an SVG")


def rust_source_sanity() -> None:
    unfinished = re.compile(
        r"\b(?:todo|unimplemented)!\s*\(|panic!\s*\(\s*\"not implemented", re.I
    )
    rust_paths = [
        *sorted((ROOT / "crates").rglob("*.rs")),
        *sorted((ROOT / "tools").rglob("*.rs")),
    ]
    for path in rust_paths:
        text = path.read_text(encoding="utf-8", errors="replace")
        if "\x00" in text:
            fail(f"{path.relative_to(ROOT)} contains a NUL byte")
        if unfinished.search(text):
            fail(f"{path.relative_to(ROOT)} contains unfinished implementation macro")
        check_balanced_rust(path, text)


def check_balanced_rust(path: Path, text: str) -> None:
    """Lightweight delimiter scan aware of comments and Rust string forms."""
    stack: list[tuple[str, int]] = []
    i = 0
    line = 1
    pairs = {")": "(", "]": "[", "}": "{"}
    while i < len(text):
        char = text[i]
        next_char = text[i + 1] if i + 1 < len(text) else ""
        if char == "\n":
            line += 1
            i += 1
            continue
        if char == "/" and next_char == "/":
            newline = text.find("\n", i + 2)
            i = len(text) if newline < 0 else newline
            continue
        if char == "/" and next_char == "*":
            depth = 1
            i += 2
            while i < len(text) and depth:
                if text.startswith("/*", i):
                    depth += 1
                    i += 2
                elif text.startswith("*/", i):
                    depth -= 1
                    i += 2
                else:
                    if text[i] == "\n":
                        line += 1
                    i += 1
            if depth:
                fail(f"{path.relative_to(ROOT)}:{line}: unterminated block comment")
            continue
        raw_start = None
        if text.startswith(("br", "rb"), i):
            raw_start = i + 2
        elif char == "r":
            raw_start = i + 1
        if raw_start is not None:
            cursor = raw_start
            hashes = 0
            while cursor < len(text) and text[cursor] == "#":
                hashes += 1
                cursor += 1
            if cursor < len(text) and text[cursor] == '"':
                terminator = '"' + "#" * hashes
                end = text.find(terminator, cursor + 1)
                if end < 0:
                    fail(f"{path.relative_to(ROOT)}:{line}: unterminated raw string")
                    return
                line += text[cursor + 1 : end].count("\n")
                i = end + len(terminator)
                continue
        if char == '"' or (char == "b" and next_char == '"'):
            if char == "b":
                i += 1
            i += 1
            while i < len(text):
                if text[i] == "\\":
                    i += 2
                elif text[i] == '"':
                    i += 1
                    break
                else:
                    if text[i] == "\n":
                        line += 1
                    i += 1
            else:
                fail(f"{path.relative_to(ROOT)}:{line}: unterminated string")
            continue
        if char == "'":
            # A char literal is only a char literal when the whole literal matches right here:
            # `'x'`, `'\n'`, `'\u{1f600}'`. Anything else — a lifetime (`'static`) or an
            # apostrophe — must be skipped as a single character instead of being scanned to the
            # end of the line, which is how non-ASCII literals like `'…'` and `'⎰'` used to poison
            # the rest of the file with phantom imbalances.
            literal = CHAR_LITERAL.match(text, i)
            if literal is not None:
                i = literal.end()
                continue
            i += 1
            continue
        if char in "([{":
            stack.append((char, line))
        elif char in ")]}" and (not stack or stack[-1][0] != pairs[char]):
            fail(f"{path.relative_to(ROOT)}:{line}: unmatched {char}")
        elif char in ")]}":
            stack.pop()
        i += 1
    for char, opened_line in stack:
        fail(f"{path.relative_to(ROOT)}:{opened_line}: unclosed {char}")


def terminal_core_contract() -> None:
    try:
        root_manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        ui_manifest = tomllib.loads(
            (ROOT / "crates/nexus-ui/Cargo.toml").read_text(encoding="utf-8")
        )
    except Exception as error:  # noqa: BLE001
        fail(f"terminal-core contract could not parse manifests: {error}")
        return

    workspace_dependencies = root_manifest.get("workspace", {}).get("dependencies", {})
    for dependency in ("alacritty_terminal",):
        if dependency not in workspace_dependencies:
            fail(f"terminal-core contract: missing workspace dependency {dependency}")

    # Iteration 142: the PTY key/mouse encoders are Nexus modules, not the `gpui-terminal` crate.
    # That crate is published only against `gpui 0.2.2`; keeping it would compile a second,
    # unusable copy of the framework (ADR-0033). The contract is that the encoders still exist and
    # are the single owner of that wire format, not which crate ships them.
    ui_dependencies = ui_manifest.get("dependencies", {})
    if "gpui-terminal" in ui_dependencies or "gpui-terminal" in workspace_dependencies:
        fail(
            "terminal-core contract: gpui-terminal must not return (it targets gpui 0.2.2)"
        )
    ui_lib = (ROOT / "crates/nexus-ui/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for module in ("terminal_keys", "terminal_mouse"):
        if f"mod {module};" not in ui_lib:
            fail(
                f"terminal-core contract: nexus-ui must own the {module} encoder module"
            )

    pane_source = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    session_source = (ROOT / "crates/nexus-session/src/session.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    surface_source = (ROOT / "crates/nexus-session/src/terminal_surface.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    # Iteration 156 moved the pane field to `PaneSurface`, whose `Local` variant still wraps the
    # authoritative `TerminalSurfaceHandle`; the remote variant mirrors daemon frames.
    if "PaneSurface" not in pane_source:
        fail(
            "terminal-core contract: pane adapter no longer consumes the authoritative terminal surface"
        )
    # Iteration 143 routes construction through `new_budgeted_with_writer` so the process-wide
    # cell budget is claimed at creation; the contract is still a single authoritative surface.
    constructs_surface = (
        "TerminalSurfaceHandle::new_with_writer" in session_source
        or "TerminalSurfaceHandle::new_budgeted_with_writer" in session_source
    )
    if not constructs_surface:
        fail(
            "terminal-core contract: session no longer constructs one authoritative terminal surface"
        )
    # The chunk must reach exactly one `Term` through exactly one parser. Iteration 140 feeds it line
    # by line (`advance_observing_scroll`) so the scroll can be measured where each line feed applies;
    # the bytes still go through a single `Processor::advance` call chain and no second emulator is
    # involved, so both spellings satisfy the contract.
    applies_chunk = (
        "parser.advance(term, bytes)" in surface_source
        # Iteration 144 added the live capture sinks after the byte slice, so the call may now span
        # several lines and carry more arguments; the leading `term, parser, bytes` stays the
        # contract.
        or re.search(
            r"advance_observing_scroll\(\s*term,\s*parser,\s*bytes\b", surface_source
        )
        is not None
    )
    if "Term<SurfaceEvents>" not in surface_source or not applies_chunk:
        fail(
            "terminal-core contract: authoritative alacritty terminal surface is incomplete"
        )
    if "TerminalView::new(" in pane_source:
        fail(
            "terminal-core contract: a second gpui-terminal TerminalView must not be constructed"
        )

    projection_docs = (ROOT / "crates/nexus-terminal/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    if "extracts only presentation-safe semantic metadata" not in projection_docs:
        fail(
            "terminal-core contract: semantic projection boundary is no longer documented"
        )


def iteration_17_contracts() -> None:
    """Guard the file-backed infrastructure and project-workspace boundaries."""
    try:
        root_manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        ssh_manifest = tomllib.loads(
            (ROOT / "crates/nexus-ssh/Cargo.toml").read_text(encoding="utf-8")
        )
        ui_manifest = tomllib.loads(
            (ROOT / "crates/nexus-ui/Cargo.toml").read_text(encoding="utf-8")
        )
    except Exception as error:  # noqa: BLE001
        fail(f"iteration-17 contract could not parse manifests: {error}")
        return

    members = set(root_manifest.get("workspace", {}).get("members", []))
    if "crates/nexus-project-workspace" not in members:
        fail(
            "iteration-17 contract: project workspace crate is missing from the Cargo workspace"
        )

    project_dependency = ui_manifest.get("dependencies", {}).get(
        "nexus-project-workspace"
    )
    if not (
        isinstance(project_dependency, dict)
        and project_dependency.get("path") == "../nexus-project-workspace"
    ):
        fail(
            "iteration-17 contract: nexus-ui must use the local project-workspace crate"
        )

    ssh_toml = ssh_manifest.get("dependencies", {}).get("toml")
    if not (isinstance(ssh_toml, dict) and ssh_toml.get("workspace") is True):
        fail(
            "iteration-17 contract: file-backed SSH storage must depend on workspace TOML"
        )

    store = (ROOT / "crates/nexus-ssh/src/store.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    host_file = store.split("struct HostFile", 1)[-1].split("impl HostFile", 1)[0]
    if "keychain_ref" in host_file:
        fail("iteration-17 contract: HostFile must not serialize keychain references")
    for marker in (
        "nexus.workspace.toml",
        ".host.toml",
        "atomic_write_toml",
        "workspace-bindings",
    ):
        if marker not in store:
            fail(
                f"iteration-17 contract: SSH file store lost required marker {marker!r}"
            )

    workspace_service = (
        ROOT / "crates/nexus-project-workspace/src/service.rs"
    ).read_text(encoding="utf-8", errors="replace")
    workspace_env = (
        ROOT / "crates/nexus-project-workspace/src/environment.rs"
    ).read_text(encoding="utf-8", errors="replace")
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    history = (ROOT / "crates/nexus-history/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    profile = (ROOT / "crates/nexus-session/src/profile.rs").read_text(
        encoding="utf-8", errors="replace"
    )

    for marker in (
        ".nexus/workspace.toml",
        "WorkspaceTrustState",
        "build_restricted_entry_session",
    ):
        if marker not in workspace_service:
            fail(
                f"iteration-17 contract: project workspace service lost required marker {marker!r}"
            )
    if (
        "NEXUS_WORKSPACE_INIT_CMD" in workspace_service
        or 'Command::new("eval")' in workspace_service
    ):
        fail(
            "iteration-17 contract: project bootstrap must not use hidden environment eval"
        )
    for marker in ("${workspaceRoot}", "${env:", "cycle detected", "secret binding"):
        if marker not in workspace_env:
            fail(
                f"iteration-17 contract: safe environment resolver lost required marker {marker!r}"
            )
    for marker in ("CommandSource::WorkspaceBootstrap", "queue_submit_with_source"):
        if marker not in pane:
            fail(
                f"iteration-17 contract: workspace startup lost normal block submission marker {marker!r}"
            )
    for marker in (
        "project_workspace_id",
        "session_template_id",
        "workspace_generation",
    ):
        if marker not in history:
            fail(
                f"iteration-17 contract: history schema lost workspace field {marker!r}"
            )
    if "environment_remove" not in profile or "env_remove" not in profile:
        fail(
            "iteration-17 contract: session environment unsets are not wired to the process builder"
        )


def iteration_18_contracts() -> None:
    """Guard the unified resource sidebar and scoped SFTP file-drop MVP."""
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    actions = (ROOT / "crates/nexus-ui/src/actions.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    project_service = (
        ROOT / "crates/nexus-project-workspace/src/service.rs"
    ).read_text(encoding="utf-8", errors="replace")
    project_registry = (
        ROOT / "crates/nexus-project-workspace/src/registry.rs"
    ).read_text(encoding="utf-8", errors="replace")

    for marker in (
        "enum SidePanelSection",
        "render_side_panel",
        "render_project_workspace_panel",
        "side-panel-workspaces",
        "side-panel-ssh",
        "Open configuration file",
        "Delete workspace",
    ):
        if marker not in workspace:
            fail(f"iteration-18 contract: unified side panel lost marker {marker!r}")
    # Iteration 148 moved the side panel's header toggle to the palette; the panel itself and
    # the toggle command must both stay reachable.
    actions = (ROOT / "crates/nexus-ui/src/actions.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    if '"toggle-side-panel"' not in actions or "ToggleSidePanel" not in workspace:
        fail(
            "iteration-18/148 contract: side panel toggle is no longer reachable from the palette"
        )

    if "session_launcher_open" in workspace or "render_session_launcher" in workspace:
        fail(
            "iteration-18 contract: project workspaces regressed to the modal launcher"
        )

    for marker in (
        "ExternalPaths",
        "sftp-file-drop-target",
        "queue_dropped_uploads",
        "SidePanelSection::Ssh",
    ):
        if marker not in workspace:
            fail(f"iteration-18 contract: scoped SFTP drop lost marker {marker!r}")

    for marker in ("ssh_editing_host", "begin_edit_ssh_host", "Save changes"):
        if marker not in workspace:
            fail(
                f"iteration-18 contract: SSH file-backed editing lost marker {marker!r}"
            )

    if "ToggleSidePanel" not in actions or "ToggleSshManager" in actions:
        fail(
            "iteration-18 contract: sidebar action is not the generic ToggleSidePanel action"
        )
    if 'KeyBinding::new("cmd-shift-n", OpenSessionLauncher' not in actions:
        fail(
            "iteration-18 contract: workspace shortcut no longer opens the workspace panel"
        )

    if "pub fn forget(" not in project_service:
        fail(
            "iteration-18 contract: project workspace service cannot forget a local registry row"
        )
    if "DELETE FROM project_workspace_registry" not in project_registry:
        fail(
            "iteration-18 contract: project workspace forget must delete only the registry row"
        )


def iteration_19_contracts() -> None:
    """Guard the editor/output ergonomics and Remote Edit Phase A MVP."""
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    syntax = (ROOT / "crates/nexus-intelligence/src/syntax.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    targets = (ROOT / "crates/nexus-intelligence/src/output_target.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    ergonomics = (ROOT / "crates/nexus-ergonomics/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    ssh_service = (ROOT / "crates/nexus-ssh/src/service.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    ssh_model = (ROOT / "crates/nexus-ssh/src/model.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    project_model = (ROOT / "crates/nexus-project-workspace/src/model.rs").read_text(
        encoding="utf-8", errors="replace"
    )

    ssh_tab = workspace.find('"side-panel-ssh"')
    workspace_tab = workspace.find('"side-panel-workspaces"')
    if ssh_tab < 0 or workspace_tab < 0 or ssh_tab > workspace_tab:
        fail("iteration-19 contract: SSH must be the first side-panel section")
    for marker in (
        "side_panel_ssh_icon",
        "side_panel_workspace_icon",
        ".overflow_y_scrollbar()",
        "SidePanelSection::Ssh",
    ):
        if marker not in workspace:
            fail(f"iteration-19 contract: side panel lost marker {marker!r}")
    if '"⚡"' in workspace or '"▦"' in workspace:
        fail(
            "iteration-19 contract: side-panel tabs must use native icons, not emoji glyphs"
        )

    for marker in (
        "exact_uri_target",
        "extract_output_targets",
        "uri_scheme_allowed",
        "OutputTargetKind::Path",
    ):
        if marker not in targets:
            fail(
                f"iteration-19 contract: output target foundation lost marker {marker!r}"
            )
    for marker in (
        "event.modifiers.platform",
        "activate_output_target",
        "block.cwd_before",
        "start_remote_edit",
        "timeline_selection.is_none()",
        "open-output-target",
        "copy-output-target",
    ):
        if marker not in pane:
            fail(
                f"iteration-19 contract: Cmd+Hover/OpenTarget flow lost marker {marker!r}"
            )

    for marker in (
        "pub fn command_tokens",
        '"sudo"',
        '"env"',
        '"nohup"',
        "CommandTokenState::Dynamic",
    ):
        if marker not in syntax:
            fail(
                f"iteration-19 contract: conservative command resolver lost marker {marker!r}"
            )
    for marker in (
        "command_decorations_for_environment",
        "environment_path_caches",
        "refresh_environment_path_cache",
        "CommandValidityState::Missing",
    ):
        if marker not in ergonomics:
            fail(f"iteration-19 contract: command catalog lost marker {marker!r}")
    for marker in ("environment_digest", "path_environment"):
        if marker not in project_model:
            fail(
                f"iteration-19 contract: workspace PATH isolation lost marker {marker!r}"
            )

    for marker in (
        "RemoteEditSnapshot",
        "RemoteEditState",
        "StartRemoteEdit",
        "SftpClient::connect",
        "remote file changed since download",
        "secure_remote_edit_file",
        "validate_remote_edit_file_type",
    ):
        source = (
            ssh_model
            if marker in ("RemoteEditSnapshot", "RemoteEditState")
            else ssh_service
        )
        if marker not in source:
            fail(f"iteration-19 contract: Remote Edit Phase A lost marker {marker!r}")
    remote_edit_section = ssh_service.split("fn run_remote_edit", 1)[-1]
    if "scp" in remote_edit_section.lower():
        fail(
            "iteration-19 contract: Remote Edit must reuse SFTP and must not add an SCP path"
        )


def iteration_20_contracts() -> None:
    """Guard focus-scoped selection, bounded multiline input and sidebar overflow."""
    actions = (ROOT / "crates/nexus-ui/src/actions.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )

    for marker in (
        'id("ssh-side-panel-scroll")',
        'id("project-workspace-side-panel-scroll")',
        ".overflow_y_scrollbar()",
    ):
        if marker not in workspace:
            fail(f"iteration-20 contract: sidebar overflow lost marker {marker!r}")

    for marker in (
        'KeyBinding::new("ctrl-a", InputSelectAll, Some("NexusPrompt && Input"))',
        'KeyBinding::new("cmd-a", InputSelectAll, Some("NexusPrompt && Input"))',
    ):
        if marker not in actions:
            fail(
                f"iteration-20 contract: composer Select All routing lost marker {marker!r}"
            )

    for marker in (
        "composer_focused: bool",
        "pub fn clear_focused_block",
        "if self.composer_focused",
        "history_display_command",
        ".trim_matches('\\n')",
    ):
        if marker not in pane:
            fail(f"iteration-20 contract: pane ergonomics lost marker {marker!r}")

    old_fixed_rows = (
        "const COMPOSER_MAX_ROWS: usize = 3;" in pane
        and ".rows(COMPOSER_MAX_ROWS)" in pane
    )
    native_auto_grow = (
        ".auto_grow(" in pane
        and "composer_auto_grow_max_rows(" in pane
        and ".soft_wrap(true)" in pane
        and "nexus_visual_rows" in pane
    )
    if not (old_fixed_rows or native_auto_grow):
        fail("iteration-20 contract: composer lost bounded multiline row ownership")

    if "echo alpha beta gamma" in pane:
        fail(
            "iteration-20 contract: multiline history must not be flattened into one line"
        )


def iteration_21_contracts() -> None:
    """Guard read-only Git Review, pure mascot projection and native Ask/Analyze AI."""
    try:
        root_manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        ui_manifest = tomllib.loads(
            (ROOT / "crates/nexus-ui/Cargo.toml").read_text(encoding="utf-8")
        )
    except Exception as error:  # noqa: BLE001
        fail(f"iteration-21 contract could not parse manifests: {error}")
        return

    members = set(root_manifest.get("workspace", {}).get("members", []))
    for member in ("crates/nexus-git-review", "crates/nexus-mascot", "crates/nexus-ai"):
        if member not in members:
            fail(f"iteration-21 contract: missing Cargo workspace member {member}")

    ui_dependencies = ui_manifest.get("dependencies", {})
    for name in ("nexus-git-review", "nexus-mascot", "nexus-ai"):
        dependency = ui_dependencies.get(name)
        if not (
            isinstance(dependency, dict) and dependency.get("path") == f"../{name}"
        ):
            fail(f"iteration-21 contract: nexus-ui must use local {name}")

    git_review = (ROOT / "crates/nexus-git-review/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        '"--no-ext-diff"',
        '"GIT_TERMINAL_PROMPT", "0"',
        '"GIT_OPTIONAL_LOCKS", "0"',
        "parse_unified_diff",
        "synthesize_untracked",
        "decorate_word_changes",
    ):
        if marker not in git_review:
            fail(f"iteration-21 contract: Git Review lost marker {marker!r}")
    for forbidden in (
        "git2::",
        "libgit2",
        'Command::new("sh")',
        'Command::new("bash")',
    ):
        if forbidden in git_review:
            fail(
                f"iteration-21 contract: Git Review contains forbidden path {forbidden!r}"
            )

    mascot = (ROOT / "crates/nexus-mascot/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in ("project_mascot_state", "AppActivitySummary", "AwaitingApproval"):
        if marker not in mascot:
            fail(f"iteration-21 contract: mascot projection lost marker {marker!r}")
    for forbidden in ("std::process", "tokio::", "gpui::"):
        if forbidden in mascot:
            fail(
                f"iteration-21 contract: mascot must remain a pure projection ({forbidden!r})"
            )

    ai = (ROOT / "crates/nexus-ai/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "OpenAiResponses",
        "OpenAiCompatible",
        "AnthropicMessages",
        "PermissionPolicy",
        "compose_context",
        "redact_secrets",
    ):
        if marker not in ai:
            fail(f"iteration-21 contract: native AI foundation lost marker {marker!r}")
    if "KEYCHAIN_SERVICE" not in ai and "CREDENTIAL_STORE_MAGIC" not in ai:
        fail(
            "iteration-21 contract: native AI credential isolation lost both legacy Keychain and protected local-store markers"
        )

    for forbidden in ("Command::new(", "std::fs::write", "tokio::process"):
        if forbidden in ai:
            fail(
                f"iteration-21 contract: AI MVP must not execute commands or write files ({forbidden!r})"
            )

    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "ai_include_latest_block",
        "latest block is opt-in",
        "ensure_mascot_clock",
        "OpenAiPanel",
    ):
        if marker not in workspace:
            fail(f"iteration-21 contract: workspace integration lost marker {marker!r}")
    for marker in ("open_git_review", "render_git_review", "ai_context_snapshot"):
        if marker not in pane:
            fail(f"iteration-21 contract: pane integration lost marker {marker!r}")


def iteration_22_contracts() -> None:
    """Guard the Git Review entry point, mascot assets, settings UX and macOS reopen path."""
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    theme = (ROOT / "crates/nexus-ui/src/theme.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    theme_data = (ROOT / "assets/themes/nexus-themes.json").read_text(
        encoding="utf-8", errors="replace"
    )
    transcript = (ROOT / "crates/nexus-terminal/src/transcript.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    domain_style = (ROOT / "crates/nexus-domain/src/style.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    domain_theme = (ROOT / "crates/nexus-domain/src/theme.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    app = (ROOT / "crates/nexus-app/src/main.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    mascot = (ROOT / "crates/nexus-mascot/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    mascot_asset_path = ROOT / "assets/mascot/nexus-mascot.toml"

    for marker in (
        "show_run_command_placeholder",
        '"Type while shell starts"',
        "GitChangesBadge",
        "open_git_review",
        "Palette::success()",
    ):
        if marker not in pane:
            fail(f"iteration-22 contract: pane UX lost marker {marker!r}")
    if '.placeholder("Run command")' in pane:
        fail(
            "iteration-81 contract: Run command must be an overlay, not Input-owned scrollable placeholder text"
        )

    for marker in (
        "SettingsSection::General",
        '"Window close behavior"',
        "render_mascot",
        "active_command_name",
        '"SSH session"',
        "ssh_title",
        '"assets/mascot/nexus-mascot.toml"',
    ):
        if marker not in workspace:
            fail(f"iteration-22 contract: workspace UX lost marker {marker!r}")

    # Iteration 119 keeps ANSI 0-15 in one domain-level palette so the authoritative
    # alacritty surface, completed transcript and GPUI renderer cannot drift independently.
    # Iteration 148 renamed the literal token into a registry field; the UI accessor delegates.
    if "pub fn pastel_teal" not in theme or "pastel_teal" not in domain_theme:
        fail("iteration-22/47 contract: pastel teal UI token is missing")
    # Iteration 148 moved the literal token values into the domain theme registry; the shared
    # palette now delegates to `active_theme()`. Follow the values across both files so the
    # no-drift guarantee still covers the registry seam.
    for marker in ("pub struct TerminalPalette", "7bad9b", "17e1dc"):
        if (
            marker not in domain_style
            and marker not in domain_theme
            and marker not in theme_data
        ):
            fail(
                f"iteration-22/47/119 contract: shared terminal palette lost marker {marker!r}"
            )
    # 156D moved palette resolution to the client: the transcript must keep the ANSI index as a
    # TerminalColor reference, and the domain resolver owns the shared palette. The transcript test
    # that used to compare resolved RGB now asserts that indices survive parsing.
    if "TerminalColor::indexed" not in transcript:
        fail(
            "iteration-156D contract: transcript no longer preserves ANSI palette indices"
        )
    if "ansi_sgr_keeps_palette_indices_unresolved" not in transcript:
        fail("iteration-156D contract: transcript palette-index test is missing")
    if "TerminalPalette::ansi" not in domain_style:
        fail(
            "iteration-22/47/119 contract: domain palette resolver lost TerminalPalette::ansi"
        )

    for marker in (
        "application.on_reopen",
        "cx.windows().is_empty()",
        "cx.activate(true)",
    ):
        if marker not in app:
            fail(f"iteration-22 contract: macOS reopen path lost marker {marker!r}")

    if not mascot_asset_path.is_file():
        fail("iteration-22 contract: mascot TOML asset is missing")
    else:
        try:
            mascot_asset = tomllib.loads(mascot_asset_path.read_text(encoding="utf-8"))
            states = mascot_asset.get("state", {})
            expected_states = {
                "idle",
                "listening",
                "thinking",
                "working",
                "awaiting_approval",
                "success",
                "warning",
                "error",
                "offline",
            }
            if set(states) != expected_states:
                fail("iteration-22 contract: mascot TOML state set is incomplete")
            idle_frames = states.get("idle", {}).get("frames", [])
            if len(idle_frames) < 3:
                fail("iteration-22 contract: idle mascot must contain breathing frames")
        except Exception as error:  # noqa: BLE001
            fail(f"iteration-22 contract: mascot TOML is invalid: {error}")

    # The breathing clock notifies only when the face actually changes; the comparison was
    # refactored from `current.face != next.face` into `current.face == next.face` + inversion.
    for marker in (
        "mascot_last_state",
        "current.face == next.face",
        "self.mascot_tick",
    ):
        if marker not in workspace:
            fail(
                f"iteration-22 contract: shared mascot breathing clock lost marker {marker!r}"
            )

    for marker in ("include_str!", "frame_hold", "reduced_motion", "ALL_STATES"):
        if marker not in mascot:
            fail(
                f"iteration-22 contract: mascot animation runtime lost marker {marker!r}"
            )


def iteration_23_contracts() -> None:
    """Guard large-diff virtualization and stable prompt/mascot geometry."""
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    ergonomics = (ROOT / "crates/nexus-ergonomics/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    mascot_asset_path = ROOT / "assets/mascot/nexus-mascot.toml"
    fixture_path = ROOT / "scripts/git-review-stress-fixture.py"

    for marker in (
        "UniformListScrollHandle",
        "uniform_list(",
        "Option<Arc<GitReviewSnapshot>>",
        "git_review_render_rows",
        "GIT_DIFF_ROW_HEIGHT",
        "Command is running…",
        "NexusBusyPrompt",
        "Git Review is a full-pane surface",
    ):
        if marker not in pane:
            fail(f"iteration-23 contract: pane lost marker {marker!r}")
    # Iteration 148 removed the composer footer that said this in prose; the pane header now
    # communicates the same contract with a `Running` chip and an `Interrupt` button.
    for marker in ('"Running"', '"Interrupt"', "interrupt_running"):
        if marker not in workspace:
            fail(
                f"iteration-23/148 contract: running pane header lost marker {marker!r}"
            )
    for forbidden in (
        "fn render_git_file_diff",
        "MAX_RENDERED_LINES: usize = 5_000",
        "render_running_footer",
        "git_review_snapshot: Option<GitReviewSnapshot>",
    ):
        if forbidden in pane:
            fail(
                f"iteration-23 contract: non-virtualized/stale UI path returned {forbidden!r}"
            )

    if "snapshot.text.trim().is_empty()" not in ergonomics:
        fail(
            "iteration-23 contract: whitespace-only command validation is not suppressed"
        )
    fixed_mascot_geometry = all(
        marker in workspace
        for marker in (".w(px(66.0))", ".min_w(px(66.0))", ".max_w(px(66.0))")
    )
    scaled_mascot_geometry = all(
        marker in workspace
        for marker in (
            ".w(px(66.0 * zoom))",
            ".min_w(px(66.0 * zoom))",
            ".max_w(px(66.0 * zoom))",
        )
    )
    if not (fixed_mascot_geometry or scaled_mascot_geometry):
        fail("iteration-23 contract: mascot fixed-width geometry lost")
    if ".child(frame.label)" in workspace:
        fail("iteration-23 contract: variable-width mascot state label returned")

    if not fixture_path.is_file():
        fail("iteration-23 contract: Git Review stress fixture is missing")
    if mascot_asset_path.is_file():
        try:
            asset = tomllib.loads(mascot_asset_path.read_text(encoding="utf-8"))
            if asset.get("state", {}).get("idle", {}).get("frame_hold", 0) < 8:
                fail("iteration-23 contract: idle mascot breathing is too fast")
        except Exception:
            pass


def iteration_24_contracts() -> None:
    """Guard restored diff scrolling, PTY key routing and stable startup surfaces."""
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    actions = (ROOT / "crates/nexus-ui/src/actions.rs").read_text(
        encoding="utf-8", errors="replace"
    )

    for marker in (
        "prepare_running_command_surface",
        "handle_busy_composer_key_down",
        "Command is running… Press Ctrl+C to stop",
        "Connecting to terminal",
        "Warming up terminal",
        "ClassicFallbackReady",
    ):
        if marker not in pane:
            fail(f"iteration-24 contract: command/startup UX lost marker {marker!r}")

    if re.search(
        r"track_scroll\(self\.git_review_diff_scroll\.clone\(\)\)"
        r".{0,240}?overflow_hidden\(\)",
        pane,
        flags=re.S,
    ):
        fail(
            "iteration-24 contract: Git Review UniformList must remain the scroll owner"
        )
    if (
        "InterruptRunningCommand" not in actions
        or 'Some("NexusBusyPrompt")' not in actions
    ):
        fail("iteration-24 contract: busy-prompt Ctrl+C action binding is missing")


def iteration_25_contracts() -> None:
    """Guard dual running-command layouts, full PTY input and prompt-fast startup."""
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    config = (ROOT / "crates/nexus-domain/src/config.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    bash = (ROOT / "assets/shell-integration/nexus-bash-integration.bash").read_text(
        encoding="utf-8", errors="replace"
    )
    zsh = (ROOT / "assets/shell-integration/nexus-zsh-integration.zsh").read_text(
        encoding="utf-8", errors="replace"
    )
    profile = (ROOT / "crates/nexus-session/src/profile.rs").read_text(
        encoding="utf-8", errors="replace"
    )

    for marker in (
        "RunningCommandPresentation",
        "PersistentComposer",
        "WarpLike",
        "running_command_presentation",
    ):
        if marker not in config:
            fail(f"iteration-25 contract: running layout config lost marker {marker!r}")
    for marker in (
        "keystroke_to_bytes",
        "TermMode::APP_CURSOR",
        "running_command_status",
        "warp_running_layout_active",
        "WARP_RUNNING_BLOCK_MIN_HEIGHT",
    ):
        if marker not in pane:
            fail(f"iteration-25 contract: PTY/layout flow lost marker {marker!r}")
    # Iteration 148 folded the running status dot and the persistent/PTY status strings into
    # the pane header; the header chip is the only remaining running affordance.
    for marker in ('"Running"', "Palette::success()"):
        if marker not in workspace:
            fail(
                f"iteration-25/148 contract: running pane status affordance lost marker {marker!r}"
            )
    if "running_elapsed_seconds" in pane or "running_status_task" in pane:
        fail(
            "iteration-25 contract: long-lived running surface must remain event-driven"
        )

    for marker in (
        '"Running command layout"',
        '"Pinned command bar"',
        '"Warp-style blocks"',
    ):
        if marker not in workspace:
            fail(f"iteration-25 contract: General settings lost marker {marker!r}")

    if (
        "SHORT_COMMAND_CAPTURE_GRACE" in pane
        or "LOCAL_BOOTSTRAP_FALLBACK_GRACE" in pane
    ):
        fail("iteration-25 contract: automatic timed terminal handoff returned")
    if "integration_timeout_ms: 5_000" not in config:
        fail("iteration-25 contract: managed shell warm-up default is not five seconds")
    for marker in ("MIN_MANAGED_INTEGRATION_WARMUP", "Duration::from_secs(5)"):
        if marker not in profile:
            fail(
                f"iteration-25 contract: managed shell warm-up policy lost marker {marker!r}"
            )
    for shell_name, source in (("bash", bash), ("zsh", zsh)):
        if "__nexus_schedule_catalog_once" not in source:
            fail(
                f"iteration-25 contract: {shell_name} lost deferred shell catalog scheduling"
            )
        prompt_section = (
            source.split("__nexus_prompt_command", 1)[-1]
            if shell_name == "bash"
            else source.split("__nexus_precmd", 1)[-1]
        )
        if "__nexus_emit_catalog_once" in prompt_section:
            fail(
                f"iteration-25 contract: {shell_name} catalog returned to the first-prompt critical path"
            )


def iteration_26_contracts() -> None:
    """Guard pane-owned foreground input and the true Warp block lifecycle."""
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    actions = (ROOT / "crates/nexus-ui/src/actions.rs").read_text(
        encoding="utf-8", errors="replace"
    )

    for marker in (
        "foreground_input_focus",
        ".track_focus(&self.foreground_input_focus)",
        "NexusForegroundProcess NexusBusyPrompt",
        "foreground_input_active_for_mode",
        "active_block_running",
        "foreground_keystroke_bytes",
        "modified_terminal_key_bytes",
        "foreground_paste_bytes",
        "MAX_FOREGROUND_PASTE_BYTES",
        "WARP_RUNNING_BLOCK_MIN_HEIGHT",
        "let footer: Option<AnyElement> = if warp_running",
        "timeline_chrome_height(WARP_RUNNING_BLOCK_MIN_HEIGHT",
        "InteractionMode::AlternateScreenCapture",
    ):
        if marker not in pane:
            fail(f"iteration-26 contract: foreground/Warp flow lost marker {marker!r}")

    if pane.find("if self.foreground_input_active_for_mode(mode)") > pane.find(
        "else if matches!(mode, InteractionMode::NativePrompt)"
    ):
        fail(
            "iteration-26 contract: NativePrompt is checked before foreground PTY ownership"
        )
    if re.search(
        r"let composer_interactive = matches!\(self\.effective_mode\(\), InteractionMode::NativePrompt\)"
        r"(?![\s\S]{0,160}!foreground_input_active)",
        pane,
    ):
        fail(
            "iteration-26 contract: running block can still leave the native composer editable"
        )
    if (
        "SHORT_COMMAND_CAPTURE_GRACE" in pane
        or "Timer::after(Duration::from_secs(1)).await;\n            self.expand_inline_capture"
        in pane
    ):
        fail("iteration-26 contract: timed full-terminal handoff returned")
    if (
        "PasteForegroundInput" not in actions
        or 'Some("NexusForegroundProcess")' not in actions
    ):
        fail("iteration-26 contract: scoped foreground paste action is missing")


def packaging_contracts() -> None:
    """Guard the desktop packages: app, daemon, CLI and the static Linux helper ship together."""

    macos = (ROOT / "scripts/package-macos.sh").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "stage_linux_helper",
        "verify-package.py",
        "codesign --verify --deep --strict",
    ):
        if marker not in macos:
            fail(f"packaging contract: macOS bundle marker lost ({marker!r})")

    windows = (ROOT / "scripts/package-windows.sh").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "build --locked -p nexus-daemon --release --features vt-ghostty",
        "build --locked -p nexus-cli --release",
        "target/release/nexus-daemon.exe",
        "target/release/nexus.exe",
        "stage_linux_helper",
        "verify-package.py",
    ):
        if marker not in windows:
            fail(f"packaging contract: Windows bundle marker lost ({marker!r})")

    linux = (ROOT / "scripts/package-linux.sh").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "build --locked -p nexus-app --release --features vt-ghostty",
        "build --locked -p nexus-daemon --release --features vt-ghostty",
        "build --locked -p nexus-cli --release",
        "nexus-terminal.desktop",
        "verify-package.py",
    ):
        if marker not in linux:
            fail(f"packaging contract: Linux bundle marker lost ({marker!r})")

    helper = (ROOT / "scripts/lib/package.sh").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in ("stage_linux_helper", "build-linux-helper.sh"):
        if marker not in helper:
            fail(f"packaging contract: shared helper marker lost ({marker!r})")

    release = (ROOT / ".github/workflows/release.yml").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "nexus-linux-helper",
        "package-windows.sh",
        "package-linux.sh",
        "Nexus-Terminal-windows-portable.zip",
        "Nexus-Terminal-linux-x86_64.tar.gz",
    ):
        if marker not in release:
            fail(f"packaging contract: release workflow marker lost ({marker!r})")


def required_assets() -> None:
    required = [
        "assets/icons/NexusTerminal.icns",
        "assets/shell-integration/nexus-zsh-integration.zsh",
        "assets/shell-integration/nexus-bash-integration.bash",
        "docs/TZ_ADR_Nexus_Terminal_Block_Architecture_v2.md",
        "docs/TZ_ADR_Nexus_Terminal_Ergonomics_Addendum_v1.md",
        "packaging/macos/Info.plist",
    ]
    for relative in required:
        if not (ROOT / relative).is_file():
            fail(f"missing required asset: {relative}")


def shell_syntax() -> None:
    bash_files = [
        ROOT / "assets/shell-integration/nexus-bash-integration.bash",
        *sorted((ROOT / "scripts").glob("*.sh")),
    ]
    # Resolve bash through PATH rather than letting the OS launch a bare "bash": on Windows the
    # CreateProcess search order reaches System32 first, i.e. the WSL launcher, which cannot read
    # the `D:/...` paths below. `which` yields Git-for-Windows bash there; on macOS/Linux it is the
    # system bash, so behavior is unchanged. `as_posix()` likewise keeps the path readable on
    # Windows (a backslash path collapses to `D:dev...`).
    bash = shutil.which("bash") or "bash"
    for path in bash_files:
        result = subprocess.run(
            [bash, "-n", path.as_posix()], capture_output=True, text=True, check=False
        )
        if result.returncode:
            fail(f"bash -n {path.relative_to(ROOT)}: {result.stderr.strip()}")


def executable_bits() -> None:
    for path in [
        *sorted((ROOT / "scripts").glob("*.sh")),
        *sorted((ROOT / "scripts").glob("*.py")),
    ]:
        if not os.access(path, os.X_OK):
            fail(f"script is not executable: {path.relative_to(ROOT)}")


def iteration_158_contracts() -> None:
    """Iteration 158: the dedicated Settings window and its small-window controls."""
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "struct SettingsWindowRoot",
        "fn open_settings_window",
        "fn render_settings_window",
        "settings_window_enabled_from",
        "NEXUS_SETTINGS_WINDOW",
        'title: Some("Settings".into())',
        "settings-theme-toggle",
        "toggle_light_dark_appearance",
        "with_spring(",
        "schedule_save_config",
        "fn is_settings_window(&self, window: &Window)",
        "handle.window_id() == window.window_handle().window_id()",
        "windows_caption_buttons(zoom)",
    ):
        if marker not in workspace:
            fail(f"iteration-158 contract: settings window marker lost ({marker!r})")
    if 'window_title() == "Settings"' in workspace or 'window_title() != "Settings"' in workspace:
        fail(
            "iteration-158 contract: the Settings window is identified by its title, "
            "but GPUI returns titles only on macOS"
        )

    harness = (ROOT / "scripts/visual_test.py").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        '"--window"',
        'capture_prefix = "settings" if args.window == "settings" else "app"',
        '"--input-window"',
        "settings_captures",
    ):
        if marker not in harness:
            fail(f"iteration-158 contract: harness selector marker lost ({marker!r})")

    app = (ROOT / "crates/nexus-app/src/main.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    if 'MenuItem::action(nexus_i18n::tr("Settings…"), OpenSettings)' not in app:
        fail("iteration-158 contract: macOS Settings… menu item lost")
    if "settings-{index:04}.png" not in app:
        fail("iteration-158 contract: settings self-capture lost")
    if "main_window_id" not in app:
        fail("iteration-158 contract: settings capture/input no longer skips the main window by id")


def iteration_159_contracts() -> None:
    """Iteration 159: localization, settings chords and palette cleanup."""
    catalog = ROOT / "crates" / "nexus-i18n" / "assets" / "locales" / "ru.json"
    if not catalog.exists():
        fail("iteration 159: Russian catalog is missing")
    else:
        try:
            data = json.loads(catalog.read_text(encoding="utf-8"))
        except json.JSONDecodeError as error:
            fail(f"iteration 159: Russian catalog is invalid JSON: {error}")
            data = {}
        if not isinstance(data, dict) or not data:
            fail("iteration 159: Russian catalog must be a non-empty object")
        else:
            for key, value in data.items():
                if not isinstance(value, str) or not value.strip():
                    fail(f"iteration 159: empty Russian translation for {key!r}")
    actions = (ROOT / "crates" / "nexus-ui" / "src" / "actions.rs").read_text(
        encoding="utf-8"
    )
    if 'KeyBinding::new("cmd-comma"' in actions:
        fail("iteration 159: settings binding still uses the invalid cmd-comma chord")
    # The chords live in `settings_entry_bindings()` (registered in two contexts and re-added
    # after a live shortcut override), so check the chord literals rather than one call site.
    for chord in ('"cmd-,"', '"cmd-."'):
        if chord not in actions:
            fail(f"iteration 159: settings binding {chord} is missing")


def iteration_165_contracts() -> None:
    """Iteration 165: Rex-parity chrome, remote host dialog and reflow/capture fixes."""
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    if 'id("open-settings")' in workspace:
        fail("iteration-165 contract: the top-bar Settings button is back")
    if '"../assets/icons/sliders.svg"' in workspace:
        fail("iteration-165 contract: the top-bar sliders glyph is back")
    for marker in (
        # Iteration 166: the pane-header running dot is the activity green; the tab's running
        # activity dot stays accent. The old "same accent" marker asserted the previous rule.
        "// The pane header reports a live command with the",
        "TabActivity::Running => Palette::accent(),",
        # Iteration 166 moved the user colour from the tab outline to the tab icon.
        "fn tab_icon_color",
        "theme-rail-dark-scroll",
        "theme-rail-light-scroll",
        "fn render_remote_add_dialog",
        'id("remote-add-popover")',
        "remote_add_error",
        "RemoteFailureKind::DaemonMissing",
        "fn push_command_toast",
        '"nexus-toast-copy"',
        "↑↓ navigate   ↩ run",
        "fn run_palette_entry",
        "PaletteEntry::Custom",
        "fn custom_action_matches",
        "// A row is a fixed-height item",
    ):
        if marker not in workspace:
            fail(f"iteration-165 contract: workspace marker lost ({marker!r})")
    open_remote_add = workspace.find("fn open_remote_add(")
    if open_remote_add == -1:
        fail("iteration-165 contract: open_remote_add disappeared")
    add_body = workspace[open_remote_add : open_remote_add + 1600]
    if "window.defer(cx" not in add_body:
        fail("iteration-165 contract: the Add Remote Host endpoint is focused too early")

    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(encoding="utf-8", errors="replace")
    for marker in (
        "clip_to_whole_rows",
        "content_bounds.size.height = capture_whole_row_height(",
        "self.open_files(&OpenFiles, window, cx)",
    ):
        if marker not in pane:
            fail(f"iteration-165 contract: pane marker lost ({marker!r})")

    ghostty = (ROOT / "crates/nexus-session/src/ghostty_surface.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "anchor.min_absolute_line = absolute;",
        "carry.truncated_before |= truncated || excess > 0;",
    ):
        if marker not in ghostty:
            fail(f"iteration-165 contract: ghostty reflow marker lost ({marker!r})")

    session = (ROOT / "crates/nexus-session/src/session.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    if "dropped the echoed command rows from a ConPTY block" not in session:
        fail("iteration-165 contract: the ConPTY echoed-command drop is lost")

    keymap = (ROOT / "crates/nexus-ui/src/keymap.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "pub struct CustomAction",
        "pub fn run_custom_action(",
    ):
        if marker not in keymap:
            fail(f"iteration-165 contract: keymap marker lost ({marker!r})")

    config = (ROOT / "crates/nexus-config/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "pub struct LuaAction",
        "pub fn run_action(",
        'nexus.set("action", action)',
        'nexus.set("invoke", invoke)',
    ):
        if marker not in config:
            fail(f"iteration-165 contract: nexus-config marker lost ({marker!r})")

    remote = (ROOT / "crates/nexus-client/src/remote.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "pub enum RemoteFailureKind",
        "pub struct RemoteFailure",
        "install_command: Some(format!(\"nexus server install {endpoint}\"))",
    ):
        if marker not in remote:
            fail(f"iteration-165 contract: remote failure marker lost ({marker!r})")


def iteration_168_contracts() -> None:
    ghostty = (ROOT / "crates/nexus-session/src/ghostty_surface.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        # The durable capture that keeps a block longer than the engine ring complete.
        "struct GhosttyLiveCapture",
        "fn capture_history_rows",
        "fn capture_progress",
        # The tracked-row delta is the only trim authority.
        "trim_base_matches_evicted_rows_for_a_long_stream",
        "live_capture_archives_the_head_of_a_long_block",
    ):
        if marker not in ghostty:
            fail(f"iteration-168 contract: ghostty marker lost ({marker!r})")
    store = (ROOT / "crates/nexus-output-store/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "fn migrate_legacy_encoding",
        "migrate_legacy_encoding(&path)",
    ):
        if marker not in store:
            fail(f"iteration-168 contract: output-store marker lost ({marker!r})")
    migration_test = (
        ROOT / "crates/nexus-output-store/tests/legacy_migration.rs"
    ).read_text(encoding="utf-8", errors="replace")
    if "fn a_legacy_chunk_does_not_disable_the_store" not in migration_test:
        fail("iteration-168 contract: the legacy-store migration test disappeared")
    session = (ROOT / "crates/nexus-session/src/session.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    if "frame.lines.len().min(192)" not in session:
        fail("iteration-168 contract: the durable preview grew back past 192 rows")


def iteration_169_contracts() -> None:
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(encoding="utf-8", errors="replace")
    for marker in (
        # Tab completion prefills the tail from the engine token boundary; the follow-up below
        # replaced the single-match intent with a selector session.
        "struct TabCompletionSession",
        "fn composer_completion_anchor",
        "fn composer_drag_height",
        "fn completion_anchor_is_the_selector_prefill",
        # The composer grip is pane-local runtime state with the natural height as its floor.
        "composer_manual_height: Option<f32>",
        "fn composer_drag_never_snaps_to_double_the_natural_height",
        # Alternate-screen edge backgrounds extend to the capture surface.
        "struct TerminalSceneEdgeExtend",
        "bottom_corner_radius",
        "fn terminal_edge_quad_corners",
        "fn alternate_screen_edge_backgrounds_extend_to_the_pane_surface",
        # The wheel is accumulated per pane and consumed while a TUI owns it.
        "fn forward_wheel_to_foreground",
        "fn foreground_claims_wheel",
        # Automation submits like the composer, so a long program cannot reopen the shell gate.
        "self.user_command_submitted = true;",
    ):
        if marker not in pane:
            fail(f"iteration-169 contract: pane marker lost ({marker!r})")
    mouse = (ROOT / "crates/nexus-ui/src/terminal_mouse.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in ("struct WheelStepAccumulator", "const STALE_AFTER", "const MAX_STEPS"):
        if marker not in mouse:
            fail(f"iteration-169 contract: wheel accumulator marker lost ({marker!r})")
    ergonomics = (ROOT / "crates/nexus-ergonomics/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for marker in (
        "let local_catalog_authoritative",
        "fn remote_prefix_never_uses_the_local_executable_path",
    ):
        if marker not in ergonomics:
            fail(f"iteration-169 contract: remote catalog marker lost ({marker!r})")
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    if '"pane-ssh-platform"' not in workspace:
        fail("iteration-169 contract: the SSH header platform badge disappeared")
    if "PANE_CARD_CORNER_RADIUS_AT_100_PCT_PX" not in workspace:
        fail("iteration-169 contract: the shared pane-card corner radius disappeared")


def iteration_170_contracts() -> None:
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(encoding="utf-8", errors="replace")
    for marker in (
        # Line mode snaps a concrete viewport on every paint, not only after a scheduled pass.
        "fn maybe_snap_timeline_rows",
        "fn schedule_row_snap",
        "row_snap_passes = 1",
        "if self.row_snap_passes > 0",
        # A thumb drag resolves through the same grid as the wheel.
        "row_height: Option<Pixels>",
        "offset_in_item = snap_scroll_offset(offset_in_item, row);",
        "fn timeline_scrollbar_geometry_is_item_index_based",
        # Selection auto-scroll steps in whole rows.
        "fn timeline_drag_edge_step",
        "Whole rows only: selection auto-scroll",
        # The remote/SSH startup card is a whole number of rows at any pitch.
        "fn virtual_startup_header_height",
        "fn virtual_startup_line_height",
        "fn iteration_170_startup_card_items_are_whole_rows_at_every_pitch",
    ):
        if marker not in pane:
            fail(f"iteration-170 contract: pane marker lost ({marker!r})")
    if not (
        ROOT / "docs/adr/0086-line-mode-owns-the-row-grid-at-every-scroll-write.md"
    ).is_file():
        fail("iteration-170 contract: ADR-0086 disappeared")


def iteration_171_contracts() -> None:
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(encoding="utf-8", errors="replace")
    for marker in (
        # Command text starts on a whole row: the status band, then the command rows, then a
        # whole-row gap. No half-row padding may move text off the scroll grid.
        "fn block_header_command_top",
        "fn block_header_command_height",
        "const TIMELINE_BLOCK_COMMAND_GAP_ROWS: u32 = 1;",
        "let command_top = bounds.origin.y + block_header_command_top(chrome_row);",
        "fn iteration_171_block_text_rows_start_on_the_row_grid",
        # The startup title is one whole row, not a centered line inside a two-row band.
        "fn virtual_startup_header_height",
    ):
        if marker not in pane:
            fail(f"iteration-171 contract: pane marker lost ({marker!r})")
    for forbidden in (
        # The old half-row command padding and its centering must not come back.
        "+ chrome_row * 0.5",
        "command_visual_rows).unwrap_or(u16::MAX)) + 1.0",
    ):
        if forbidden in pane:
            fail(f"iteration-171 contract: half-row command offset returned ({forbidden!r})")
    if not (
        ROOT / "docs/adr/0087-line-mode-text-rows-share-the-scroll-grid.md"
    ).is_file():
        fail("iteration-171 contract: ADR-0087 disappeared")


def iteration_172_contracts() -> None:
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(encoding="utf-8", errors="replace")
    session = (ROOT / "crates/nexus-session/src/session.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    projection = (ROOT / "crates/nexus-terminal/src/projection.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    process = (ROOT / "crates/nexus-process/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    ergonomics = (ROOT / "crates/nexus-ergonomics/src/lib.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    openssh = (ROOT / "crates/nexus-ssh/src/openssh.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for path in (
        "docs/adr/0089-windows-conpty-loses-native-terminal-signals.md",
        "docs/adr/0090-timeline-chrome-follows-item-index-evidence.md",
        "docs/adr/0091-shell-family-and-remote-command-evidence.md",
    ):
        if not (ROOT / path).is_file():
            fail(f"iteration-172 contract: ADR disappeared ({path!r})")
    for marker in (
        "fn prefers_native_console_interrupt",
        "fn interrupt_block_session",
        "fn ensure_timeline_item_height_hints",
        "fn remote_line_completion_available",
        "fn remote_completion_request_bytes",
        "fn request_remote_line_completion",
        "fn apply_pending_remote_completion",
        "reset_with_uniform_height",
        "KnownDictionary",
        "const BLOCK_FILTER_CONTROL_HEIGHT: f32 = 26.0;",
        "const BLOCK_FILTER_TEXT_SIZE: f32 = 10.5;",
        "const BLOCK_FILTER_POPOVER_WIDTH: f32 = 268.0;",
        "fn restored_cwd_beats_process_fallback_for_dormant_tabs",
        "fn native_windows_interrupt_is_used_only_for_block_mode_local_commands",
        "fn uniform_height_hints_keep_a_pixel_scroll_on_the_row_grid",
    ):
        if marker not in pane:
            fail(f"iteration-172 contract: pane marker lost ({marker!r})")
    for marker in (
        "engine.set_screen_takeover_detection(cfg!(windows));",
        "pub fn interrupt_native",
    ):
        if marker not in session:
            fail(f"iteration-172 contract: session marker lost ({marker!r})")
    for marker in (
        "fn maybe_detect_screen_takeover",
        "fn conpty_screen_takeover_enters_capture_without_a_1049_sequence",
        "fn decode_line_report",
    ):
        if marker not in projection:
            fail(f"iteration-172 contract: projection marker lost ({marker!r})")
    for marker in (
        "fn send_ctrl_c_to_console",
        "fn ignore_ctrl_c",
        "GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0)",
    ):
        if marker not in process:
            fail(f"iteration-172 contract: native console marker lost ({marker!r})")
    for marker in (
        "scroll_palette_row_into_view",
        "tab-context-vertical-tabs",
        "fn palette_reveal_scroll_delta_keeps_the_selected_row_visible",
    ):
        if marker not in workspace:
            fail(f"iteration-172 contract: workspace marker lost ({marker!r})")
    for marker in (
        "KnownDictionary",
        "fn canonicalize_command_case",
        "fn powershell_matches_command_case_insensitively_but_bash_does_not",
    ):
        if marker not in ergonomics:
            fail(f"iteration-172 contract: ergonomics marker lost ({marker!r})")
    for marker in ("OpenSSH-Win64", "fn openssh_candidates", "__nexus_report_line"):
        if marker not in openssh:
            fail(f"iteration-172 contract: OpenSSH discovery marker lost ({marker!r})")


def iteration_169_followup_contracts() -> None:
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(encoding="utf-8", errors="replace")
    for marker in (
        # The selector owns the composer token range and the directory level; the composer is
        # untouched until accept_picker().
        "struct TabCompletionSession",
        "fn open_tab_completion",
        "fn refresh_tab_completion_level",
        "fn descend_tab_completion",
        "fn ascend_tab_completion",
        "fn handle_overlay_key_down",
        "fn tab_completion_request_draft",
        "fn parent_path_prefix",
        "fn completion_prefix_label",
        # The filter shows the tail; the directory prefix is an accent chip.
        "nexus_ergonomics::unquoted_completion_text",
        "Palette::accent()",
        # A directory row is a navigation row, not an auto-accepted match.
        "selected_completion_directory",
        # Tab no longer auto-inserts or reopens inside a directory.
        "There is no auto-accept",
    ):
        if marker not in pane:
            fail(f"iteration-169 follow-up contract: pane marker lost ({marker!r})")
    for forbidden in (
        "single_tab_match_is_acceptable",
        "accept_single_tab_completion",
        "reopen_tab_completion_inside_directory",
        "TabCompletionIntent",
        "MAX_TAB_COMPLETION_DESCEND_DEPTH",
        "batch.directories_only",
    ):
        if forbidden in pane:
            fail(
                "iteration-169 follow-up contract: removed auto-accept path returned "
                f"({forbidden!r})"
            )

    ergonomics = (
        ROOT / "crates/nexus-ergonomics/src/lib.rs"
    ).read_text(encoding="utf-8", errors="replace")
    for marker in (
        "pub struct CompletionAnchor",
        "pub fn completion_anchor",
        "pub fn unquoted_completion_text",
        "show_hidden: token.query.starts_with('.')",
        "candidate.display_text = Arc::from(display);",
    ):
        if marker not in ergonomics:
            fail(f"iteration-169 follow-up contract: ergonomics marker lost ({marker!r})")

    intelligence = (
        ROOT / "crates/nexus-intelligence/src/syntax.rs"
    ).read_text(encoding="utf-8", errors="replace")
    for marker in (
        "pub struct CompletionAnchor",
        "pub fn completion_anchor",
        "fn flag_value_range",
    ):
        if marker not in intelligence:
            fail(f"iteration-169 follow-up contract: lexer marker lost ({marker!r})")

    if not (
        ROOT / "docs/adr/0088-tab-completion-is-a-selector-session.md"
    ).is_file():
        fail("iteration-169 follow-up contract: ADR-0088 disappeared")


def iteration_173_contracts() -> None:
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(encoding="utf-8", errors="replace")
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    openssh = (ROOT / "crates/nexus-ssh/src/openssh.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    service = (ROOT / "crates/nexus-ssh/src/service.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    build_info = (ROOT / "crates/nexus-ui/src/build_info.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    build_script = (ROOT / "crates/nexus-ui/build.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    for path in (
        "docs/adr/0092-direct-openssh-sessions-without-controlmaster.md",
        "docs/adr/0093-build-identity-is-stamped-at-package-time.md",
        "docs/adr/0094-pane-header-freezes-one-state-per-motion.md",
    ):
        if not (ROOT / path).is_file():
            fail(f"iteration-173 contract: ADR disappeared ({path!r})")
    for marker in (
        "fn block_menu_click_is_dismissal",
        "const BLOCK_MENU_DISMISSAL_CLICK_WINDOW",
        "TIMELINE_BOTTOM_AIR_ROWS: f32 = 0.0",
        "fn block_menu_toggle_was_dismissal",
    ):
        if marker not in pane:
            fail(f"iteration-173 contract: pane marker lost ({marker!r})")
    # Both block-header renderers own a three-dot toggle (primary list and virtualized Blocks
    # timeline); both must consume the same-click dismissal or one mode re-opens the menu.
    if pane.count("block_menu_toggle_was_dismissal(") < 3:
        fail("iteration-173 contract: a block-menu toggle lost its dismissal guard")
    for marker in (
        "fn freeze_pane_header_widths",
        "let frozen_motion = frozen_width.is_some();",
        "let layout_width = if frozen_width.is_some()",
        "when(!frozen_motion, gpui::Styled::text_ellipsis)",
        "when(!frozen_motion, gpui::Styled::text_ellipsis_start)",
        "crate::build_info::modules_label",
    ):
        if marker not in workspace:
            fail(f"iteration-173 contract: workspace marker lost ({marker!r})")
    for marker in (
        "fn terminal_spec_for",
        "fn direct_client_args",
        "fn direct_terminal_spec",
        "fn multiplexed(&self) -> bool",
    ):
        if marker not in openssh:
            fail(f"iteration-173 contract: openssh marker lost ({marker!r})")
    for marker in (
        "fn missing_connection_error",
        "discover_openssh(config.openssh_path.as_deref())",
    ):
        if marker not in service:
            fail(f"iteration-173 contract: service marker lost ({marker!r})")
    for marker in ("fn build_info", "fn commit_label", "fn modules_label", "fn package_form"):
        if marker not in build_info:
            fail(f"iteration-173 contract: build_info marker lost ({marker!r})")
    if "NEXUS_BUILD_TIMESTAMP" not in build_script:
        fail("iteration-173 contract: build script no longer stamps the package time")


def iteration_174_contracts() -> None:
    """Guard the catalog scanner, the audit gate and the migrated UI surfaces."""
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    catalog = (ROOT / "scripts/i18n_catalog.py").read_text(
        encoding="utf-8", errors="replace"
    )
    check = (ROOT / "scripts/check.sh").read_text(encoding="utf-8", errors="replace")
    if "i18n_catalog.py --check" not in check:
        fail("iteration-174 contract: check.sh no longer gates the translation catalog")
    for marker in (
        "SEARCH_TITLE",
        "SEARCH_KEYWORDS",
        "SHORTCUT_LABEL",
        "SHORTCUT_GROUP",
        "SESSION_MENU_LABEL",
    ):
        if marker not in catalog:
            fail(f"iteration-174 contract: catalog scanner lost ({marker!r})")
    for marker in (
        "nexus_i18n::tr_args(",
        "settings_section_description",
        "SettingsSearchEntry",
    ):
        if marker not in workspace:
            fail(f"iteration-174 contract: workspace i18n marker lost ({marker!r})")
    for marker in (
        "nexus_i18n::tr_args(",
        "fn running_command_status",
        "fn output_target_hint",
        "fn virtual_block_status_text",
    ):
        if marker not in pane:
            fail(f"iteration-174 contract: pane i18n marker lost ({marker!r})")
    if not (ROOT / "docs/adr/0095-migrate-visible-ui-text-into-the-embedded-catalog.md").is_file():
        fail("iteration-174 contract: ADR 0095 disappeared")


def iteration_175_contracts() -> None:
    """Guard the cwd authority, terminal geometry, focus and virtualized Git Review rewrite."""
    workspace = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    layout = (ROOT / "crates/nexus-domain/src/layout.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    layout_diff = (ROOT / "crates/nexus-domain/src/layout_diff.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    layout_store = (ROOT / "crates/nexus-activity/src/layout_store.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    config = (ROOT / "crates/nexus-domain/src/config.rs").read_text(
        encoding="utf-8", errors="replace"
    )
    if "SetPaneCwd" not in layout or "SetPaneCwd" not in layout_diff:
        fail("iteration-175 contract: pane cwd is no longer mirrored into the daemon layout")
    if "fn archived_local_cwd" not in layout_store or "archived_local_cwd(" not in layout_store:
        fail("iteration-175 contract: archive cwd no longer wins over a stale layout cwd")
    for marker in (
        "fn timeline_tail_bottom_padding_px",
        "TIMELINE_TAIL_BOTTOM_PADDING_AT_100_PCT_PX",
        "last_block_id: Option<BlockId>",
        "let tail_padding = if state.last_block_id == Some(id)",
        "timeline_output_horizontal_padding_px(state.ui_zoom)",
        "git-review-virtual-diff",
        "git-review-prev-match",
        "git-review-next-match",
        "Search changes…",
        "enum GitReviewRenderRow",
        "FileHeader { file_index }",
        "git_review_row_matches",
        "uniform_list(",
        "Duration::from_millis(1_500)",
    ):
        if marker not in pane:
            fail(f"iteration-175 contract: pane marker lost ({marker!r})")
    for forbidden in (
        "git_review_layout",
        "git_review_file_scroll",
        "git_review_unified_scroll",
        "git-review-mode-",
        "git-review-layout-",
        "git-review-close",
        ".children(rows.iter().enumerate()",
    ):
        if forbidden in pane:
            fail(f"iteration-175 contract: Git Review chrome/old path returned ({forbidden!r})")
    for marker in (
        "fn close_tab_selection",
        "self.focus_after_tab_close = closing_was_active",
        "move |this, event: &MouseDownEvent, window, cx| {",
    ):
        if marker not in workspace:
            fail(f"iteration-175 contract: workspace marker lost ({marker!r})")
    if workspace.count("let connection_busy = tab.ssh_host_id.is_some_and(|host_id| {") < 2:
        fail("iteration-175 contract: local tab kind icon can be replaced by a spinner again")
    if "cursor_style_explicit" not in config or "cursor_style_explicit" not in workspace:
        fail("iteration-175 contract: Block cursor default migration is missing")
    if "cursor_style: CursorStyle::Block" not in config:
        fail("iteration-175 contract: Block cursor is no longer the default")
    for adr in (
        "docs/adr/0096-virtualized-single-list-git-review.md",
        "docs/adr/0097-restore-cwd-from-the-archive-and-mirror-it-to-layout.md",
    ):
        if not (ROOT / adr).is_file():
            fail(f"iteration-175 contract: {adr} disappeared")


def main() -> int:
    # Repository text is UTF-8 (Rust sources, TOML markers containing `…`), but a Windows console
    # and the platform locale default to a legacy code page: reading and printing through it
    # corrupted marker comparisons, so both directions are pinned to UTF-8 here.
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    parse_toml()
    parse_plists()
    local_dependencies()
    direct_namespace_dependencies()
    local_package_lock_dependencies()
    terminal_core_contract()
    iteration_17_contracts()
    iteration_18_contracts()
    iteration_19_contracts()
    iteration_20_contracts()
    iteration_21_contracts()
    iteration_22_contracts()
    iteration_23_contracts()
    iteration_24_contracts()
    iteration_25_contracts()
    iteration_26_contracts()
    iteration_148_contracts()
    iteration_149_contracts()
    iteration_151_contracts()
    iteration_152_contracts()
    iteration_153_contracts()
    iteration_154_contracts()
    iteration_155_contracts()
    iteration_156_contracts()
    iteration_156a_contracts()
    iteration_156c_lifecycle_contracts()
    iteration_158_contracts()
    iteration_159_contracts()
    iteration_165_contracts()
    iteration_168_contracts()
    iteration_169_contracts()
    iteration_170_contracts()
    iteration_171_contracts()
    iteration_172_contracts()
    iteration_173_contracts()
    iteration_174_contracts()
    iteration_175_contracts()
    iteration_169_followup_contracts()
    packaging_contracts()
    rust_source_sanity()
    required_assets()
    shell_syntax()
    executable_bits()
    if ERRORS:
        print("Static validation failed:", file=sys.stderr)
        for error in ERRORS:
            print(f"- {error}", file=sys.stderr)
        return 1
    file_count = sum(1 for path in ROOT.rglob("*") if path.is_file())
    digest = hashlib.sha256((ROOT / "Cargo.toml").read_bytes()).hexdigest()[:12]
    print(f"Static validation passed: {file_count} files; workspace manifest {digest}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
