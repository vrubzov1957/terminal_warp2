#!/usr/bin/env python3
"""Generate deterministic raster application icons from vector-like primitives.

Auxiliary repository tooling. Run through the repo-local uv environment
(`just icons` / `make icons`); global site-packages are never touched.
"""
from __future__ import annotations

import argparse
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "assets" / "icons"

ROOT_SIZES = (16, 32, 64, 128, 256, 512, 1024)
ICONSET_REPRESENTATIONS = (
    (16, 1),
    (16, 2),
    (32, 1),
    (32, 2),
    (128, 1),
    (128, 2),
    (256, 1),
    (256, 2),
    (512, 1),
    (512, 2),
)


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


def expected_outputs() -> dict[Path, Image.Image]:
    outputs = {OUT / f"nexus-terminal-{size}.png": build_icon(size) for size in ROOT_SIZES}
    # Pillow emits a valid multi-representation ICNS from the 1024 px source.
    outputs[OUT / "NexusTerminal.icns"] = build_icon(1024)
    # macOS iconset naming. iconutil can regenerate this directory to ICNS on macOS.
    iconset = OUT / "NexusTerminal.iconset"
    for points, scale in ICONSET_REPRESENTATIONS:
        pixels = points * scale
        name = f"icon_{points}x{points}" + ("@2x" if scale == 2 else "") + ".png"
        outputs[iconset / name] = build_icon(pixels)
    return outputs


def write_outputs(outputs: dict[Path, Image.Image]) -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "NexusTerminal.iconset").mkdir(exist_ok=True)
    for path, image in outputs.items():
        if path.suffix == ".icns":
            image.save(path, format="ICNS")
        else:
            image.save(path)


def check_outputs(outputs: dict[Path, Image.Image]) -> list[str]:
    problems: list[str] = []
    for path, expected in outputs.items():
        label = path.relative_to(ROOT)
        if not path.is_file():
            problems.append(f"missing: {label}")
            continue
        try:
            actual = Image.open(path)
            actual.load()
        except Exception as error:
            problems.append(f"unreadable: {label} ({error})")
            continue
        if actual.size != expected.size:
            problems.append(f"stale: {label} is {actual.size}, expected {expected.size}")
            continue
        difference = ImageChops.difference(actual.convert("RGBA"), expected)
        if difference.getbbox() is not None:
            problems.append(f"stale: {label} differs from deterministic regeneration")
    return problems


def main() -> int:
    parser = argparse.ArgumentParser(description="Generate or verify Nexus Terminal icons")
    parser.add_argument(
        "--check",
        action="store_true",
        help="verify existing icons match deterministic regeneration instead of writing",
    )
    args = parser.parse_args()

    outputs = expected_outputs()
    if not args.check:
        write_outputs(outputs)
        print(f"Generated {len(outputs)} icon artifacts in {OUT}")
        return 0

    problems = check_outputs(outputs)
    if problems:
        print("Icon check failed:", file=sys.stderr)
        for problem in problems:
            print(f"  {problem}", file=sys.stderr)
        print("Fix: run `just icons` (or `make icons`) to regenerate.", file=sys.stderr)
        return 1
    print(f"Icon check passed: {len(outputs)} artifacts match deterministic regeneration")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
