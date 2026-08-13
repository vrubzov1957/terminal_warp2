# Iteration 113 — Search correctness, Next Command persistence, terminal presentation, typography and update foundation

Date: 2026-08-13

## Scope

Iteration 113 implements the engineering plan from `nexus-terminal-next-iteration-research-architecture.md` on top of iteration 112. The work deliberately keeps the existing authoritative boundaries: filesystem search stays in `nexus-workspace-search`, behavioral transition data stays in `nexus-history`, terminal cell geometry stays in the terminal projection/transcript model, rendering only consumes that geometry, application scaling stays in configuration/root layout, and update installation is isolated behind a new typed service boundary.

## Search and picker interaction

Path discovery no longer uses subsequence fuzzy matching. A path candidate is eligible only when each query token occurs as a contiguous, case-insensitive substring of the leaf file/directory name. Parent directories remain presentation context and never contribute characters to the path match.

Grouped content results continue to represent one file as one picker row. When that row has multiple in-file locations, the existing `n/N` state is preceded by an accent `TAB` badge. `Tab` remains modal to Workspace Search and only advances the already materialized in-file variant; it does not repeat filesystem search or enter the shell/completion path.

## Next Command reliability

The completion edge and prediction-consumed state are now separate. Permanent suppressions (disabled, non-user, private/incognito and sensitive commands) consume the completed block. `DraftBusy` and transient prompt unavailability do not. They retry on semantic editor/prompt lifecycle edges rather than through a timer/poll loop.

Exact `A → B` observations are also persisted in SQLite as derived history data. The transition index stores bounded command/context fields already allowed by history policy, separates local and remote contexts, counts actual chronological transitions instead of abusing deduplicated command `repeated_count`, survives process restart, and participates in history clear/delete semantics. No terminal output is stored in the transition table.

## Terminal Unicode geometry and emoji shaping

`StyledRun` now transports one authoritative terminal-cell width per transcript grapheme. The terminal transcript owns 1/2-cell decisions, including emoji-presentation selector U+FE0F, wide graphemes and right-margin behavior. Renderer code consumes those widths when present and only uses its Unicode-width fallback for synthetic/non-terminal lines.

Font shaping still receives the complete grapheme/emoji sequence so the platform fallback shaper can select the appropriate glyph/font. Shaping output does not redefine terminal occupancy. An opt-in `NEXUS_TERMINAL_GLYPH_TRACE` trace records codepoints, model cell width and selected font identity without logging arbitrary terminal text.

Regression coverage includes VS16 width upgrades, right-edge atomic wrap, ZWJ/flags and multiple emoji sequences without scalar-count inflation.

## Synchronized Rich-style presentation

DEC private mode `?2026` is represented in authoritative terminal modes. PTY bytes continue to be parsed immediately and losslessly while the mode is active, but ordinary presentation snapshots are held until the synchronized region closes. A 100 ms watchdog publishes a coherent current state if a producer leaves the mode open indefinitely. A final dirty state is also flushed on EOF.

Normal publication cadence is now 16 ms, with 24/33/33 ms bounded pressure tiers. This changes presentation coalescing only; it does not introduce a raw-byte staging buffer or delay PTY ingest. A representative Rich-like fixture covers a synchronized carriage-return rewrite containing emoji.

## Running-block selection

Whole-block selection now has one common eligibility predicate. A currently running block cannot be selected by ordinary click, modifier/range selection or context-menu preparation. Any stale whole-block selection state is removed if encountered. Character/text drag selection remains independent and therefore still works for live output.

## Font catalog and Hack default

The old small hard-coded terminal font list is replaced by a cached system font catalog sourced from GPUI's renderer font names. Families are incrementally probed through the same text shaper to verify fixed advance and the searchable Settings picker is populated from that cache. Enumeration/probing is not performed in terminal render frames.

Hack is now the preferred uncustomized terminal family. Four stable bundled-face paths are registered by the app only when all four files contain data. The packaging environment could not fetch the official release, so this iteration intentionally contains zero-byte TTF placeholders as explicitly permitted by the iteration request. With placeholders, Nexus uses an installed system Hack when present and otherwise falls back at runtime to Menlo without persisting the fallback as a user choice. A manual font selection sets `font_family_customized` and is preserved.

Before real Hack binaries are distributed, all four files must be replaced from one verified official release and its complete upstream license notices added. The repository never attempts to load the zero-byte placeholders as font data.

## Line height and coherent zoom

Terminal line height remains a terminal-domain setting and now has a direct Settings stepper plus reset-to-default action. Existing terminal/prompt/viewport geometry consumes the same line-height value.

`Cmd+=`, `Cmd+-` and reset now change one persisted application zoom factor rather than independently mutating only text sizes. Effective terminal/UI font size and root `rem` scale derive from that factor, and the main tab/chrome/mascot geometry is scaled from the same generation. Applying the config propagates once to open panes so PTY resizing follows normal pane config application rather than a per-frame resize path.

## Update mechanism foundation

A new `nexus-update` crate provides a pure typed state machine, versioned manifest/asset/signing models, source and installer traits, install-mode detection, SHA-256 verification, platform-signature boundary, explicit staging/apply transitions and stale-stage cleanup.

No production update endpoint, network source, silent background apply or self-overwrite implementation is enabled in this iteration. Default configuration is stable/manual with an empty manifest URL. Managed package installations are explicitly prohibited from self-overwrite. Settings only exposes the configured policy/install mode/foundation status while a signed release source remains undecided.

## Performance invariants retained

- Path matching operates on bounded candidate leaf names and never performs filesystem I/O from rendering.
- Workspace Search `Tab` advances existing row state only.
- Next Command SQLite work runs on completion/retry semantic edges, not per keystroke.
- Terminal cell width is decided once in the terminal model; glyph shaping does not alter wrapping.
- DEC 2026 suppresses snapshot publication, never PTY ingest.
- System font discovery is cached/incremental and outside terminal paint.
- Zoom applies one coherent configuration/layout generation.
- Updater work is not part of normal terminal startup and no network source exists by default.

## Required target acceptance

The source-level work is not a substitute for target validation. On macOS, run the full fmt/check/clippy/test/build gates, then validate the exact user Rich program, Next Command across application restart, installed font discovery (including Courier New/PT Mono/Andale Mono where installed), Cyrillic/emoji fallback, 80/100/125/150% zoom geometry, line-height/PTy dimensions, running-block text vs whole-block selection, and DEC-2026 repaint/snapshot metrics against iteration 112.
