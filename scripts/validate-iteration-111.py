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
check_sh = text("scripts/check.sh")
project = json.loads(text(".llm/project.json"))

# Iteration-110 target-Mac compiler feedback: Palette values passed to an Hsla API.
for token in [
    "Palette::foreground().into(),",
    "Palette::muted().into(),",
]:
    require(token in pane, f"workspace-search overlay Hsla conversion missing: {token}")

# Shared-composer search is bottom anchored, like history, while standalone pickers stay top-down.
require(
    "matches!(kind, OverlayKind::History | OverlayKind::WorkspaceSearch)" in pane,
    "workspace search is no longer part of the composer-inverted picker policy",
)
for token in [
    "if picker_is_composer_inverted(overlay.picker.kind)",
    "let inverted = picker_is_composer_inverted(picker.kind);",
    "Workspace Search picker shares bottom-anchored composer geometry",
]:
    require(token in pane or token in text(".llm/decisions.md"), f"inverted picker contract missing: {token}")

# Search Review defaults to content-first presentation and exposes an opt-in result sidebar.
review_open = pane[pane.index("fn open_workspace_search_review("):pane.index("fn request_workspace_search_preview(")]
require("files_visible: false," in review_open, "Search Review sidebar must start hidden")
for token in [
    '"workspace-search-review-show-files"',
    '"workspace-search-review-hide-files"',
    '"workspace-search-review-toggle-full-file"',
    'if full_file_visible {\n                                                        "Matches"\n                                                    } else {\n                                                        "Full file"',
]:
    require(token in pane, f"Search Review control missing: {token}")

# Full-file rendering must stay virtualized and consume worker-precomputed match ranges.
for token in [
    "WORKSPACE_SEARCH_FULL_FILE_ROW_HEIGHT",
    "UniformListScrollHandle",
    'uniform_list(\n                    "workspace-search-full-file-lines"',
    "full_lines: Arc<[WorkspaceSearchPreviewLine]>",
    "normalized_workspace_search_match_ranges",
    "workspace_search_highlight_segments",
    ".match_indices(query)",
    "workspace_search_full_file_preview_highlights_all_literal_matches_and_reports_stats",
    "workspace_search_path_only_preview_does_not_fake_content_highlights",
]:
    require(token in pane, f"full-file/highlight contract missing: {token}")

# File I/O and full-file match discovery belong to the preview worker, not render().
request = pane[pane.index("fn request_workspace_search_preview("):pane.index("fn close_workspace_search_review(")]
require('std::thread::Builder::new()' in request, "Search preview no longer uses its bounded worker")
render = pane[pane.index("fn render_workspace_search_preview("):pane.index("fn workspace_search_preview_warning(")]
require("fs::read" not in render and "match_indices(query)" not in render,
        "Search Review render path performs file I/O or query rescanning")
require("cx.notify()" not in render, "Search Review render helper triggers an unconditional rerender")

# Compact rows and the editor-like status line are part of the review surface.
for token in [
    ".h(px(20.0))",
    ".min_h(px(18.0))",
    ".h(px(26.0))",
    "workspace_search_preview_status",
    'format!("{lines} lines · {characters} characters · {extension}")',
]:
    require(token in pane, f"compact review/status contract missing: {token}")

require(project.get("iteration", 0) >= 111, "project metadata predates iteration 111")
require("validate-iteration-111.py" in check_sh, "check pipeline does not include iteration 111")
require((ROOT / "docs/ITERATION_111_SEARCH_REVIEW_FULL_FILE_2026-08-12.md").is_file(),
        "iteration-111 architecture note is missing")

print("Iteration 111 static validation passed")
