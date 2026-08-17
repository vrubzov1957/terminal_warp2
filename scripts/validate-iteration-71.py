#!/usr/bin/env python3
"""Dependency-free contracts for iteration 71 local contextual Next Command."""

from pathlib import Path
import json
import sys

ROOT = Path(__file__).resolve().parents[1]
DOMAIN_CONFIG = (ROOT / "crates/nexus-domain/src/config.rs").read_text()
EXAMPLE_CONFIG = (ROOT / "config/nexus.example.toml").read_text()
HISTORY = (ROOT / "crates/nexus-history/src/lib.rs").read_text()
NEXT = (ROOT / "crates/nexus-ergonomics/src/next_command.rs").read_text()
ERGO = (ROOT / "crates/nexus-ergonomics/src/lib.rs").read_text()
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
WORKSPACE = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text()
AI = (ROOT / "crates/nexus-ai/src/lib.rs").read_text()
CHECK = (ROOT / "scripts/check.sh").read_text()
PROJECT = json.loads((ROOT / ".llm/project.json").read_text())
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD_NOTE = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DECISIONS = (ROOT / ".llm/decisions.md").read_text()
DOC = ROOT / "docs/ITERATION_71_LOCAL_CONTEXTUAL_NEXT_COMMAND_2026-08-08.md"


def body(text: str, marker: str, next_marker: str) -> str:
    start = text.index(marker)
    end = text.index(next_marker, start)
    return text[start:end]


trigger = body(
    PANE,
    "    fn maybe_trigger_next_command_prediction(\n",
    "    fn validate_current_contextual_suggestion(",
)
accept_right = body(PANE, "    fn accept_suggestion_right(\n", "    fn cancel_overlay(")
remote_preview = body(
    PANE,
    "    fn log_next_command_remote_preview(\n",
    "    fn handle_clipboard_request(",
)
output_excerpt = body(
    PANE,
    "fn next_command_output_excerpt(",
    "fn next_command_remote_history_context(",
)

