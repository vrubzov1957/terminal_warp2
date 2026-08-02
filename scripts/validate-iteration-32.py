#!/usr/bin/env python3
"""Historical iteration-32 entry point.

Iteration 33 supersedes the executable-profile experiment while preserving the
picker and terminal-bootstrap contracts. Run the current validator so CI does
not accept the removed Rust-owned profile model.
"""

from __future__ import annotations

import pathlib
import runpy

ROOT = pathlib.Path(__file__).resolve().parents[1]
runpy.run_path(str(ROOT / "scripts/validate-iteration-33.py"), run_name="__main__")
