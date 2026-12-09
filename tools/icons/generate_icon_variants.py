#!/usr/bin/env python3
"""Generate bright OKLCH gradient application-icon candidates.

The candidates live next to the shipping icon in ``assets/icons/candidates``. The shipping
``NexusTerminal.icns`` is not touched: the team picks a candidate first, then the winner can be
moved into ``tools/icons/generate_icons.py`` as the deterministic source of truth.

The gradient stops are authored in OKLCH so the perceived brightness rises smoothly across hues
instead of dipping through the sRGB gamut. Python converts each stop to sRGB and emits a plain
SVG; ``rsvg-convert`` (or CairoSVG when available) rasterizes the SVG, and Pillow builds the
contact sheet.

Usage:
    uv run --project tools/icons python tools/icons/generate_icon_variants.py
    uv run --project tools/icons python tools/icons/generate_icon_variants.py --check
"""
from __future__ import annotations

import argparse
import math
import shutil
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "assets" / "icons" / "candidates"
SHIPPING_ICON = ROOT / "assets" / "icons" / "nexus-terminal-1024.png"
PNG_SIZES = (1024, 512, 256)


@dataclass(frozen=True)
class Variant:
    name: str
    label: str
    # (position, L, C, H) in OKLCH. L is 0..1, C is the chroma, H is degrees.
    stops: tuple[tuple[float, float, float, float], ...]
    glyph: str
    accent: str
    glyph_shadow: str
    grain: float = 0.055
    sheen: float = 0.42
    glass: bool = False


VARIANTS = (
    Variant(
        name="aurora",
        label="Aurora",
        stops=(
            (0.00, 0.78, 0.17, 330.0),
            (0.28, 0.74, 0.21, 300.0),
            (0.55, 0.72, 0.19, 255.0),
            (0.80, 0.82, 0.16, 205.0),
            (1.00, 0.88, 0.18, 160.0),
        ),
        glyph="#ffffff",
        accent="#fff3b0",
        glyph_shadow="#2a0b3f",
    ),
    Variant(
        name="solar",
        label="Solar Flare",
        stops=(
            (0.00, 0.86, 0.19, 96.0),
            (0.26, 0.84, 0.21, 75.0),
            (0.55, 0.76, 0.22, 42.0),
            (0.80, 0.70, 0.24, 18.0),
            (1.00, 0.66, 0.23, 352.0),
        ),
        glyph="#ffffff",
        accent="#3a1030",
        glyph_shadow="#4a1024",
        grain=0.045,
        sheen=0.5,
    ),
    Variant(
        name="electric",
        label="Electric",
        stops=(
            (0.00, 0.66, 0.20, 258.0),
            (0.30, 0.74, 0.18, 218.0),
            (0.58, 0.82, 0.16, 190.0),
            (0.82, 0.86, 0.17, 160.0),
            (1.00, 0.88, 0.18, 132.0),
        ),
        glyph="#ffffff",
        accent="#ffd166",
        glyph_shadow="#062a3a",
    ),
    Variant(
        name="lagoon",
        label="Lagoon Glass",
        stops=(
            (0.00, 0.80, 0.15, 188.0),
            (0.30, 0.74, 0.17, 215.0),
            (0.60, 0.68, 0.20, 262.0),
            (0.84, 0.72, 0.21, 300.0),
            (1.00, 0.80, 0.18, 340.0),
        ),
        glyph="#ffffff",
        accent="#ffe08a",
        glyph_shadow="#061a2c",
        grain=0.04,
        sheen=0.5,
        glass=True,
    ),
    Variant(
        name="orchid",
        label="Orchid",
        stops=(
            (0.00, 0.72, 0.22, 318.0),
            (0.32, 0.68, 0.24, 342.0),
            (0.62, 0.70, 0.23, 12.0),
            (0.84, 0.78, 0.20, 38.0),
            (1.00, 0.86, 0.17, 68.0),
        ),
        glyph="#ffffff",
        accent="#b8f7ff",
        glyph_shadow="#3a0b28",
    ),
)


