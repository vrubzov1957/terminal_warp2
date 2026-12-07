# ADR 0043 — libghostty-vt behind the surface seam: runtime selection, engine rows, archive at completion

- **Status:** accepted (iteration 150)
- **Date:** 2026-12-07
- **Supersedes:** none
- **Related:** ADR 0039 (libghostty-vt spike), ADR 0042 (line-exact timeline), iteration 146 report

## Context

Iteration 146 proved that `libghostty-vt 1.0.2` links and passes a small text corpus against the
shipping `alacritty_terminal` surface on macOS, Linux and Windows. Iteration 150 had to decide how
the engine becomes selectable without forking the application, and how a Ghostty pane feeds the
block model and the durable archive.

The shipping surface (`TerminalSurfaceHandle`, renamed internally to `AlacrittySurface`) owns much
more than parsing: block anchors in a monotone absolute row space, live output capture, reflow
carry-over, damage tracking, row materialization and the frame contract consumed by `nexus-ui`.
Replacing it required either generalizing that whole state machine or implementing the frame
contract a second time. The BTI/ghostty 1.0.2 C API also differs from what the 146 spike used: it
now exposes render-state dirty rows, resolved styles/colors, per-cell graphemes and hyperlinks,
tracked grid references, scrollback row counts and mode queries.

## Decision

### 1. One frame contract, two implementations, selected at runtime

`TerminalSurfaceHandle` becomes a thin wrapper over an internal enum:

- `Alacritty(AlacrittySurface)` — the existing implementation, unchanged and still the default;
- `Ghostty(GhosttySurface)` — behind the `vt-ghostty` Cargo feature.

Selection order: `NEXUS_VT_ENGINE` environment override → `terminal.vt_engine` in the user config →
`alacritty`. A Ghostty request in a build without the feature, or an initialisation failure, logs a
warning and falls back to alacritty. The default build has no C dependency and no second codepath
compiled in.

### 2. The neutral contract widens to a structured snapshot

`nexus-vt-engine::VtEngine` gains `snapshot() -> VtSnapshot`: styled runs with grapheme widths,
resolved colors (`Default` / `Rgb`), cursor, modes (`VtModes`), dirty state, scrollback/total rows.
`viewport_lines()` stays for diagnostics. Colors are compared as resolved RGB, while palette
indices are resolved through the same product palette in both adapters, so the corpus is
theme-independent.

The corpus grows from 8 text cases to 14, covering colors/attributes, 256-color and truecolor,
combining marks and wide glyphs, hyperlinks, the alternate screen, mouse/input modes and a growing
resize. ZWJ/regional-indicator width divergence is documented and tested separately (text must
match; alacritty advances each codepoint).

### 3. Block capture comes from engine scrollback, not a guessed live capture

The Ghostty surface does not wrap `LiveOutputCapture`. At completion it materializes the block's
absolute row range directly from the engine (`anchor..max`) and the session appends those rows to
the SQLite archive. This is the "remove the scroll guessing" step from the iteration plan: progress
renderers can redraw with `CR` and scroll regions without a duplicate-row counting problem.

The only per-write bookkeeping is the trim counter. Input is fed in newline-bounded chunks of at
most 256 lines; a tracked grid reference on the row above the viewport separates appended rows from
trimmed rows even after the scrollback ring reaches its cap. Without that split a capped ring makes
`history_after - history_before` ambiguous and silently shifts every block anchor.

### 4. Absolute row space and block semantics stay identical

The Ghostty state keeps the same concepts the UI already expects:

- `absolute = trimmed_total + screen_y`;
- an anchor starts at cursor+1 until an OSC 133;C boundary confirms the exact output row;
- the live extent grows from cursor and dirty rows, but never above the anchor while unconfirmed;
- resize freezes the still-resolvable block into a carry-over, resizes the engine (which reflows the
  primary screen), rebases the absolute space, and re-anchors at the cursor;
- alternate-screen pixels are never frozen into the transcript; a force-killed TUI leaves the alt
  screen before the next block and the completion path reports the unreachable range as truncated.

### 5. Retention stays engine-owned, trims stay explicit

The Ghostty terminal is created with the configured line and byte limits. `trim_history(keep)`
lowers the engine limit and adds the observed drop to `trimmed_total`; rows cached above the new
floor are evicted. The row memo is keyed by absolute id and only caches immutable history rows;
damaged viewport rows and trims invalidate it. The global `GridBudget` is not reserved for Ghostty
panes in this iteration (alacritty keeps the fair-share accounting); this is recorded as a
follow-up rather than silently claiming cells the engine does not use.

### 6. Theme changes are pushed into the engine

Alacritty stores color indices and resolves them at frame time. Ghostty stores concrete styles, so
the surface compares the current product palette on each advance/frame and re-applies it (clearing
the row memo) when the active theme changed. Horizon / Horizon Bright / Legacy keep working without
a restart.

## Consequences

### Positive

- Engine choice is a config/env decision with automatic fallback; the default build is unchanged.
- The parity corpus is structured (cells, styles, colors, cursor, modes), not just strings.
- Completed blocks materialize from authoritative engine scrollback; no live capture duplication.
- Theme switching and the 149 row contract are preserved on the Ghostty path.

### Negative / accepted

- The Ghostty path snapshots up to `max_live_lines` rows per frame with grid-reference FFI calls.
  A memo bounds this to new/damaged rows, but a full cold block is slower than alacritty's cached
  materialization.
- Commands longer than the scrollback budget are archived as a bounded tail and flagged truncated;
  alacritty's live capture still keeps a longer prefix while the command runs.
- Selection and mouse encoding remain UI-side (they already consume `TerminalModes`, not engine
  selection state).
- `GridBudget` fair-share accounting is alacritty-only for now.

### Follow-ups

- Milestone B2: move the Ghostty snapshot to the render-state cell iterator (bulk cells) if
  grid-reference traversal shows up in profiles.
- Reserve `GridBudget` cells for Ghostty panes or formally retire the global budget.
- Per-OS CI matrix staging the library and running the corpus (still the anti-drift gate).
- Selection parity: Ghostty exposes `ghostty_terminal_set(SELECTION)` and row selection data; the UI
  currently selects rendered transcript text.
