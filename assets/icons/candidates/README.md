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

`preview.png` shows the shipping icon and all five candidates side by side on a dark sheet.
Each candidate exists as an SVG plus 1024/512/256 PNGs.

Regenerate with:

```sh
just icons-variants          # or: make icons-variants
```

The generator is `tools/icons/generate_icon_variants.py`. Gradients are authored in OKLCH and
converted to sRGB there; SVG keeps the exact stops, and `rsvg-convert` (or CairoSVG) rasterizes.
`--check` verifies the expected files exist.

To promote a winner later, port its geometry into `tools/icons/generate_icons.py` so the ICNS and
iconset stay deterministic, then run `just icons` and `just icons-check`.
