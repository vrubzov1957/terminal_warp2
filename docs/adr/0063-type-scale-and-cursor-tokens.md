# ADR 0063 — One type scale and theme cursor tokens for chrome

- **Status:** accepted (iteration 159)
- **Date:** 2026-12-09
- **Related:** `crates/nexus-ui/src/theme.rs`, `crates/nexus-ui/src/workspace.rs`,
  `crates/nexus-ui/src/pane.rs`, `docs/working/nexus-terminal-iteration-159-working.md`

## Context

Chrome text sizes were literals (`11.0 * zoom` for tabs, `10.0 * zoom` for the pane header, 20 px
for a settings title). GPUI's rem size was fixed at `16 * zoom`, so gpui-component `text_sm`
(tooltips and component inputs) rendered at ~14 px — larger than tab labels — and ignored the
`ui_font_size` setting. The terminal cursor was always painted as a full block using the terminal
foreground, while `TerminalConfig.cursor_style` existed but was never read. The composer caret is
gpui-base's beam.

## Decision

1. **One `TextScale` derives from the effective UI font size.**
   `TextScale::from_ui_font_size(size)` exposes `body` (base), `rem` (×1.1), `tab` (×1.1),
   `pane_header` (×0.95), `settings_title` (×1.7) and `settings` (×1.0). The workspace root,
   horizontal/vertical tab labels, pane header, settings title/description and shortcut rows use
   it.
2. **The GPUI rem follows the same base.** `window.set_rem_size(TextScale::rem())` at startup and
   after a settings save, so `text_sm`/`text_xs` inside gpui-component shrink with the UI font
   instead of staying at 16 px. Tooltips are now smaller than tab labels.
3. **Terminal cursor color and shape come from the theme.**
   `Palette::terminal_cursor()` and `terminal_cursor_text()` expose the existing theme tokens.
   `TerminalCursorOverlay` carries the shape; the paint path draws a full cell (Block), a 1.5 px
   beam, or a 2 px underline, and a block cursor paints the glyph with the cursor-text color.
4. **The composer caret stays the gpui-base beam.** It already uses the theme accent through
   `apply_component_theme` (`colors.caret`). Forking gpui-base to draw a block caret in the editor
   is not worth the maintenance for a cosmetic option; the terminal grid offers all three shapes.

## Consequences

- `ui_font_size` and zoom now move tabs, headers, settings, tooltips and component inputs together.
- A narrow pane gets smaller tooltip text rather than a tooltip larger than its tab label.
- Light and dark themes both drive the cursor fill and cursor text; no hardcoded cursor color
  remains in the paint path.
- The composer caret is visually a beam even when the terminal is set to Block. This is documented
  in Settings and can be revisited only if the editor is replaced or patched upstream.

## Alternatives considered

- **Keep per-surface literals and patch tooltips individually.** Rejected: tooltip size comes from
  the component library's rem, so patching call sites cannot reach it.
- **Set a global component font size.** Rejected: it would shrink every component independently of
  the product scale and still leave the tab/header literals.
- **Fork gpui-base for a block composer caret.** Rejected for 159: a cosmetic caret does not justify
  a patched editor dependency; the terminal grid already honors the setting.
