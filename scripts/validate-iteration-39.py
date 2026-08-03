#!/usr/bin/env python3
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]

def text(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")

def require(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)

workspace = text("crates/nexus-ui/src/workspace.rs")
pane = text("crates/nexus-ui/src/pane.rs")
ssh = text("crates/nexus-ssh/src/openssh.rs")
ssh_model = text("crates/nexus-ssh/src/model.rs")
ergonomics = text("crates/nexus-ergonomics/src/lib.rs")
skills = text("crates/nexus-skills/src/manifest.rs")
config = text("crates/nexus-domain/src/config.rs")
example = text("config/nexus.example.toml")

# Restored sessions automatically create a new local/project process.
require("view.activate_persisted_tab(active_index, window, cx);" in workspace,
        "active restored local/project tab is not activated automatically")
require("Archived session — select this tab" not in pane,
        "obsolete archived click-to-activate prompt remains")
require("Restored history · terminal starts automatically" not in pane,
        "obsolete activation instruction remains")

# Search review and Git review scroll/wrapping contracts.
require("let sidebar_width = 168.0_f32;" in pane, "Search Review sidebar default is not narrow")
require("workspace-search-review-narrow-files" not in pane
        and "workspace-search-review-widen-files" not in pane
        and "adjust_workspace_search_review_sidebar" not in pane,
        "obsolete Search Review plus/minus width controls remain")
require("review.file_scroll.set_offset" not in pane,
        "selecting a Search Review file still forces the sidebar scroll")
require("render_workspace_search_line_text" in pane and ".flex_wrap()" in pane,
        "Search Review wrapped line rendering is absent")
require("render_git_review_row_wrapped" in pane and "git-review-unified-diff" in pane,
        "Unified Git Review wrapped renderer is absent")
require("git_review_horizontal_scroll" in pane and "delta.y == px(0.0)" in pane,
        "Split Git horizontal wheel ownership is not isolated")

# SSH ephemeral integration is explicit, fixed and fail-soft.
require("probe_ephemeral_bash" in ssh, "SSH Bash capability probe is absent")
require("ephemeral_bash_launcher" in ssh, "SSH ephemeral rcfile launcher is absent")
require("--rcfile <(printf" in ssh, "process substitution is not parsed inside Bash")
require("Classic SSH fallback" in ssh, "SSH graceful fallback diagnostic is absent")
require("$SHELL -l" not in ssh.split("impl MasterConnection", 1)[1].split("#[cfg(test)]", 1)[0],
        "unsafe user-shell enhanced launcher remains")
require("integration_detail: String" in ssh_model,
        "SSH integration decision is not exposed to the UI log")
require("ssh-enhanced-integration-toggle" in workspace,
        "host-level explicit enhanced integration toggle is absent")

# Completion remains native/static and gains project sources.
static_specs = ergonomics.split("fn default_specs", 1)[1]
for command in ["docker", "kubectl", "terraform", "helm", "systemctl"]:
    require(f'"{command}"' in static_specs, f"static completion missing {command}")
require("package_script_names" in ergonomics, "package.json script completion is absent")
require("conservative_just_recipes" in ergonomics, "Just recipe completion is absent")
require("conservative_make_targets" in ergonomics, "Make target completion is absent")
require("CompletionSource::Project" in ergonomics, "project completion provenance is absent")
require("node" not in text("crates/nexus-ergonomics/Cargo.toml").lower(),
        "runtime Node dependency was introduced")

# Manifest-owned typed invocation.
require("Enum," in skills, "enum Skill argument type is absent")
require("pub values: Vec<String>" in skills, "enum values are absent")
require("pub flag: Option<String>" in skills, "canonical argument flags are absent")
require("pub aliases: BTreeMap<String, String>" in skills,
        "explicit compact aliases are absent")
for syntax in ["split_once('=')", "effective_flag", "push_argument_value"]:
    require(syntax in skills, f"typed invocation normalization missing {syntax}")
require("named_enum_flags_and_declared_compact_aliases" in skills,
        "typed invocation regression test is absent")

# Scrollback, drop and OpenRouter refinements.
require("scrollback_max_estimated_mib" in config,
        "secondary scrollback byte budget is absent")
require("effective_scrollback_lines" in config,
        "dual scrollback budget is not applied")
require(any(token in example for token in ["scrollback_lines = 50000", "scrollback_lines = 100000"])
        and any(token in example for token in ["scrollback_max_estimated_mib = 64", "scrollback_max_estimated_mib = 96"]),
        "example scrollback defaults are below the accepted bounded baseline")
require("insert_dropped_local_paths" in pane,
        "local/project shell path drop insertion is absent")
require("https://openrouter.ai/api/v1" in workspace and "apply_openrouter_preset" in workspace,
        "OpenRouter preset is absent")

# Explicit non-goals from the task.
for forbidden in ["/lua filename.lua", "fn run_unrestricted_lua", "fn detect_script_interpreter"]:
    require(forbidden not in pane and forbidden not in workspace,
            f"forbidden scope was introduced: {forbidden}")

print("Iteration 39 static validation passed")
