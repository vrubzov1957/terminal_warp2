# Iteration 112 — Workspace Search grouped matches and compact Review header

**Date:** 2026-08-12

## Scope

Iteration 112 follows target-macOS acceptance of iteration 111. The native build is confirmed by the tester; this pass changes only Workspace Search result semantics and Search Review chrome. No dependency, terminal renderer, PTY, SSH, or persistence architecture is changed.

## Path-result semantics

`Cmd+Shift+F` Combined search still combines path-name and content providers, but the path provider now evaluates the query against only the leaf file/directory name. Parent directories are display context only. This prevents fuzzy matches assembled across unrelated path components. The first row displays the matching leaf and highlights only that leaf; the second muted row displays the parent directory without query highlighting.

## One row per path, all content locations retained

The picker remains file-deduplicated, but deduplication no longer discards later matches. Nexus keeps the bounded raw search matches and derives one overlay row per relative path. Group projection is built in one pass over the bounded match set rather than rescanning the full result set once per file. If a path has content matches, they are preferred over its path-name result and retained as ordered variants. The row renders `n/total` immediately before the provider badge when more than one content location exists.

Plain `Tab` while Workspace Search is active cycles only the selected file's content variants and wraps. It changes the row excerpt/location and counter without changing the selected file or mutating the composer. Enter continues to open Search Review. A dedicated Workspace Search key context/action plus the captured Input `IndentInline` path prevents normal completion/input Tab handling from winning while this overlay is active.

## Search Review chrome

The previous two-level top chrome is collapsed into one 40 px header. Its left side is a single ellipsized context label (`Search · query · selected path[:line:column] · file count`). The right side contains short `Open`, `Folder`, `Full/Matches`, and `Esc` controls. The selected-file toolbar below it is removed. The result sidebar remains hidden by default and can still be revealed from the narrow left rail.

## Highlight/render invariants

Iteration 111's preview performance model remains unchanged: file I/O, line splitting, statistics, and match discovery happen in the bounded preview worker. Full-file rows stay virtualized with GPUI `uniform_list`; render helpers consume precomputed ranges and perform no filesystem reads, query rescans, or unconditional `cx.notify()` calls.

## Validation

Dependency-free validation covers leaf-only path matching, grouped content variants, active-variant preservation, Tab routing/key context, the single compact Search Review header, and preservation of worker/virtualized highlighting boundaries. Native `fmt/check/clippy/test` still must be run on the target Mac for this exact result archive before promotion.
