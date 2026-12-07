# Iteration 70 — exact submit tail and grapheme-cell width

## Scope

This iteration is deliberately narrow and continues from the tested iteration-69 candidate:

1. Pressing Enter in the native composer must move the block timeline to the true bottom of the newest history, even when the user was reading older blocks.
2. Emoji and other multi-scalar grapheme clusters must consume terminal grid width by grapheme/cell semantics rather than UTF-8 byte or Unicode-scalar count.
3. Iteration-59 virtualization/direct-render performance contracts must remain unchanged.

## Exact tail on native command submit

The existing `pending_scroll_to_tail` path intentionally uses `scroll_to_reveal_item(last)` for ordinary live-tail follow and other reveal operations. That is not strong enough for an explicit command submission when the last virtual item is variable-height: revealing part of the last item is different from placing the timeline at its exact tail.

Iteration 70 adds a submission-specific one-shot flag. After a successful native composer submission, render uses GPUI's own bottom sentinel (`ListOffset.item_ix == item_count`) through the existing `ListState`. This is O(1), does not measure the full history, does not create a second scroll model, and leaves subsequent appended running output in GPUI's normal bottom-follow state. The older general tail-reveal path remains separate.

## Grapheme width

The supplied Warp source was reviewed only as an architectural reference. Its terminal grid keeps UTF-8 byte length and terminal cell width as separate grapheme metadata, with a grapheme occupying at most two terminal cells. Nexus already groups combining marks, modifiers and ZWJ sequences in its semantic transcript, but some presentation paths recalculated width from text and did not explicitly enforce the terminal-grid maximum.

Iteration 70 centralizes the local invariant in the two existing hot domains:

- `nexus-terminal` projection/transcript: a printable grapheme uses `UnicodeWidthStr` but is clamped to 1..=2 terminal cells, both when first printed and when further Unicode scalars extend the previous grapheme.
- `nexus-ui` terminal presentation: live-row width comparison, wrapping, direct-scene placement and pointer column-to-byte mapping all use the same 1..=2 grapheme-cell rule.

This deliberately avoids font shaping or allocation in the width-estimation hot path. Font shaping remains responsible only for actual glyph paint templates, while terminal layout remains grid-based.

## Performance invariants retained

- `TIMELINE_OUTPUT_CHUNK_LINES = 24`.
- `TIMELINE_VIEWPORT_CACHE_LIMIT = 256`.
- GPUI `ListState` remains the only timeline scroll model.
- Display-first direct renderer remains the normal output path.
- No `measure_all`, whole-transcript materialization, new timer, background worker or dependency was added.
- Iteration-69 repaint coalescing and adaptive snapshot cadence are unchanged.

## Target acceptance

On the target Mac:

1. Scroll far upward, type a new command, press Enter, and verify the timeline immediately lands at the exact newest tail and continues following the running block.
2. Repeat with a huge history to ensure the jump is immediate and does not scan/measure the whole list.
3. Print simple emoji, skin-tone sequences, flags and ZWJ sequences such as `🧑🏿‍🦰👩‍🦲🧔🏿‍♂️`; verify following text starts at the correct terminal cells and wrapping does not reserve one cell per Unicode scalar.
4. Re-run the iteration-59 huge-output scrolling fixture and the iteration-69 Rich animation CPU fixture to ensure no performance regression.
