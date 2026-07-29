#!/usr/bin/env python3
"""Generate deterministic raster application icons from vector-like primitives."""
from __future__ import annotations

from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "assets" / "icons"
OUT.mkdir(parents=True, exist_ok=True)


def build_icon(size: int) -> Image.Image:
    scale = size / 1024.0
    canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))

    shadow = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    sd = ImageDraw.Draw(shadow)
    margin = int(112 * scale)
    radius = int(224 * scale)
    sd.rounded_rectangle(
        (margin, margin + int(22 * scale), size - margin, size - margin + int(22 * scale)),
        radius=radius,
        fill=(0, 0, 0, 135),
    )
    shadow = shadow.filter(ImageFilter.GaussianBlur(max(1, int(38 * scale))))
    canvas.alpha_composite(shadow)

    base = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    bd = ImageDraw.Draw(base)
    bd.rounded_rectangle(
        (margin, margin, size - margin, size - margin),
        radius=radius,
        fill=(38, 58, 76, 255),
        outline=(72, 96, 116, 255),
        width=max(1, int(7 * scale)),
    )

    # Soft cyan dimensional glow.
    glow = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow)
    gd.ellipse(
        (int(425 * scale), int(190 * scale), int(915 * scale), int(680 * scale)),
        fill=(29, 214, 211, 74),
    )
    glow = glow.filter(ImageFilter.GaussianBlur(max(1, int(105 * scale))))
    base.alpha_composite(glow)

    # Terminal prompt mark.
    draw = ImageDraw.Draw(base)
    width = max(2, int(56 * scale))
    cyan = (43, 226, 218, 255)
    pale = (216, 226, 234, 255)
    draw.line(
        [(int(318 * scale), int(354 * scale)), (int(476 * scale), int(512 * scale)), (int(318 * scale), int(670 * scale))],
        fill=cyan,
        width=width,
        joint="curve",
    )
    draw.rounded_rectangle(
        (int(505 * scale), int(638 * scale), int(730 * scale), int(695 * scale)),
        radius=max(1, int(27 * scale)),
        fill=pale,
    )

    # Top-left reflected highlight.
    highlight = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    hd = ImageDraw.Draw(highlight)
    hd.arc(
        (margin + int(26 * scale), margin + int(26 * scale), size - margin - int(26 * scale), size - margin - int(26 * scale)),
        start=190,
        end=300,
        fill=(255, 255, 255, 55),
        width=max(1, int(12 * scale)),
    )
    base.alpha_composite(highlight)
    canvas.alpha_composite(base)
    return canvas


for dimension in (16, 32, 64, 128, 256, 512, 1024):
    image = build_icon(dimension)
    image.save(OUT / f"nexus-terminal-{dimension}.png")

# Pillow emits a valid multi-representation ICNS from the 1024 px source.
build_icon(1024).save(OUT / "NexusTerminal.icns", format="ICNS")

# macOS iconset naming. iconutil can regenerate this directory to ICNS on macOS.
iconset = OUT / "NexusTerminal.iconset"
iconset.mkdir(exist_ok=True)
for points, scale in ((16, 1), (16, 2), (32, 1), (32, 2), (128, 1), (128, 2), (256, 1), (256, 2), (512, 1), (512, 2)):
    pixels = points * scale
    name = f"icon_{points}x{points}" + ("@2x" if scale == 2 else "") + ".png"
    build_icon(pixels).save(iconset / name)

print(f"Generated icons in {OUT}")

