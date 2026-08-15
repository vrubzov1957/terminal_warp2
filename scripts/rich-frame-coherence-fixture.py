#!/usr/bin/env python3
"""Deterministic tiny-write terminal animation fixture for iteration 118.

Writes one logical multi-row frame using split PTY writes.  With --dec2026 each
logical frame is explicitly synchronized; without it the terminal must still use
latest-model/coalesced presentation rather than replaying frozen transcript deltas.
"""
from __future__ import annotations
import argparse, random, sys, time

SPIN = "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏"
OPEN = "\x1b[?2026h"
CLOSE = "\x1b[?2026l"

def write(piece: str, delay: float) -> None:
    sys.stdout.write(piece)
    sys.stdout.flush()
    if delay:
        time.sleep(delay)

def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--frames", type=int, default=240)
    ap.add_argument("--rows", type=int, default=10)
    ap.add_argument("--dec2026", action="store_true")
    ap.add_argument("--seed", type=int, default=118)
    args = ap.parse_args()
    rng = random.Random(args.seed)
    rows = max(2, min(args.rows, 20))
    sys.stdout.write("\x1b[2J\x1b[H")
    sys.stdout.flush()
    for frame in range(max(1, args.frames)):
        if args.dec2026:
            write(OPEN, 0)
        write("\x1b[H", 0)
        order = list(range(rows))
        if frame % 2:
            order.reverse()
        # We deliberately revisit absolute rows so top/bottom updates arrive as distinct writes.
        for row in order:
            pct = min(100, (frame * 3 + row * 7) % 101)
            spinner = SPIN[(frame + row) % len(SPIN)]
            text = f"frame={frame:04d} row={row:02d} {spinner} {pct:3d}% | {'=' * (pct // 5):<20} |"
            write(f"\x1b[{row + 1};1H\x1b[2K", rng.uniform(0.0001, 0.0012))
            # Same-width partial writes exercise the failure mode that shrink-only quarantine missed.
            split = max(1, len(text) // 2)
            write(text[:split], rng.uniform(0.0001, 0.0025))
            write(text[split:], rng.uniform(0.0001, 0.0050))
        if args.dec2026:
            write(CLOSE, 0)
        time.sleep(1 / 60)
    sys.stdout.write(f"\x1b[{rows + 1};1H\n")
    sys.stdout.flush()
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
