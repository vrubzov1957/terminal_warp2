# Nexus terminal fallback pack

Iteration 118 uses the smallest set from the supplied downloads that reproduces the Warp reference roles:

- `HackNerdFont-Regular.ttf`, `HackNerdFont-Bold.ttf`, `HackNerdFont-Italic.ttf`,
  `HackNerdFont-BoldItalic.ttf` — family **Hack Nerd Font**, used for terminal PUA/Nerd glyphs.
  These four faces match Warp's referenced family and preserve bold/italic style without substituting
  the Mono or Propo distributions.
- `NotoColorEmoji-Regular.ttf` — deterministic color-emoji fallback, including U+23E9..U+23F3.
- `NotoSansSymbols2-Regular.ttf` — Braille and technical-symbol fallback.

`HackNerdFontMono-*` and `HackNerdFontPropo-*` are intentionally not part of the application pack:
the reference uses `Hack Nerd Font`, and bundling three parallel distributions would be dead weight.
Base terminal text continues to use Hack 3.003 from `../hack/`.

The six TTFs in this source package may be zero-byte placeholders. Replace them with the real downloaded
files **without renaming**. Startup validates each sfnt payload. Missing/empty/corrupt faces are not
registered and the diagnostics report degraded system fallback instead of falsely claiming parity.
