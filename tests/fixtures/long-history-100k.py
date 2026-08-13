#!/usr/bin/env python3
"""Emit deterministic ANSI history substantially larger than the old 256-item viewport cache."""

from __future__ import annotations

import argparse
import sys


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--lines", type=int, default=100_000)
    args = parser.parse_args()
    if args.lines < 1:
        parser.error("--lines must be positive")
    out = sys.stdout
    for index in range(args.lines):
        style = "\x1b[36m" if index % 3 == 0 else "\x1b[32m"
        out.write(
            f"{style}{index:06d}\x1b[0m worker={index % 17:02d} "
            f"path=src/module_{index % 127:03d}/file_{index % 997:03d}.rs "
            f"message=deterministic history row {index}\n"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
