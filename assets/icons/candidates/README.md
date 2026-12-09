# Application icon candidates

These are review candidates for the bright Rex-like icon. They are **not** wired into packaging;
`assets/icons/NexusTerminal.icns` and the deterministic `generate_icons.py` source remain the
shipping icon until a winner is chosen.

| Name | Gradient (OKLCH hue direction) | Notes |
|---|---|---|
| `nexus-aurora.*` | pink → violet → blue → cyan → mint | Closest to the Rex gradient range. |
| `nexus-solar.*` | lime → amber → coral → pink | Warmest; the glyph needs its stronger shadow. |
| `nexus-electric.*` | indigo → blue → cyan → green | Highest contrast for a dark desktop. |
| `nexus-lagoon.*` | teal → blue → violet with a translucent panel | The explicit glass/partial-transparency variant. |
| `nexus-orchid.*` | magenta → pink → orange → amber | Most saturated. |
| `nexus-fox.*` | amber → coral → rose | Geometric fox mascot. |
| `nexus-cat.*` | indigo → violet → amber | Night-cat mascot with whiskers. |
| `nexus-owl.*` | teal → blue → violet | Owl mascot with accent eyes. |
| `nexus-whale.*` | ocean blue → deep violet | Whale mascot with a water spout. |
| `nexus-rocket.*` | lime → amber → coral → magenta | Rounded launch mark for "new session". |
| `nexus-ghost.*` | cyan → blue → violet → pink | Friendly ghost with a wavy hem. |
| `nexus-jellyfish.*` | aqua → blue → violet | Jellyfish with four round tentacles. |
| `nexus-orb.*` | mint → cyan → indigo → violet | Smooth Nexus orb with two orbit rings. |

`preview.png` is a 4-column review sheet: the shipping icon, five prompt variants, and eight
mascot/abstract experiments. Each candidate exists as an SVG plus 1024/512/256 PNGs. The sheet
adds a blurred colour halo behind every tile so the OKLCH gradients read on a dark desktop.

Mascot silhouettes are drawn with curves and round caps, not sharp polygons. Their main fill is
`url(#glyph)`: opaque white at the top and about 62 % opaque at the bottom, so the gradient shows
through the lower body like the Rex dinosaur.

Regenerate with:

```sh
just icons-variants          # or: make icons-variants
```

The generator is `tools/icons/generate_icon_variants.py`. Gradients are authored in OKLCH and
converted to sRGB there; SVG keeps the exact stops, and `rsvg-convert` (or CairoSVG) rasterizes.
`--check` verifies the expected files exist.

To promote a winner later, port its geometry into `tools/icons/generate_icons.py` so the ICNS and
iconset stay deterministic, then run `just icons` and `just icons-check`.
