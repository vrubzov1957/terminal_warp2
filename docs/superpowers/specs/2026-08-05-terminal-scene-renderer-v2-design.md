# Terminal Scene Renderer V2 Design

## Problem

`report57log.md` proves that the iteration-57 direct renderer is not the normal scroll path. Most chunks are rejected by `terminal_ascii_chunk_source` and rendered by `DisplayFallback`, which rebuilds one GPUI `Div` per wrapped row and one child per style run every frame. The existing `PaneView::render` timer ends before GPUI layout, prepaint, and paint, so it cannot identify this cost.

## Root cause

The fast path is eligibility-based rather than representation-based. It accepts only printable ASCII without backgrounds, inverse video, underline, strikethrough, or hard wrapping. Real retained terminal output routinely contains long rows and ANSI decoration, so the expensive fallback remains the owner of normal scrolling.

## Architecture

1. Replace the ASCII-only source with a terminal-cell scene source that supports hard wrapping, tabs, backgrounds, inverse video, underline, strikethrough, printable Unicode grapheme clusters, and hyperlink metadata without semantic tree construction.
2. Keep semantic enrichment as an interaction overlay only for selection, search, syntax mode, styled mode, or Command-hover on one block.
3. Resolve glyphs during chunk preparation. Printable ASCII uses the fixed four-variant atlas; non-ASCII grapheme clusters use a typography-scoped dynamic glyph cache. Per-cell paint performs only indexed array reads.
4. Merge equal background and decoration cells into horizontal spans before paint, following the supplied Warp renderer’s scene-batching principle without copying AGPL code.
5. Add phase telemetry shared with paint closures: source-build/reject reasons, display/rich fallback construction, direct paint time, painted rows/glyphs/background spans/decorations, and cache activation ratio.
6. Back unchanged workspace topology polling off to a low idle cadence and measure topology/mascot wake cost independently.
7. Preserve GPUI `ListState` for this iteration. If the new telemetry still shows list layout/prepaint as dominant after direct-scene activation exceeds 95%, the next iteration must replace the list body with one custom `Element`; no more cache tuning is permitted.

## Correctness

- Chunk height equals visual wrapped row count.
- Wide graphemes advance by Unicode display width.
- Background and inverse styles remain visible on spaces.
- Underline and strikethrough are painted after backgrounds.
- Theme/typography changes invalidate prepared paint data.
- Selection/search/link semantics still use the existing rich path only for the affected block.

## Acceptance evidence

The next target log must expose:

- direct-frame ratio and fallback reason counts;
- source-build, fallback-build, direct-paint average/max times;
- painted rows/glyphs/spans per interval;
- workspace topology/mascot poll counts and average/max costs;
- no dead-code warnings introduced by this iteration.
