# ADR-0054: Terminal colors are client-resolved palette references

**Status:** accepted · **Date:** 2026-12-09 · **Iteration:** 156D

## Context

The daemon owns the VT model and serializes `TextStyle` into snapshots, captures and the output
archive. Until 156D that style carried `RgbColor`, and the daemon resolved ANSI indices through its
own `TerminalPalette` before writing them. The model was already wrong for the product:

- A remote daemon has its own theme, so ANSI output from that host was tinted by the daemon's
  palette instead of the client's.
- Two clients attached to one daemon could not show different themes for the same pane.
- Switching the GUI theme did not recolor existing output, because the RGB was already frozen.
- The archive stored a palette snapshot rather than what the program actually emitted.

Rex solves this the same way: a terminal cell keeps an ANSI index/palette reference, and the
front end resolves it with the user's theme. All 41 Rex themes were already ported to
`assets/themes/nexus-themes.json` and carry 16 ANSI colors, so the client has enough data.

## Decision

**Carry `TerminalColor::{Indexed { index }, Rgb { r, g, b }}` and resolve it in the client at paint
time.**

- `TextStyle.foreground/background` become `Option<TerminalColor>`. There is no parallel RGB field
  and no legacy serde arm. The serde shape is tagged:
  `{"kind":"indexed","index":1}` and `{"kind":"rgb","r":9,"g":8,"b":7}`.
- `0..=15` resolve through the client's current theme `ansi[16]`; `16..=255` use the standard xterm
  ramp until an extended theme palette is introduced; `Rgb` is absolute truecolor.
- The daemon and both VT adapters preserve indices. Alacritty maps `Color::Spec` to `Rgb` and
  `Color::Indexed`/`Named` to `Indexed`. Ghostty's `GHOSTTY_STYLE_COLOR_PALETTE` tag exposes the
  palette index, so it returns `VtColor::Palette(index)` rather than the engine's RGB.
- The GUI resolves through `nexus_ui::theme::terminal_color` (`TerminalColor::resolve`) for both
  the DOM renderer and the fast terminal scene. The scene row signature includes the active theme
  key, so a theme switch rebuilds cached rows and recolors live and archived output without a
  daemon round-trip.
- `PROTOCOL_VERSION` is 4: a 3 peer cannot decode the tagged style. Every remote helper must be
  rebuilt and reinstalled.
- The output archive moves to `nexus-binary-deflate/2` with an explicit color tag (`0` none,
  `1` indexed + `u8`, `2` RGB + three bytes). Runtime reads accept only v2.
- Old data is migrated by a one-off local tool, `tools/migrate-terminal-colors`, not by the app:
  it backs up both stores, rewrites `open-sessions.json` color objects, decodes every v1 chunk,
  re-encodes it as v2, recomputes the CRC and updates the encoding. An unmigrated output store is
  disabled at open with an actionable message; an unmigrated topology returns
  `LegacyColorEncoding`. Deleting the archive is an accepted alternative when history is
  disposable.

## Consequences

- Remote panes and multiple clients now render the client's theme, not the daemon's.
- A theme switch is a pure client repaint; no daemon restart or archive rewrite is needed.
- The archive preserves terminal semantics (index vs truecolor) and no longer depends on the
  daemon's theme at capture time.
- Old archives must be migrated or deleted. This is a deliberate hard break: a runtime fallback
  would keep a second color model alive forever and silently preserve the wrong-daemon tint.
- The extended 256-color theme palette, "force theme palette for text" and Rex-style contrast
  correction are follow-ups. 156D pins 16–255 to xterm for a stable wire contract.
- 156D is orthogonal to 156C-2. It changes the frame/archive color contract; 156C-2 still owns
  GUI layout adoption and `nexus new|run|split`.
