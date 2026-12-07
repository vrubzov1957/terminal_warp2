# Iteration 116 — terminal geometry, selection, font catalog, and presentation performance

Date: 2026-08-13

## Source and scope

Iteration 116 is based on the user-supplied `archive_v15.zip`, a formatted iteration-115 snapshot. The implementation follows `nexus-terminal-iteration-116-research-architecture.md` and uses the supplied Warp source only as an architectural reference. It does not replace Nexus terminal-domain ownership with renderer state and does not replace GPUI `ListState` or the pane-level `canvas` paint boundary.

The iteration addresses the remaining renderer CPU/geometry issues observed after iteration 115: live Rich row churn, text-selection fallback and horizontal shift, frame pacing, ambiguous emoji presentation, terminal font discovery/picker behavior, line-height editing, mascot invalidation, and the `snapshot_dirty` warning.

## Session presentation boundary

`nexus-session` now uses one stable 16.667 ms ordinary-output publication period rather than transcript-size cadence tiers. PTY ingest and projection remain independent of presentation cadence. Multiple ordinary frame requests inside one period are coalesced, while synchronized-output completion and critical lifecycle work retain bounded/immediate publication semantics. DEC 2026 bytes remain buffered before `ProjectionEngine::advance`, preserving synchronized-frame atomicity and the existing timeout/capacity escape hatches.

Projection diagnostics now distinguish PTY reads/projection advances, synchronized frames and bytes, snapshot publication, and frame-gate requested/emitted/coalesced counts. The dead `snapshot_dirty = true` immediately before watchdog publication is removed.

## Live terminal row damage and prepared-scene caching

Completed block output continues to use immutable content-addressed chunk caching. Running, unfiltered terminal output uses row-stable cache identities: block, absolute row, row content revision, wrap columns, and typography generation. A change to one Rich/progress row therefore does not invalidate the unchanged neighboring rows merely because the block-wide output generation advanced.

`TimelineOutputMerge` records a bounded changed-row extent, including structural resets and removed rows. Active row revisions replace and evict their obsolete source/paint revision instead of accumulating animation frames in history caches. When a running block becomes completed, its active-row entries are retired before the immutable completed cache is used.

The pane keeps one canvas and only the currently materialized/visible scene groups are painted. Overdraw remains deliberately small and bounded; the implementation does not introduce a second retained terminal renderer or a Metal-specific renderer without profiler evidence.

## Direct terminal text selection

Text selection no longer disables the direct terminal output renderer. Pointer selection is represented as terminal-cell spans and painted as rectangles in the same direct scene, using the same scene origin, measured cell width, and row height as glyphs/backgrounds. This prevents selection from changing text shaping/layout and removes the prior `rich-selection` element-tree cost for ordinary terminal rows.

The transcript needed to map/copy the selection is frozen and reused for the duration of an active drag rather than rebuilt each render. It is cleared when selection ends. Whole-block selection of a running program remains prohibited, while text inside the running terminal block remains selectable.

## Terminal glyph presentation and geometry

The terminal model remains authoritative for grapheme cell occupancy. Renderer shaping cannot create extra terminal columns. Dynamic glyph positions are normalized back to the terminal cell origin.

For a one-cell grapheme that does not explicitly request emoji presentation, the centralized font policy permits a text-presentation retry when platform shaping chose an emoji glyph. The retry uses VS15 only as a renderer-side shaping request; it does not mutate the terminal model or program output. Explicit VS16, ZWJ and wide sequences retain emoji semantics. Diagnostic glyph tracing reports codepoints, model cell width, requested family, shaped font IDs/emoji state, and the selected presentation mode.

## Font catalog and picker

System font names are captured when `WorkspaceView` is created and classification begins before the picker is opened. Candidates are accumulated privately and published atomically when the scan is complete, so opening Settings cannot grow the dropdown family-by-family. The picker is a fixed-size root overlay with its own scroll area and stable Loading state; it no longer participates in Settings column layout and therefore cannot push `Terminal font size`, `TERM`, `Scrollback`, or `Line height` downward.

Candidate filtering rejects obvious symbol/icon/emoji-only families before conservative renderer width/terminal-character probes. Picker rows use the UI font for stable labels. Search filters the already discovered snapshot instead of rescanning OS fonts. Escape/outside click closes the overlay and Up/Down/Enter own keyboard navigation while it is open.

Real, usable `Hack` is sorted first. If the user never customized the terminal family, runtime preference remains Hack and a fallback is not persisted as a manual choice. The authoritative `archive_v15.zip` still contains zero-byte Hack placeholders, so startup keeps the existing all-four-faces non-empty guard and never registers invalid font bytes. A system-installed Hack remains discoverable and usable.

## Line height

The terminal line-height default is centralized at 1.20 with a finite bounded domain of 0.90..2.50. Settings exposes a compact numeric editor as well as minus/plus controls. Manual input accepts comma or dot decimal input, applies only finite validated values, commits on Enter/blur, restores the active valid value on invalid input, and Escape restores without applying bad geometry.

Stepper actions snap off-grid values to a 0.05 grid: for example 1.17 + becomes 1.20 and 1.17 - becomes 1.15. Reset uses the same domain default constant. Existing explicit user values remain valid instead of being silently migrated just because the product default changed.

## Workspace animation invalidation

The mascot clock is suppressed while the active terminal pane has a running job, as well as for reduced motion and inactive windows. This keeps a workspace-wide mascot `notify` loop out of the sustained terminal-output presentation budget while preserving mascot animation when terminal output is idle.

## Validation and performance protocol

Iteration 116 adds:

- `tests/fixtures/terminal-glyphs-116.py` for plain/VS15/VS16 fast-forward, hourglass, adjacent emoji, flag, ZWJ/skin-tone and right-edge-following ASCII cases;
- `scripts/perf-iteration-116.sh` for matched Nexus/Warp release/profile measurements and trace-off enforcement;
- `scripts/validate-iteration-116.py` for architecture/source contracts.

Correctness diagnostics and performance benchmarks are intentionally separate. CPU comparisons must run with semantic/glyph TRACE disabled and use matching machine, power mode, dimensions, font, size, line height, shell, Rich workload and history fixture. Target gates from the research plan remain Nexus Rich/selection/cold-scroll CPU at roughly no more than 1.3x Warp, p95 input-to-paint at or below 16.7 ms under normal load, and p95 PTY-to-frame at or below 33 ms.

Native `cargo fmt/check/clippy/test/build` and matched Instruments profiling remain target-host gates when the packaging environment does not provide the Rust/macOS toolchain.
