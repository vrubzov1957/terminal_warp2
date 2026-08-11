# Iteration 102 — AutoGrow TextRun and history-state coherence

## Runtime symptom

After iteration 101, accepting a long contextual/history inline suggestion with Right Arrow, or typing neutral trailing text such as a space after a highlighted command, could visually truncate the draft, create an apparently empty wrapped row and leave caret navigation stuck. Semantic colors then appeared to stop partway through the real command.

The screenshots are consistent with one buffer being represented by two different geometries: the `InputState` text still contains the accepted command, while the shaped line/caret model is shorter.

## Root cause: sparse highlight ranges were used as complete TextRuns

The iteration-101 AutoGrow seam correctly made host semantic ranges visible outside CodeEditor, but it returned only the colored ranges. In pinned `gpui-component 0.5.1`, `TextElement` does not automatically insert base-style TextRuns for bytes missing from `highlight_styles`; it builds runs from the supplied range lengths. A command such as:

`uv run summaries /Users/user/Desktop/Валом/subtitles/ --modes ...`

could therefore produce only `0..2`, `3..6` and `18..59` runs. Spaces, normal arguments and the tail were absent from the shaping run stream even though they remained in the Rope. Soft wrap and caret geometry then diverged from the real buffer.

## Repair

For AutoGrow/TextArea only, Nexus now expands clipped custom semantic spans into a complete, non-overlapping cover of `visible_byte_range`:

- semantic spans retain their custom `HighlightStyle`;
- every gap receives `HighlightStyle::default()`;
- a debug assertion verifies that the sum of returned range lengths equals the visible byte length.

Thus the Warp-like foreground policy is unchanged, but every byte participates in text shaping. CodeEditor keeps its syntax/custom/diagnostic merge and does not receive default-filled custom ranges ahead of syntax.

## Programmatic history/suggestion transition ownership

The multiline history machine remains `Editing` / `Browsing` with a frozen draft and UTF-8 cursor byte. `InputState::set_value` emits `InputEvent::Change` synchronously, before the host helper has necessarily finished restoring an arbitrary frozen cursor. Iteration 102 treats that event as intermediate when `programmatic_history_change` is set:

1. text/AutoGrow bookkeeping is accepted;
2. history state is preserved;
3. semantic classification, overlay refresh and automatic tip scheduling are skipped for that intermediate caret;
4. after `set_input_value_with_cursor` finishes, one final editor snapshot is published.

Contextual inline suggestion acceptance is simpler: it always accepts to end-of-buffer, so the ordinary Change event remains the single semantic publication and the redundant manual snapshot was removed.

## Shell-history compile fixture

The Bash invalid-record regression contained Cyrillic inside a Rust byte-string literal. Rust byte strings are ASCII-only, so the fixture now uses:

`"-record\nprintf 'мир'\n".as_bytes()`

Malformed bytes used by the test remain explicit raw bytes; valid Cyrillic remains UTF-8.

## Target-Mac acceptance matrix

1. Type `uv`, observe a single-row ghost; Right accepts the full suggestion without truncation and caret lands at the true end.
2. Type `uv `: the space is visible/neutral and caret moves normally.
3. Use `uv run summaries /existing/path --modes value`: `uv` green, `run` turquoise, ordinary text neutral, positively validated path pale green.
4. Delete from a wrapped draft back to one row; composer shrinks and stays vertically aligned.
5. Grow above the 50% cap; wheel and vertical-caret navigation scroll internally.
6. In multiline Editing, Up/Down move within visual rows; at the top, Up enters history browsing. While Browsing, Up/Down switch whole records. Down past newest restores the frozen draft/cursor.
7. Right accepts history preview; Left/mouse/Escape leave browsing according to the iteration-100 state-machine rules.
8. Exercise Cyrillic/emoji history records and confirm byte-exact cursor restoration and semantic ranges.
9. Run ordinary semantic DEBUG for latency checks. Use semantic paint TRACE only for renderer evidence.
