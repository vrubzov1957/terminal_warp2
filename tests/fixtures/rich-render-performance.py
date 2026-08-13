#!/usr/bin/env python3
"""Deterministic terminal redraw fixture for Nexus/Warp performance comparison.

No third-party package is required.  The output pattern mirrors the terminal protocol used by
Rich live displays: carriage-return/cursor-up rewrites, ANSI styling, emoji/VS16 clusters and an
optional DEC 2026 synchronized-output envelope.
"""

from __future__ import annotations

import argparse
import sys
import time

SYNC_OPEN = "\x1b[?2026h"
SYNC_CLOSE = "\x1b[?2026l"
CLEAR_LINE = "\x1b[2K"
UP = "\x1b[1A"
CYAN = "\x1b[36m"
GREEN = "\x1b[32m"
RESET = "\x1b[0m"


def frame(index: int, total: int) -> str:
    # Cloud+VS16 is the Zsh compatibility regression fixture.  Pile-of-poo is intrinsically
    # wide and must remain two cells.  The paired sequence exposes premature right-edge wraps.
    cloud = "☁️"
    wide = "💩"
    width = 28
    done = round(width * (index + 1) / total)
    bar = "█" * done + "·" * (width - done)
    return (
        f"{CLEAR_LINE}{CYAN}{cloud}{cloud} scan{RESET} {index + 1:04d}/{total:04d}  {bar}\n"
        f"{CLEAR_LINE}{GREEN}{wide} file{RESET}  item_{index % 97:02d}.py"
    )


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--frames", type=int, default=600)
    parser.add_argument("--fps", type=float, default=60.0)
    parser.add_argument("--sync", action="store_true", help="wrap each redraw in DEC 2026")
    parser.add_argument("--no-sleep", action="store_true")
    args = parser.parse_args()
    if args.frames <= 0 or args.fps <= 0:
        parser.error("--frames and --fps must be positive")

    delay = 1.0 / args.fps
    stream = sys.stdout
    for index in range(args.frames):
        if index:
            stream.write(UP)
        payload = frame(index, args.frames)
        if args.sync:
            stream.write(SYNC_OPEN)
            stream.write(payload)
            stream.write(SYNC_CLOSE)
        else:
            stream.write(payload)
        stream.flush()
        if not args.no_sleep:
            time.sleep(delay)
    stream.write("\n")
    stream.flush()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
