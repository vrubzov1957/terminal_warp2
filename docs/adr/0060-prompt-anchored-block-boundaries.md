# ADR 0060 — Block boundaries anchor on the trusted prompt row

- **Status:** accepted (iteration 159)
- **Date:** 2026-12-09
- **Related:** `crates/nexus-session/src/session.rs`,
  `crates/nexus-session/src/terminal_surface.rs`,
  `crates/nexus-session/src/ghostty_surface.rs`,
  `docs/working/nexus-terminal-iteration-159-working.md`

## Context

A finished command block must freeze its output without swallowing the next shell prompt. The old
freeze used cursor and cell heuristics. That fails when the shell coalesces
`echo + OSC 133;C + output + OSC 133;D + OSC 133;A + PS1` into one PTY chunk: the cursor is already
on the next prompt, so the prompt row leaks into the block. The symptom appears on SSH and Windows
as `ls` output glued to `root@host:~#`, and on macOS one-line commands (`pwd`, `whoami`, `hostname`)
could freeze an empty body because the guessed start was above the output.

## Decision

1. **The trusted prompt-start marker is the anchor.** When the shell integration scanner accepts a
   trusted `OSC 133;A` (`PromptStart`), the terminal surface records the absolute prompt line via
   `note_prompt_row_at_cursor()`.
2. **Both VT engines record it.** Alacritty stores `scroll_total + cursor.line`; Ghostty stores
   `trimmed_total + cursor_screen_y()`. The value lives in `BlockAnchor.prompt_absolute_line`.
3. **Freeze clamps to the row before the prompt.** `max_absolute_line` becomes
   `prompt_absolute_line - 1` when that stays above `min_absolute_line`. The previous cell/cursor
   heuristic remains only as a fallback for shells without trusted integration.
4. **The scanner reports both boundaries.** `TrustedCommandBoundaryScanner` emits `event=A`
   (`PromptStart`) and `event=C` (`CommandStart`); `advance_terminal_with_lifecycle_boundaries`
   notes the prompt row at A and confirms the block at C.
5. **Ghostty uses the prompt arguments it already receives.** `frame_for_completed_block` now uses
   `prompt_cells` / `prompt_under_cursor` and applies the same clamp instead of ignoring them.

## Consequences

- A coalesced chunk freezes only the output; the next prompt stays outside the block on both
  engines.
- Untrusted/third-party integration still falls back to the old heuristic; the ADR does not claim
  correctness there.
- The Ghostty arm is covered by a feature-gated test; it requires a host with the prebuilt
  `libghostty-vt`.
- The anchor is a single absolute line, not a cell range; multi-line prompts are represented by
  their first row, which matches how the integration emits A before the prompt is drawn.

## Alternatives considered

- **Keep tuning the cursor/cell heuristic.** Rejected: it cannot distinguish "cursor moved to the
  next prompt" from "output ended on this row" inside one chunk.
- **Parse the PS1 text.** Rejected: prompt text is user-configurable, localized and may contain
  arbitrary escape sequences.
- **Require a D/A pair before freezing.** Already true for well-behaved integration, but the
  coalesced-chunk case needs the explicit anchor; the pair alone does not say which row the prompt
  starts on.
