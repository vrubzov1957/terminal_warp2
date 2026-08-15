#!/usr/bin/env python3
"""Deterministic terminal glyph/cell geometry fixture for iteration 116."""
from __future__ import annotations

import sys

ROWS = [
    ("plain-fast-forward", "|19%|0:00:33|⏩|X"),
    ("fast-forward-vs15", "|19%|0:00:33|⏩\ufe0e|X"),
    ("fast-forward-vs16", "|19%|0:00:33|⏩\ufe0f|X"),
    ("hourglass", "|100%|0:00:00|⌛|X"),
    ("hourglass-flowing", "|100%|0:00:00|⏳|X"),
    ("braille-spinner", "|5%|0:00:09|⠋|X"),
    ("cloud-text", "|50%|0:00:01|☁\ufe0e|X"),
    ("cloud-emoji", "|50%|0:00:01|☁\ufe0f|X"),
    ("two-adjacent", "|99%|0:00:00|☁\ufe0f☁\ufe0f|X"),
    ("zwj-skin-tone", "|75%|0:00:02|👩🏽‍💻|X"),
    ("flag", "|80%|0:00:01|🇳🇱|X"),
]

for label, row in ROWS:
    sys.stdout.write(f"{label:<20} {row}\n")
sys.stdout.flush()
