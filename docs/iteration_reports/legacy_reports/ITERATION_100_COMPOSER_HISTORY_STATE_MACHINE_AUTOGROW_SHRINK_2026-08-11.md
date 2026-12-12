# Iteration 100 — Composer history state machine and AutoGrow shrink

## Scope

Iteration 100 starts exclusively from the user-provided `archive_v99.zip`. The goal is to preserve the now-working native multiline composer while restoring the pre-multiline shell history UX and fixing the remaining asymmetric height behavior when text becomes shorter or empty.

## Root causes in `archive_v99`

### History

Iteration 97 correctly stopped shell history from stealing Up/Down while a soft-wrapped editor was multiline, but it encoded that safety as `visual_rows == 1`. That made visual shape part of history state. Once a draft or recalled command wrapped, Up/Down could no longer behave like shell history even when the user was explicitly browsing it.

The corrected invariant is different: **visual rows decide only whether editing may enter history; they do not decide whether an already active history session may continue**.

### Shrink

The composer host height was read from the cached native AutoGrow row field. A long wrapped command could therefore leave the host geometry pinned if that cached row count and the current `TextWrapper` diverged on a shortening/programmatic path. Growth appeared to work because new wrapped rows forced expansion; the reverse transition was not equally defensive.

Iteration 100 makes current wrapped content the host geometry truth and adds an idempotent native reconciliation seam. The existing half-window maximum and native scroll state remain authoritative.

## State machine

### `Editing`

Normal state. `InputState` owns cursor, selection, soft-wrap movement and internal scrolling.

Transitions:

- `Up`, collapsed caret on visual row 0, prefix matches exist → `Browsing` at newest match.
- `Up` on any later visual row → native `MoveUp`.
- `Down` → native `MoveDown`; a fresh live draft cannot have a newer history record.
- selection + Up/Down → native editor; history does not steal selection movement.

### `Browsing`

Frozen fields:

- ordered prefix-match candidates;
- candidate index;
- original draft string;
- original UTF-8 cursor byte.

Transitions:

- `Up` → older candidate, regardless of candidate hard/soft line count.
- `Down` → newer candidate.
- `Down` past newest → restore frozen draft and cursor, then `Editing`.
- `Right` → keep current preview, accept it as the editable draft, then `Editing`.
- `Left` → keep current preview, switch to `Editing`, then allow native `MoveLeft`.
- mouse click → keep current preview, switch to `Editing`, then allow native mouse caret placement.
- `Escape` → restore frozen draft/cursor, then `Editing`.
- real typing/backspace/paste/IME mutation → current preview becomes normal edited content and state returns to `Editing`.
- Enter / Shift+Enter / Tab → commit the visible preview as current editable text before normal submit/newline/completion behavior.

## Cursor restoration

The frozen cursor uses the existing byte-offset model because editor snapshots and semantic ranges are UTF-8 byte based. Programmatic restoration floors the saved offset to a valid UTF-8 character boundary and converts it to the native `Position` only at the `InputState` boundary. This preserves Cyrillic and emoji without treating byte offsets as character indices.

## Visual-row boundary

The narrow pinned `gpui-component 0.5.1` seam now exposes:

- current wrapped visual row count;
- current caret soft-wrapped visual row;
- whether native selection is non-empty;
- idempotent AutoGrow row reconciliation.

No custom line-wrap calculation is duplicated in Nexus. The caret row is derived from `TextWrapper::offset_to_display_point`, the same representation used by the native editor for soft wrapping.

## AutoGrow behavior

Host geometry uses current `TextWrapper` rows clamped to native AutoGrow min/max. On every composer `InputEvent::Change` and every programmatic history/value replacement, Nexus asks the native mode to reconcile from that wrapper.

Expected progression is symmetric:

`1 → 2 → 3 → ... → max_rows → internal scroll`

and then, when content is deleted:

`internal scroll → ... → 3 → 2 → 1`.

An empty draft therefore returns to the one-row minimum. The full composer still cannot exceed 50% of the window; beyond the native max row count, the existing `InputState` scroll/cursor-reveal implementation remains the only scroll owner.

## Edge cases deliberately covered

- multiline recalled history entries continue browsing with Up/Down;
- moving left from a preview stops candidate switching before the native caret move;
- clicking a preview stops candidate switching before native mouse placement;
- accepting with Right does not leave a latent old-prefix history index;
- Escape and Down-past-newest restore the original cursor, including UTF-8 drafts;
- selected text at the top visual row is not replaced by history;
- typing while previewing exits browsing without restoring the old draft;
- clearing after soft wrapping collapses to one row;
- programmatic clear after submit follows the same shrink path;
- half-window overflow still scrolls internally rather than growing the footer without bound.

## Target-Mac acceptance matrix

1. Type a command that soft-wraps to at least 5 rows. Delete it gradually and verify visible composer height contracts 5→4→3→2→1; clear fully and verify one row.
2. Type `uv`; Up → newest `uv...` match, Up → older match, Down → newer match, Down past newest → exact original `uv` with original cursor.
3. Repeat with an empty starting draft; Down past newest must restore empty input.
4. Recall a multiline history command. While browsing, Up/Down must switch candidates instead of moving within the recalled command.
5. On a multiline editable draft, place the caret on a middle soft-wrapped row. Up/Down must move the caret. Only Up from visual row 0 may enter history.
6. With selected text on visual row 0, Up must remain editor-owned.
7. While previewing history, press Left. Preview stays visible, caret moves left, subsequent Up/Down navigate wrapped rows until a valid history boundary is reached.
8. While previewing history, click in the middle. Preview becomes editable and caret lands at the click.
9. While previewing history, press Right. Preview is accepted unchanged. For a single-line accepted command, the next Up searches history using that accepted command as the new full prefix.
10. While previewing history, press Escape. Original draft and exact cursor return.
11. Repeat cursor restore with `echo 🦀 Документы` and cursor inside the Cyrillic suffix.
12. Grow beyond the 50% window cap and verify wheel scroll plus caret auto-reveal remain native and stable.
13. Resize the window and change terminal font size while multiline; max rows and internal scroll must reflow without losing history state unless the text itself changes.

## Native gates

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
just run
```