def oklch_to_srgb(lightness: float, chroma: float, hue: float) -> tuple[int, int, int]:
    """Convert OKLCH to 8-bit sRGB using the Björn Ottosson OKLab matrices."""
    radians = math.radians(hue)
    a = chroma * math.cos(radians)
    b = chroma * math.sin(radians)

    long_ = lightness + 0.3963377774 * a + 0.2158037573 * b
    medium_ = lightness - 0.1055613458 * a - 0.0638541728 * b
    short_ = lightness - 0.0894841775 * a - 1.2914855480 * b

    long = long_**3
    medium = medium_**3
    short = short_**3

    red = 4.0767416621 * long - 3.3077115913 * medium + 0.2309699292 * short
    green = -1.2684380046 * long + 2.6097574011 * medium - 0.3413193965 * short
    blue = -0.0041960863 * long - 0.7034186147 * medium + 1.7076147010 * short

    def gamma(channel: float) -> float:
        channel = min(1.0, max(0.0, channel))
        if channel <= 0.0031308:
            return 12.92 * channel
        return 1.055 * channel ** (1.0 / 2.4) - 0.055

    return tuple(round(gamma(channel) * 255) for channel in (red, green, blue))  # type: ignore[return-value]


def hex_color(rgb: tuple[int, int, int]) -> str:
    return "#{:02x}{:02x}{:02x}".format(*rgb)


def gradient_stops(variant: Variant) -> str:
    parts = []
    for position, lightness, chroma, hue in variant.stops:
        color = hex_color(oklch_to_srgb(lightness, chroma, hue))
        parts.append(f'      <stop offset="{position:.2f}" stop-color="{color}"/>')
    return "\n".join(parts)


def glass_panel(variant: Variant) -> str:
    if not variant.glass:
        return ""
    return (
        '    <rect x="208" y="248" width="608" height="478" rx="116" fill="#ffffff" '
        'fill-opacity="0.13" stroke="#ffffff" stroke-opacity="0.30" stroke-width="6"/>\n'
    )


def render_svg(variant: Variant) -> str:
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs>
    <linearGradient id="bg" x1="0.06" y1="0.00" x2="0.94" y2="1.00">
{gradient_stops(variant)}
    </linearGradient>
    <radialGradient id="sheen" cx="0.27" cy="0.16" r="0.82">
      <stop offset="0" stop-color="#ffffff" stop-opacity="{variant.sheen:.2f}"/>
      <stop offset="0.46" stop-color="#ffffff" stop-opacity="{variant.sheen * 0.22:.2f}"/>
      <stop offset="1" stop-color="#ffffff" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="shade" cx="0.82" cy="0.94" r="0.72">
      <stop offset="0" stop-color="#0b0616" stop-opacity="0"/>
      <stop offset="0.68" stop-color="#0b0616" stop-opacity="0.06"/>
      <stop offset="1" stop-color="#0b0616" stop-opacity="0.24"/>
    </radialGradient>
    <filter id="shadow" x="-30%" y="-30%" width="160%" height="160%">
      <feDropShadow dx="0" dy="34" stdDeviation="32" flood-color="#05040a" flood-opacity="0.55"/>
    </filter>
    <filter id="glyph-shadow" x="-40%" y="-40%" width="180%" height="180%">
      <feDropShadow dx="0" dy="18" stdDeviation="20" flood-color="{variant.glyph_shadow}" flood-opacity="0.55"/>
    </filter>
    <filter id="grain">
      <feTurbulence type="fractalNoise" baseFrequency="0.85" numOctaves="2" stitchTiles="stitch"/>
      <feColorMatrix type="saturate" values="0"/>
    </filter>
    <clipPath id="squircle">
      <rect x="92" y="92" width="840" height="840" rx="218"/>
    </clipPath>
  </defs>
  <rect x="92" y="92" width="840" height="840" rx="218" fill="url(#bg)" filter="url(#shadow)"/>
  <g clip-path="url(#squircle)">
    <rect x="92" y="92" width="840" height="840" fill="url(#sheen)"/>
    <rect x="92" y="92" width="840" height="840" fill="url(#shade)"/>
    <rect x="92" y="92" width="840" height="840" filter="url(#grain)" opacity="{variant.grain:.3f}"/>
    <rect x="132" y="132" width="760" height="760" rx="182" fill="none"
          stroke="#ffffff" stroke-opacity="0.22" stroke-width="8"/>
    {glass_panel(variant)}  </g>
  <g filter="url(#glyph-shadow)">
    <path d="M302 336 470 512 302 688" fill="none" stroke="{variant.glyph}"
          stroke-width="76" stroke-linecap="round" stroke-linejoin="round"/>
    <path d="M534 690h206" fill="none" stroke="{variant.glyph}"
          stroke-width="64" stroke-linecap="round"/>
    <circle cx="758" cy="292" r="38" fill="{variant.accent}" opacity="0.92"/>
  </g>
