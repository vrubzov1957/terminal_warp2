#!/usr/bin/env python3
"""Manual iteration-126 terminal layout/Cmd-hover fixture (stdlib only)."""
from __future__ import annotations

import argparse
import shutil
import sys
import time

PLAIN_EMOJI = "✅ 🔄 ⏩ ⏳"
COMPLEX_EMOJI = "👩‍💻 ✅️"
TARGET = "https://example.com/nexus"
PATH_TARGET = "/tmp/nexus-layout-126.txt"


def rows() -> list[str]:
    return [
        f"PLAIN EMOJI   | A{PLAIN_EMOJI}B | following text must keep stable origins",
        f"COMPLEX EMOJI | A{COMPLEX_EMOJI}B | sequence widths remain model-owned",
        f"CMD-HOVER TARGET | {TARGET}",
        f"CMD-HOVER PATH   | {PATH_TARGET}",
        "Hold Cmd and move across the two target rows: row count/geometry must not change.",
    ]


def check() -> None:
    data = rows()
    assert len(data) == 5
    assert "✅" in data[0] and "🔄" in data[0] and "⏩" in data[0] and "⏳" in data[0]
    assert "👩‍💻" in data[1]
    assert TARGET in data[2] and PATH_TARGET in data[3]
    print("terminal-layout-hover-126 fixture self-check: PASS")


def run(frames: int, delay: float) -> None:
    width = max(40, shutil.get_terminal_size((100, 30)).columns)
    print("Iteration 126 layout fixture. The same five physical rows are redrawn in place.")
    print("Use Cmd-hover over URL/path while it runs; no extra rows or reflow should appear.")
    print()
    body = rows()
    for frame in range(frames):
        suffix = f" frame={frame:04d} cols={width}"
        rendered = [line[: max(1, width - len(suffix) - 1)] + suffix for line in body]
        if frame:
            sys.stdout.write(f"\x1b[{len(body)}A")
        for line in rendered:
            sys.stdout.write("\r\x1b[2K" + line + "\n")
        sys.stdout.flush()
        time.sleep(delay)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--frames", type=int, default=180)
    parser.add_argument("--delay", type=float, default=1 / 30)
    args = parser.parse_args()
    if args.check:
        check()
    else:
        run(max(1, args.frames), max(0.0, args.delay))


if __name__ == "__main__":
    main()
