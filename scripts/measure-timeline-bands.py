#!/usr/bin/env python3
"""Measure text-line bands in a Nexus visual-test screenshot.

The visual harness writes 2x self-captures on Retina. This script converts the PNG to an
uncompressed BMP with macOS `sips` and reads it with the standard library only, so it runs
without Pillow. It is a measurement tool for the iteration 154 spacing contract: block chrome,
command/output gaps and output rows must be whole multiples of the terminal row.

Usage:
    python3 scripts/measure-timeline-bands.py /tmp/nexus-visual-.../short.png
    python3 scripts/measure-timeline-bands.py shot.png --x 20 700 --y 70 560
    python3 scripts/measure-timeline-bands.py shot.png --scale 2 --row 24

Output: one line per ink band (device pixels), start deltas between bands, and the start phase
modulo the row. A healthy timeline has output starts every `--row` pixels; command/service bands
may sit at 1.5-row spacing because the command block intentionally uses half a row of padding on
each side while the item height stays a whole row multiple.
"""

import argparse
import struct
import subprocess
import sys
import tempfile
from pathlib import Path


def load_bmp(path: Path):
    data = path.read_bytes()
    if data[:2] != b"BM":
        raise SystemExit(f"{path} is not a BMP")
    offset = struct.unpack_from("<I", data, 10)[0]
    width, height, _planes, bits = struct.unpack_from("<IiiHH", data, 14)[1:]
    top_down = height < 0
    height = abs(height)
    row_size = ((bits * width + 31) // 32) * 4
    bytes_per_pixel = bits // 8

    def pixel(x, y):
        source_y = y if top_down else height - 1 - y
        at = offset + source_y * row_size + x * bytes_per_pixel
        blue, green, red = data[at], data[at + 1], data[at + 2]
        return red, green, blue

    return width, height, pixel


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("png", type=Path, help="screenshot from scripts/visual-test.sh")
    parser.add_argument("--scale", type=float, default=2.0, help="capture scale (default: 2)")
    parser.add_argument("--row", type=int, default=24, help="row size in device px (default: 24)")
    parser.add_argument("--x", nargs=2, type=float, metavar=("X0", "X1"), help="CSS x range")
    parser.add_argument("--y", nargs=2, type=float, metavar=("Y0", "Y1"), help="CSS y range")
    parser.add_argument("--threshold", type=int, default=70, help="ink threshold (default: 70)")
    args = parser.parse_args()

    bmp = Path(tempfile.gettempdir()) / (args.png.stem + "-measure.bmp")
    subprocess.run(
        ["sips", "-s", "format", "bmp", str(args.png), "--out", str(bmp)],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    width, height, pixel = load_bmp(bmp)
    css_width = width / args.scale
    css_height = height / args.scale
    x0, x1 = args.x or (20.0, min(700.0, css_width - 20.0))
    y0, y1 = args.y or (70.0, css_height - 40.0)
    background = pixel(int(10 * args.scale), int(5 * args.scale))

    def is_ink(rgb):
        return sum(abs(a - b) for a, b in zip(rgb, background)) > args.threshold

    bands = []
    current = None
    for y in range(int(y0 * args.scale), int(y1 * args.scale)):
        count = sum(
            1
            for x in range(int(x0 * args.scale), int(x1 * args.scale), 2)
            if is_ink(pixel(x, y))
        )
        if count > 2:
            if current is None:
                current = [y, y]
            else:
                current[1] = y
        elif current:
            bands.append(tuple(current))
            current = None
    if current:
        bands.append(tuple(current))

    merged = []
    for band in bands:
        if merged and band[0] - merged[-1][1] <= 4:
            merged[-1] = (merged[-1][0], band[1])
        else:
            merged.append(band)

    print(f"image={width}x{height} scale={args.scale} row={args.row} bg={background}")
    previous_end = None
    for start, end in merged:
        gap = None if previous_end is None else start - previous_end
        print(f"  y={start:4d}..{end:4d} h={end - start + 1:3d} gap={gap}")
        previous_end = end + 1
    deltas = [b[0] - a[0] for a, b in zip(merged, merged[1:])]
    print("start deltas:", deltas)
    print("start mod row:", sorted({start % args.row for start, _ in merged}))
    print("non-grid start deltas:", [delta for delta in deltas if delta % args.row])


if __name__ == "__main__":
    sys.exit(main())
