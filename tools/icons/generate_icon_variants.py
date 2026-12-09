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

from PIL import Image, ImageDraw, ImageFilter, ImageFont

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
    mark: str = "prompt"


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
    Variant(
        name="fox",
        label="Fox",
        stops=(
            (0.00, 0.88, 0.18, 78.0),
            (0.30, 0.82, 0.21, 52.0),
            (0.58, 0.74, 0.23, 28.0),
            (0.82, 0.70, 0.23, 5.0),
            (1.00, 0.74, 0.21, 338.0),
        ),
        glyph="#ffffff",
        accent="#4a1630",
        glyph_shadow="#4a1024",
        mark="fox",
    ),
    Variant(
        name="cat",
        label="Night Cat",
        stops=(
            (0.00, 0.58, 0.19, 278.0),
            (0.28, 0.64, 0.21, 312.0),
            (0.56, 0.72, 0.21, 344.0),
            (0.80, 0.82, 0.18, 20.0),
            (1.00, 0.88, 0.16, 62.0),
        ),
        glyph="#ffffff",
        accent="#ffd166",
        glyph_shadow="#1a0b2e",
        mark="cat",
    ),
    Variant(
        name="owl",
        label="Owl",
        stops=(
            (0.00, 0.84, 0.14, 176.0),
            (0.30, 0.76, 0.18, 208.0),
            (0.58, 0.68, 0.21, 258.0),
            (0.82, 0.64, 0.22, 300.0),
            (1.00, 0.72, 0.20, 332.0),
        ),
        glyph="#ffffff",
        accent="#ffe08a",
        glyph_shadow="#061a2c",
        mark="owl",
    ),
    Variant(
        name="whale",
        label="Deep Whale",
        stops=(
            (0.00, 0.88, 0.13, 214.0),
            (0.30, 0.80, 0.16, 232.0),
            (0.58, 0.72, 0.19, 252.0),
            (0.82, 0.64, 0.21, 282.0),
            (1.00, 0.60, 0.20, 310.0),
        ),
        glyph="#ffffff",
        accent="#b8f7ff",
        glyph_shadow="#062a3a",
        mark="whale",
    ),
    Variant(
        name="rocket",
        label="Launch",
        stops=(
            (0.00, 0.92, 0.15, 96.0),
            (0.28, 0.84, 0.19, 62.0),
            (0.56, 0.74, 0.23, 28.0),
            (0.80, 0.68, 0.24, 356.0),
            (1.00, 0.64, 0.22, 322.0),
        ),
        glyph="#ffffff",
        accent="#4a1630",
        glyph_shadow="#4a1024",
        mark="rocket",
    ),
    Variant(
        name="ghost",
        label="Ghost",
        stops=(
            (0.00, 0.84, 0.15, 196.0),
            (0.28, 0.80, 0.17, 224.0),
            (0.56, 0.76, 0.19, 258.0),
            (0.80, 0.72, 0.20, 292.0),
            (1.00, 0.78, 0.18, 326.0),
        ),
        glyph="#ffffff",
        accent="#ffd166",
        glyph_shadow="#0b1030",
        mark="ghost",
    ),
    Variant(
        name="jellyfish",
        label="Jellyfish",
        stops=(
            (0.00, 0.88, 0.14, 178.0),
            (0.28, 0.82, 0.16, 204.0),
            (0.56, 0.76, 0.19, 236.0),
            (0.80, 0.70, 0.21, 272.0),
            (1.00, 0.66, 0.21, 310.0),
        ),
        glyph="#ffffff",
        accent="#ffe08a",
        glyph_shadow="#061a2c",
        mark="jellyfish",
    ),
    Variant(
        name="orb",
        label="Nexus Orb",
        stops=(
            (0.00, 0.90, 0.14, 120.0),
            (0.28, 0.84, 0.16, 158.0),
            (0.56, 0.78, 0.18, 198.0),
            (0.80, 0.72, 0.20, 244.0),
            (1.00, 0.68, 0.21, 292.0),
        ),
        glyph="#ffffff",
        accent="#ffe08a",
        glyph_shadow="#061a2c",
        mark="orb",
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


def render_mark(variant: Variant) -> str:
    """Return the glyph group for a candidate.

    Main silhouettes use ``url(#glyph)``: opaque white at the top and slightly translucent at the
    bottom, so the gradient background shows through the lower body like the Rex mascot. Shapes
    use curves and round caps rather than sharp polygons, and the accent only carries a small
    identity detail (muzzle, beak, tentacle glow, orbit ring)."""
    accent = variant.accent
    shadow = variant.glyph_shadow
    marks = {
        "prompt": f"""
  <g filter="url(#glyph-shadow)">
    <path d="M302 336 470 512 302 688" fill="none" stroke="url(#glyph)"
          stroke-width="76" stroke-linecap="round" stroke-linejoin="round"/>
    <path d="M534 690h206" fill="none" stroke="url(#glyph)"
          stroke-width="64" stroke-linecap="round"/>
    <circle cx="758" cy="292" r="38" fill="{accent}" opacity="0.92"/>
  </g>""",
        "fox": f"""
  <g filter="url(#glyph-shadow)">
    <path d="M306 398C290 312 318 250 366 230 424 284 452 342 464 402Z" fill="url(#glyph)"/>
    <path d="M718 398C734 312 706 250 658 230 600 284 572 342 560 402Z" fill="url(#glyph)"/>
    <path d="M330 390C420 354 604 354 694 390 712 502 686 612 620 678 560 738 464 738 404 678 338 612 312 502 330 390Z" fill="url(#glyph)"/>
    <path d="M424 566C470 618 554 618 600 566 588 666 548 704 512 704 476 704 436 666 424 566Z" fill="{accent}" opacity="0.92"/>
    <circle cx="432" cy="492" r="26" fill="{shadow}"/>
    <circle cx="592" cy="492" r="26" fill="{shadow}"/>
    <circle cx="512" cy="590" r="17" fill="{shadow}"/>
  </g>""",
        "cat": f"""
  <g filter="url(#glyph-shadow)">
    <path d="M326 420C316 332 340 258 384 232 440 278 470 342 480 410Z" fill="url(#glyph)"/>
    <path d="M698 420C708 332 684 258 640 232 584 278 554 342 544 410Z" fill="url(#glyph)"/>
    <path d="M512 296C648 296 736 396 736 528 736 662 646 744 512 744 378 744 288 662 288 528 288 396 376 296 512 296Z" fill="url(#glyph)"/>
    <circle cx="430" cy="512" r="27" fill="{shadow}"/>
    <circle cx="594" cy="512" r="27" fill="{shadow}"/>
    <path d="M490 574C500 566 524 566 534 574 530 590 520 600 512 606 504 600 494 590 490 574Z" fill="{accent}"/>
    <path d="M340 590C380 604 408 608 432 608M340 636C380 642 408 640 430 636M684 590C644 604 616 608 592 608M684 636C644 642 616 640 594 636" fill="none" stroke="{accent}" stroke-width="12" stroke-linecap="round" opacity="0.9"/>
  </g>""",
        "owl": f"""
  <g filter="url(#glyph-shadow)">
    <path d="M332 360C302 292 306 244 332 224 378 260 410 300 432 344Z" fill="url(#glyph)"/>
    <path d="M692 360C722 292 718 244 692 224 646 260 614 300 592 344Z" fill="url(#glyph)"/>
    <path d="M512 300C660 300 748 420 748 548 748 692 648 766 512 766 376 766 276 692 276 548 276 420 364 300 512 300Z" fill="url(#glyph)"/>
    <circle cx="430" cy="520" r="84" fill="{shadow}"/>
    <circle cx="594" cy="520" r="84" fill="{shadow}"/>
    <circle cx="430" cy="520" r="38" fill="{accent}"/>
    <circle cx="594" cy="520" r="38" fill="{accent}"/>
    <path d="M512 556C530 556 542 572 538 590L512 640 486 590C482 572 494 556 512 556Z" fill="{accent}"/>
  </g>""",
        "whale": f"""
  <g filter="url(#glyph-shadow)">
    <path d="M250 560C270 460 360 408 500 408 640 408 736 470 762 552 778 600 748 632 700 644 620 664 400 664 320 644 272 632 242 600 250 560Z" fill="url(#glyph)"/>
    <path d="M744 552C802 520 822 450 814 380 854 460 852 548 792 596 772 610 752 606 744 592Z" fill="url(#glyph)"/>
    <path d="M306 620C420 666 604 666 718 620" fill="none" stroke="{accent}" stroke-width="20" stroke-linecap="round" opacity="0.9"/>
    <circle cx="612" cy="516" r="20" fill="{shadow}"/>
    <path d="M414 406C436 320 502 300 520 300M414 406C456 356 472 326 486 310" fill="none" stroke="{accent}" stroke-width="18" stroke-linecap="round"/>
  </g>""",
        "rocket": f"""
  <g filter="url(#glyph-shadow)">
    <path d="M512 238C640 350 682 496 640 660L384 660C342 496 384 350 512 238Z" fill="url(#glyph)"/>
    <circle cx="512" cy="470" r="72" fill="{accent}"/>
    <path d="M388 600C348 636 322 684 300 728 360 712 402 688 424 672Z" fill="url(#glyph)"/>
    <path d="M636 600C676 636 702 684 724 728 664 712 622 688 600 672Z" fill="url(#glyph)"/>
    <path d="M462 700C484 764 540 764 562 700 540 690 484 690 462 700Z" fill="{accent}"/>
  </g>""",
        "ghost": f"""
  <g filter="url(#glyph-shadow)">
    <path d="M512 240C630 240 700 340 700 470L700 712C670 692 640 732 610 712 580 692 550 732 520 712 490 692 460 732 430 712 400 692 370 732 340 712L340 470C340 340 394 240 512 240Z" fill="url(#glyph)"/>
    <ellipse cx="450" cy="466" rx="27" ry="34" fill="{shadow}"/>
    <ellipse cx="574" cy="466" rx="27" ry="34" fill="{shadow}"/>
    <circle cx="398" cy="540" r="22" fill="{accent}" opacity="0.8"/>
    <circle cx="626" cy="540" r="22" fill="{accent}" opacity="0.8"/>
  </g>""",
        "jellyfish": f"""
  <g filter="url(#glyph-shadow)">
    <path d="M300 520C300 360 400 280 512 280 624 280 724 360 724 520 660 548 364 548 300 520Z" fill="url(#glyph)"/>
    <path d="M372 534C350 620 392 682 370 744M452 540C430 626 472 688 450 750M532 540C554 626 512 688 534 750M612 534C634 620 592 682 614 744" fill="none" stroke="url(#glyph)" stroke-width="30" stroke-linecap="round"/>
    <circle cx="452" cy="438" r="22" fill="{shadow}"/>
    <circle cx="572" cy="438" r="22" fill="{shadow}"/>
    <path d="M492 492C500 500 524 500 532 492" fill="none" stroke="{shadow}" stroke-width="12" stroke-linecap="round"/>
    <circle cx="512" cy="360" r="18" fill="{accent}" opacity="0.8"/>
  </g>""",
        "orb": f"""
  <g filter="url(#glyph-shadow)">
    <circle cx="512" cy="512" r="206" fill="none" stroke="url(#glyph)" stroke-width="48"/>
    <ellipse cx="512" cy="512" rx="330" ry="128" fill="none" stroke="{accent}" stroke-width="30" transform="rotate(-24 512 512)"/>
    <ellipse cx="512" cy="512" rx="330" ry="128" fill="none" stroke="{accent}" stroke-width="30" transform="rotate(58 512 512)" opacity="0.75"/>
    <circle cx="512" cy="512" r="72" fill="url(#glyph)"/>
    <circle cx="512" cy="512" r="26" fill="{accent}"/>
  </g>""",
    }
    return marks[variant.mark]


def render_svg(variant: Variant) -> str:
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs>
    <linearGradient id="bg" x1="0.06" y1="0.00" x2="0.94" y2="1.00">
{gradient_stops(variant)}
    </linearGradient>
    <linearGradient id="glyph" x1="0.5" y1="0.04" x2="0.5" y2="0.96">
      <stop offset="0" stop-color="{variant.glyph}" stop-opacity="1"/>
      <stop offset="0.55" stop-color="{variant.glyph}" stop-opacity="0.90"/>
      <stop offset="1" stop-color="{variant.glyph}" stop-opacity="0.62"/>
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
{render_mark(variant)}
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
    columns, tile, gap, label_height, row_gap, top = 4, 260, 26, 54, 30, 96
    rows = math.ceil(len(cards) / columns)
    width = gap * 2 + columns * tile + (columns - 1) * gap
    height = top + rows * (tile + label_height) + (rows - 1) * row_gap + 58
    sheet = Image.new("RGBA", (width, height), (12, 12, 16, 255))
    draw = ImageDraw.Draw(sheet)
    # Soft vertical wash so the sheet does not read as a flat black rectangle.
    for y in range(height):
        mix = y / max(1, height - 1)
        color = (
            round(24 - 12 * mix),
            round(20 - 10 * mix),
            round(34 - 20 * mix),
            255,
        )
        draw.line([(0, y), (width, y)], fill=color)
    try:
        title_font = ImageFont.load_default(size=30)
        label_font = ImageFont.load_default(size=19)
        footer_font = ImageFont.load_default(size=16)
    except TypeError:
        title_font = label_font = footer_font = ImageFont.load_default()
    draw.text((gap + 4, 30), "Nexus Terminal - icon candidates", font=title_font, fill=(240, 240, 248, 255))
    draw.text(
        (gap + 6, 66),
        "Review sheet only. The shipping ICNS is unchanged until a winner is picked.",
        font=footer_font,
        fill=(150, 152, 168, 255),
    )
    for index, (label, path) in enumerate(cards):
        if not path.is_file():
            return False
        row, column = divmod(index, columns)
        x = gap + column * (tile + gap)
        y = top + row * (tile + label_height + row_gap)
        card = (x - 12, y - 12, x + tile + 12, y + tile + 12)
        draw.rounded_rectangle(card, radius=36, fill=(20, 20, 26, 235), outline=(48, 48, 60, 255), width=2)
        icon = Image.open(path).convert("RGBA").resize((tile, tile), Image.Resampling.LANCZOS)
        # A blurred copy becomes a coloured halo, which makes the gradient tiles glow on the
        # dark sheet instead of sitting in flat boxes.
        halo = icon.resize((tile + 72, tile + 72), Image.Resampling.LANCZOS)
        halo = halo.filter(ImageFilter.GaussianBlur(26))
        sheet.alpha_composite(halo, (x - 36, y - 36))
        sheet.alpha_composite(icon, (x, y))
        text_width = draw.textlength(label, font=label_font)
        draw.text(
            (x + (tile - text_width) / 2, y + tile + 18),
            label,
            font=label_font,
            fill=(232, 232, 242, 255),
        )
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