checks = {
    "contextual Next Command is separately configurable and local-only in settings": (
        "pub contextual_next_command: bool" in DOMAIN_CONFIG
        and "contextual_next_command: true" in DOMAIN_CONFIG
        and "contextual_next_command = true" in EXAMPLE_CONFIG
        and '"Contextual next command"' in WORKSPACE
        and "no server AI is used" in WORKSPACE
    ),
    "history transitions are bounded and exact invocations stay in RAM without a new behavior table": (
        "const DEFAULT_TRANSITION_LIMIT: usize = 25;" in HISTORY
        and "const MAX_TRANSITION_PREVIOUS: usize = 2;" in HISTORY
        and "struct TransitionCache" in HISTORY
        and "TRANSITION_CACHE_MAX_ENTRIES" in HISTORY
        and "transition_cache" in HISTORY
        and "HistoryTransitionRequest" in HISTORY
        and "HistoryTransitionResult" in HISTORY
        and "CREATE TABLE" in HISTORY
        and "transition_entry" not in HISTORY.lower()
    ),
    "transition matching preserves privacy local-remote and success-failure boundaries": (
        "entry.remote_context == request.remote_context" in HISTORY
        and "entry.privacy_class != HistoryPrivacyClass::SensitiveSkipped" in HISTORY
        and "exit_status_compatible(entry.exit_code, request.exit_code)" in HISTORY
        and "same_history_lineage" in HISTORY
        and "successful_and_failed_anchor_transitions_are_separated" in HISTORY
        and "contextual_transitions_never_mix_local_and_remote_history" in HISTORY
        and "sensitive_history_entries_never_enter_contextual_transitions" in HISTORY
        and "session_template_id LIKE 'ssh:%'" in HISTORY
        and "schema_v4_backfills_known_legacy_ssh_rows_as_remote" in HISTORY
        and "let observation_weight = 1;" in HISTORY
    ),
    "local deterministic thresholds match the researched Warp starting values": (
        "MAX_CONTEXTUAL_HISTORY_EXAMPLES: usize = 25" in NEXT
        and "ZERO_STATE_MIN_OBSERVATIONS: u32 = 2" in NEXT
        and "ZERO_STATE_MIN_PROBABILITY: f32 = 0.25" in NEXT
        and "PREFIX_MIN_OBSERVATIONS: u32 = 1" in NEXT
        and "PREFIX_MIN_PROBABILITY: f32 = 0.10" in NEXT
        and "MAX_RANKED_CONTEXTUAL_CANDIDATES: usize = 5" in NEXT
        and "rank_transitions" in NEXT
        and "zero_state_requires_two_observations_and_quarter_probability" in NEXT
        and "prefix_probability_is_scoped_to_matching_candidates" in NEXT
    ),
    "prefix predictions reuse cached zero-state context without a history query per keypress": (
        "cached" in (ROOT / "docs/ITERATION_71_LOCAL_CONTEXTUAL_NEXT_COMMAND_2026-08-08.md").read_text().lower()
        and "next_command_context: Option<ZeroStatePredictionContext>" in ERGO
        and "candidate_for_prefix(&snapshot.text" in ERGO
        and "contextual_transitions(" not in ERGO
        and "prefix_reuses_cached_context_with_lower_threshold" in NEXT
    ),
    "prediction is triggered on semantic completed-block refresh and not PTY paint": (
        "if semantic_refresh.history" in PANE
        and "this.maybe_trigger_next_command_prediction(window, cx);" in PANE
        and "InteractionMode::NativePrompt" in trigger
        and "block.completed_at.is_some()" in trigger
        and "editor.text.is_empty()" in trigger
        and "editor.selection.is_some()" in trigger
        and "editor.ime_active" in trigger
        and "editor.paste_active" in trigger
        and "editor.password_like" in trigger
    ),
    "stale session draft mode and Private transitions invalidate contextual state": (
        "NextCommandSuppressReason::SessionChanged" in ERGO
        and "snapshot.text != self.editor_snapshot.text" in ERGO
        and "NextCommandSuppressReason::PromptUnavailable" in ERGO
        and "NextCommandSuppressReason::PrivateMode" in PANE
        and "clear_next_command_feedback" in PANE
        and "next_command_result_is_current" in trigger
        and "update_snapshot_with_suggestion_policy(" in PANE
        and "!self.history_incognito" in PANE
        and "|| self.history_incognito" in PANE
    ),
    "Right Arrow only inserts the ghost into the draft and does not execute it": (
        "note_next_command_suggestion_accepted" in accept_right
        and "set_input_value" in accept_right
        and "MoveRight" in accept_right
        and "queue_submit" not in accept_right
        and "accept_all" in accept_right
    ),
    "top-five contextual candidates reuse existing command validity caches": (
        "for _ in 0..MAX_RANKED_CONTEXTUAL_CANDIDATES" in PANE
        and "command_decorations_for_environment" in PANE
        and "CommandValidityState::Missing" in PANE
        and "CommandValidityState::NotExecutablePath" in PANE
        and "CommandValidityState::PermissionDenied" in PANE
        and "local_validity_fallback_never_scans_beyond_top_five_candidates" in NEXT
    ),
    "future-provider preview is bounded redacted privacy-scoped and never materializes full output": (
        "MAX_RECENT_BLOCK_CONTEXT: usize = 5" in NEXT
        and "MAX_PREVIOUS_HISTORY_COMMANDS: usize = 2" in NEXT
        and "NEXT_COMMAND_OUTPUT_TOP_LINES: usize = 100" in PANE
        and "NEXT_COMMAND_OUTPUT_BOTTOM_LINES: usize = 200" in PANE
        and "sanitize_context_fragment" in remote_preview
        and "prefix: sanitize_context_fragment(" in remote_preview
        and "command: current_command" in remote_preview
        and "next_command_remote_history_context" in remote_preview
        and "HYPOTHETICAL ONLY" in remote_preview
        and "no network request was made" in remote_preview
        and ".plain_output(" not in output_excerpt
        and "effective_output_total_lines" in output_excerpt
        and "entry.session_template_id = None" in PANE
        and "standalone_context_fragment_uses_the_same_redaction_and_byte_budget" in AI
    ),
    "iteration 71 introduces no Next Command network or local model execution path": (
        "RemoteAi" in NEXT
        and "LocalModel" in NEXT
        and "HYPOTHETICAL ONLY" in PANE
        and "generate_ai_input_suggestions" not in PANE
        and "onnx" not in NEXT.lower()
        and "ort::" not in NEXT.lower()
    ),
    "iteration-59 and iteration-69 performance intent remains intact across cache/scene evolution": (
        "const TIMELINE_OUTPUT_CHUNK_LINES: usize = 24;" in PANE
        and "timeline_selection" in PANE
        and 'to = "direct-selection-overlay"' in PANE
        and (
            "state.rich_output_block != Some(record.id)" in PANE
            or (
                "timeline_output_target_at_virtual_position" in PANE
                and "terminal Cmd-hover target changed without changing output layout" in PANE
            )
        )
        and "snapshot_unchanged_presentation_updates" in PANE
        and ".plain_output(" not in output_excerpt
        and (
            "const TIMELINE_VIEWPORT_CACHE_LIMIT: usize = 256;" in PANE
            or (
                "struct TerminalChunkSourceKey" in PANE
                and "render_terminal_viewport_scene_overlay" in PANE
            )
        )
    ),
    "iteration 71 validation release records and source lineage are wired": (
        all(f"python3 scripts/validate-iteration-{n}.py" in CHECK for n in range(58, 72))
        and PROJECT.get("iteration", 0) >= 71
        and PROJECT.get("project_id") == "nexus-terminal"
        and (
            PROJECT.get("iteration") > 71
            or (
                PROJECT.get("candidate_path", "").endswith("iteration-71-work")
                and "nexus-terminal-iteration-70-result.zip" in PROJECT.get("source", "")
                and "nexus-terminal-next-command-warp-research-and-tz.md" in PROJECT.get("source", "")
            )
        )
        and DOC.is_file()
        and "## 0.3.71 — 2026-08-08" in CHANGELOG
        and "## Iteration 71 local contextual Next Command" in BUILD_NOTE
        and "## Iteration 71 — local contextual Next Command" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 71 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 71 validation passed: {len(checks)}/{len(checks)}")