</svg>
"""


def rasterize(svg_path: Path, png_path: Path, size: int) -> bool:
    if shutil.which("rsvg-convert"):
        subprocess.run(
            ["rsvg-convert", "-w", str(size), "-h", str(size), "-o", str(png_path), str(svg_path)],
            check=True,
        )
        return True
    try:
        import cairosvg  # type: ignore[import-not-found]
    except ImportError:
        return False
    cairosvg.svg2png(url=str(svg_path), write_to=str(png_path), output_width=size, output_height=size)
    return True


def expected_files() -> list[Path]:
    files: list[Path] = []
    for variant in VARIANTS:
        files.append(OUT / f"nexus-{variant.name}.svg")
        files.extend(OUT / f"nexus-{variant.name}-{size}.png" for size in PNG_SIZES)
    files.append(OUT / "preview.png")
    return files


def build_preview() -> bool:
    if not SHIPPING_ICON.is_file():
        return False
    cards: list[tuple[str, Path]] = [("Current", SHIPPING_ICON)]
    cards.extend((variant.label, OUT / f"nexus-{variant.name}-1024.png") for variant in VARIANTS)
    tile, gap, top, label_height = 220, 24, 28, 58
    width = gap + len(cards) * (tile + gap)
    height = top + tile + label_height
    sheet = Image.new("RGBA", (width, height), (14, 14, 18, 255))
    draw = ImageDraw.Draw(sheet)
    try:
        font = ImageFont.load_default(size=20)
    except TypeError:
        font = ImageFont.load_default()
    for index, (label, path) in enumerate(cards):
        if not path.is_file():
            return False
        icon = Image.open(path).convert("RGBA").resize((tile, tile), Image.Resampling.LANCZOS)
        x = gap + index * (tile + gap)
        sheet.alpha_composite(icon, (x, top))
        text_width = draw.textlength(label, font=font)
        draw.text((x + (tile - text_width) / 2, top + tile + 16), label, font=font, fill=(236, 236, 242, 255))
    sheet.save(OUT / "preview.png")
    return True


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="verify candidates exist instead of writing")
    args = parser.parse_args()

    if args.check:
        missing = [path for path in expected_files() if not path.is_file()]
        if missing:
            print("Icon candidate check failed:", file=sys.stderr)
            for path in missing:
                print(f"  missing: {path.relative_to(ROOT)}", file=sys.stderr)
            return 1
        print(f"Icon candidate check passed: {len(expected_files())} files")
        return 0

    OUT.mkdir(parents=True, exist_ok=True)
    rendered = True
    for variant in VARIANTS:
        svg_path = OUT / f"nexus-{variant.name}.svg"
        svg_path.write_text(render_svg(variant), encoding="utf-8")
        for size in PNG_SIZES:
            png_path = OUT / f"nexus-{variant.name}-{size}.png"
            rendered &= rasterize(svg_path, png_path, size)
    if not rendered:
        print("SVG written, but no rasterizer was found (install rsvg-convert or cairosvg)", file=sys.stderr)
        return 2
    if not build_preview():
        print("Rasterized variants, but could not build preview.png", file=sys.stderr)
        return 2
    print(f"Generated {len(VARIANTS)} icon candidates and preview.png in {OUT}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
