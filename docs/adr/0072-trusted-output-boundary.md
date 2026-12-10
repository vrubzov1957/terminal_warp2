# ADR 0072 — The trusted `C` boundary names the first output row on Unix

- **Status:** accepted (iteration 162 follow-up, after iteration 163)
- **Date:** 2026-12-10
- **Related:** `crates/nexus-session/src/session.rs`,
  `crates/nexus-session/src/terminal_surface.rs`,
  `crates/nexus-session/src/ghostty_surface.rs`,
  `docs/adr/0060-prompt-anchored-block-boundaries.md`,
  `docs/adr/0026-native-submit-and-byte-ordered-output-boundaries.md`

## Context

ADR-0060 anchors a block at a trusted `OSC 133;A` prompt row; iteration 162 moved the submit-time
anchor from `cursor + 1` to `prompt + 1` because a native composer submission can arrive after the
echo has already scrolled the cursor. That fixed the every-block loss, but field reports still lost
the first one or two output rows roughly once in ten commands, and the first block after startup
could freeze with no body at all.

Instrumentation of the real profile (Powerlevel10k with `TRANSIENT_PROMPT=always`, two-line prompt,
managed `.zshenv` integration) showed two independent shapes:

1. **The transient prompt was captured as output.** `A` names the first prompt row; on a two-line
   prompt the input line is lower than `prompt + 1`. The block minimum stayed at `prompt + 1`, so
   `❯ pwd` became line 0 of the block.
2. **The first output row disappeared.** On the first command after startup `A` was absent, so
   `begin_block` fell back to `cursor + 1` and the floor landed one row below the real output row.
   The trusted `C` cursor was correct, but `absolute = candidate.max(floor)` refused to move the
   anchor above that floor. The completion clamp then ended the block before its first row
   (`start = 3, end = 2`), and `pwd` froze with zero lines.

The same geometry occurs in Windows ConPTY for the opposite reason: `C` can arrive **before** the
echoed command rows, so the cursor at the marker is still on the prompt row and trusting it folds
prompt chrome into the block.

## Decision

1. **On Unix shells the cursor at trusted `OSC 133;C` is the first output row.** Confirmation sets
   the block's `absolute_line` to that cursor row without clamping against the submit-time floor.
   `CLI` shells emit `C` from `preexec` after the line editor, transient prompt and newline are
   final, so the cursor is the exact boundary.
2. **Only marker-precedes-rows backends keep the submit floor.** Windows ConPTY local sessions set
   `boundary_clamps_to_submit_floor`; there confirmation uses `max(candidate, submit_anchor)` so the
   prompt/echo row never enters the block. The session decides the policy through
   `markers_precede_screen_rows(pane_kind)` and passes it to the surface at construction.
3. **Confirmation replaces the block minimum.** Rows above `C` are prompt chrome; the previous
   `min` must not survive confirmation. This is what keeps a multi-line or transient prompt out of
   the frozen body.
4. **The pre-`C` anchor remains a guess for the running frame.** It may show chrome or miss a row
   for a few milliseconds; `C` corrects the extent before the command writes its first output.

## Consequences

- The first command after startup no longer loses its body when `A` is absent or stale, and a
  transient prompt (`❯ command`) is not stored as output.
- The running frame before `C` can briefly show prompt chrome; it snaps to the exact boundary when
  the marker arrives. That window is inside the submit→exec sequence, before output.
- Asynchronous prompt repaints that happen **after** `C` remain outside this model. They are not
  produced by the adapter chain in the observed profile; if a shell does that, the block start
  cannot be recovered from grid rows alone.
- The ConPTY floor remains the only platform-specific branch; both engines share the same
  confirmation contract and reset the minimum.

## Alternatives considered

- **Reorder the shell integration's `preexec` hook to run last.** It would help the ordinary
  transient prompt, but not a missing/stale `A`, and p10k can repaint asynchronously. The defect is
  in the surface's refusal to accept the marker as the boundary, not in the hook order.
- **Anchor at `A + 1` unconditionally.** Wrong for multi-line prompts (captures prompt rows) and for
  the first command before `A` exists.
- **Require commands to end with a newline.** Does not cover `ping`'s header/first reply, `pwd`, or
  progress output, and cannot be enforced by the terminal.
- **Trust the cursor in ConPTY too.** Rejected: the marker is documented to precede the rows there;
  the prompt and echo would enter the block.

## Must be maintained

- `unix_confirmed_boundary_can_move_above_the_submit_anchor` and
  `confirmed_boundary_drops_the_transient_prompt_from_a_multi_line_prompt` (Ghostty) pin the Unix
  boundary and the minimum reset.
- `unix_marker_can_move_above_the_submit_anchor` and
  `conpty_marker_before_echo_keeps_the_prompt_and_echo_out_of_the_block` (Alacritty) pin both sides
  of the policy.
- `session.rs` must keep the surface policy wired to `markers_precede_screen_rows`; a new backend
  that reorders markers and rows must set the flag instead of relying on `cfg!(windows)`.
