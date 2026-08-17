# Nexus terminal fallback pack

The bundled set is deliberately small and mirrors the fallback roles used by the Warp reference:

- `HackNerdFont-Regular.ttf`, `HackNerdFont-Bold.ttf`, `HackNerdFont-Italic.ttf`,
  `HackNerdFont-BoldItalic.ttf` — family **Hack Nerd Font**, used for terminal PUA/Nerd glyphs.
- `NotoColorEmoji-Regular.ttf` — deterministic color-emoji fallback for explicit emoji presentation
  and pictographic ranges.
- `NotoSansSymbols2-Regular.ttf` — Braille and technical symbols, plus capability-driven
  presentation-neutral fallback when the same plain scalar is available as a text glyph. Explicit
  VS16/ZWJ/keycap sequences remain color emoji.

`HackNerdFontMono-*` and `HackNerdFontPropo-*` are intentionally not bundled: the reference uses
`Hack Nerd Font`, and carrying three parallel distributions would be dead weight. Base terminal text
continues to use Hack 3.003 from `../hack/`.

`manifest.toml` records exact byte sizes and SHA-256 values for the bundled payloads. Startup still
validates the SFNT headers before registration so a damaged package degrades explicitly rather than
silently selecting a different system font.
