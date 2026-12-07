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
actions = text("crates/nexus-ui/src/actions.rs")
search = text("crates/nexus-workspace-search/src/lib.rs")
check_sh = text("scripts/check.sh")
project = json.loads(text(".llm/project.json"))

# Path results match the full relative path like mainstream quick-open pickers, reject scattered
# subsequences, and rank file-name hits above parent-directory hits.
for token in [
    "fn path_match_score(query: &str, relative_path: &Path)",
    "path_match_score(&normalized_query, relative_path)",
    "relative_path.to_string_lossy().to_lowercase()",
    "fn path_matching_uses_the_full_relative_path_and_ranks_leaf_hits_first()",
    'assert!(path_match_score("func", Path::new("service.py")).is_none());',
]:
    require(token in search, f"full-path search contract missing: {token}")
require(
    "fn path_matching_is_scoped_to_the_leaf_name()" not in search,
    "path search regressed to leaf-name-only matching",
)

# One visual row represents one path while retaining every content location for Tab cycling.
for token in [
    "struct WorkspaceSearchOverlayMatch",
    "variant_index: usize",
    "variant_count: usize",
    "fn workspace_search_variants<'a>(",
    "fn workspace_search_overlay_items(",
    "workspace_search_active_match_ids(&overlay.picker)",
    "overlay.picker.replace_items(items);",
    'Some(format!(\n                                    "{}/{}"',
    "workspace_search_groups_file_matches_and_preserves_the_active_variant",
]:
    require(token in pane, f"multi-match workspace-search contract missing: {token}")
overlay_items = pane[
    pane.index("fn workspace_search_overlay_items(") : pane.index("fn workspace_search_item(")
]
require("grouped.entry(path.clone()).or_insert_with" in overlay_items,
        "workspace-search grouping is not a one-pass path aggregation")
require("workspace_search_variants(matches, &path)" not in overlay_items,
        "workspace-search row grouping regressed to rescanning all matches per path")

# Tab is a workspace-search action before Input/completion handling and wraps variants.
for token in [
    "CycleWorkspaceSearchMatch",
    'Some("NexusWorkspaceSearchOverlay")',
    'Some("NexusWorkspaceSearchOverlay && Input")',
]:
    require(token in actions, f"workspace-search Tab binding missing: {token}")
for token in [
    "fn cycle_workspace_search_selected_variant(&mut self, cx: &mut Context<Self>) -> bool",
    "let next_index = (current_index + 1) % variants.len();",
    "self.cycle_workspace_search_selected_variant(cx);",
    '"NexusWorkspaceSearchOverlay NexusOverlay"',
]:
    require(token in pane, f"workspace-search Tab routing missing: {token}")

# Path rows show only the leaf on the primary line and the parent as non-searchable context.
path_presentation = pane[
    pane.index("fn workspace_search_row_presentation(") : pane.index("fn fuzzy_query_ranges(")
]
for token in [
    ".file_name()",
    ".parent()",
    "let secondary_match_ranges = contiguous_query_ranges(&secondary, query);",
]:
    require(token in path_presentation, f"path row presentation missing: {token}")

# Search Review uses one compact top bar with short controls; the old second toolbar is gone.
review = pane[
    pane.index("fn render_workspace_search_review(") : pane.index("fn render_git_review(")
]
for token in [
    '.h(px(40.0))',
    '"Search · {query} · {selected_context} · {} files"',
    '"Open"',
    '"Folder"',
    'if full_file_visible { "Matches" } else { "Full" }',
    '"Esc"',
]:
    require(token in review, f"compact Search Review header missing: {token}")
require("Search Review ·" not in review, "legacy large Search Review title is still rendered")
require("Esc · Back to results" not in review, "legacy long Esc button is still rendered")
require(review.count('"workspace-search-review-toggle-full-file"') == 1,
        "Full/Matches control should exist only in the single top header")
require(review.count('"workspace-search-review-open-file"') == 1,
        "Open control should exist only in the single top header")
require(review.count('"workspace-search-review-reveal-file"') == 1,
        "Folder control should exist only in the single top header")

# Highlighting remains precomputed/off-render and full-file rendering remains virtualized.
preview_request = pane[
    pane.index("fn request_workspace_search_preview(") : pane.index("fn close_workspace_search_review(")
]
preview_render = pane[
    pane.index("fn render_workspace_search_preview(") : pane.index("fn workspace_search_preview_warning(")
]
require("std::thread::Builder::new()" in preview_request,
        "Search Review preview no longer uses the bounded worker")
require('uniform_list(\n                    "workspace-search-full-file-lines"' in preview_render,
        "full-file review no longer virtualizes visible rows")
require("fs::read" not in preview_render and "match_indices(query)" not in preview_render,
        "Search Review render path performs file I/O or query rescanning")
require("cx.notify()" not in preview_render,
        "Search Review render helper triggers an unconditional rerender")

require(project.get("iteration", 0) >= 112, "project metadata predates iteration 112")
require("validate-iteration-112.py" in check_sh, "check pipeline does not include iteration 112")
require((ROOT / "docs/iteration_reports/legacy_reports/ITERATION_112_SEARCH_VARIANTS_AND_COMPACT_REVIEW_2026-08-12.md").is_file(),
        "iteration-112 architecture note is missing")

print("Iteration 112 static validation passed")
