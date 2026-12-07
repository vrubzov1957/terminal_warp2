# Iteration 111 — Workspace Search review and bottom-anchored composer picker

**Date:** 2026-08-12

## Scope

This iteration follows target-macOS testing of iteration 110. It repairs the reported GPUI color-type compile error and tightens the Workspace Search (`Cmd+Shift+F`) picker/review UX without changing the search service or adding dependencies.

## Search picker geometry

Workspace Search is a composer-owned overlay, like command history. Ranked storage remains best-first, but visible rows are painted in reverse order so rank 1 sits directly above the shared composer. Keyboard and wheel direction use the same inversion policy; rank/footer semantics remain unchanged. Completion and file pickers keep their normal top-down geometry.

## Search Review modes

Search Review now starts with the result sidebar hidden. The narrow left rail can reveal it explicitly. The selected file has two preview modes:

- **Matched context** — bounded hunks around the search-service result lines.
- **Full file** — all lines from the selected readable text file, with every literal fixed-string occurrence highlighted.

The mode toggle is placed immediately left of `Open file`. Directories, binary files, oversized files, and unavailable previews do not expose the full-file toggle.

## Highlighting and render cost

File reading, line splitting, text statistics, and literal match-range discovery happen in the existing bounded preview worker. The renderer receives immutable `Arc` data and does not read files or rescan the query.

Matched-context rendering remains bounded by the original search result lines. Full-file mode uses GPUI `uniform_list`, so only the visible fixed-height rows are materialized. Match ranges are normalized once per rendered row before producing small foreground/background segments. There is no unconditional `cx.notify()` in preview rendering.

Path-only results intentionally do not fabricate content highlights even when the path query also happens to occur in file contents.

## Compact viewer chrome

Search Review context rows and hunk headers use a denser layout. A fixed bottom status strip shows line count, character count, and file extension from the same worker-read file snapshot, plus the active preview mode.

## Validation note

The packaging environment has no Rust toolchain or macOS GPUI runtime. Dependency-free validators cover the reported `Rgba -> Hsla` call-site repair, inverted picker policy, worker/virtualization boundary, full-file highlight model, compact rows, status strip, and hidden-by-default sidebar. Native `fmt/check/clippy/test/build` and live macOS acceptance remain required before promotion.
