#!/usr/bin/env python3
"""Apply the narrow Nexus scroll-observation patch to a materialized alacritty_terminal 0.25.1 tree.

The upstream grid owns the scrollback ring but exposes no hook for the rows that leave the top of
the primary screen. Nexus therefore had to *guess* which rows entered history by splitting every
PTY chunk at line feeds and comparing `history_size()`. That guess is wrong for cursor-addressed
renderers (`brew upgrade`, `rich.Live`, scroll regions, a saturated ring) and is the root cause of
duplicated and lost output.

This patch adds an exact, ordered record of the rows the emulator itself decided to scroll off:

1. `Term` owns `nexus_scrolled_rows`, `nexus_scrolled_count` and a capture switch.
2. `Term::scroll_up_relative` records the top rows *before* the rotation whenever the primary
   screen (not the alternate buffer) scrolls a region anchored at line 0.
3. `Term::set_scroll_capture` and `Term::take_scrolled_rows` expose the batch to the caller.

Every edit is anchored; a changed upstream source fails loudly instead of producing an unknown
state. The patch changes no behavior for callers that never enable the capture.
"""

from __future__ import annotations

import sys
from pathlib import Path


def die(message: str) -> "NoReturn":  # type: ignore[name-defined]
    print(f"[patch-alacritty-line-scroll] {message}", file=sys.stderr)
    raise SystemExit(2)


def read(root: Path, relative: str) -> str:
    path = root / relative
    if not path.is_file():
        die(f"expected source file is missing: {relative}")
    with path.open("r", encoding="utf-8", newline="") as handle:
        return handle.read()


def write(root: Path, relative: str, content: str) -> None:
    with (root / relative).open("w", encoding="utf-8", newline="") as handle:
        handle.write(content)


def replace_once(text: str, old: str, new: str, label: str) -> str:
    count = text.count(old)
    if count != 1:
        die(f"anchor '{label}' matched {count} times (expected exactly 1)")
    return text.replace(old, new, 1)


def main() -> None:
    if len(sys.argv) != 2:
        die("usage: patch-alacritty-line-scroll.py <alacritty_terminal-source-dir>")
    root = Path(sys.argv[1])
    if not (root / "Cargo.toml").is_file():
        die(f"not an alacritty_terminal source tree: {root}")

    term = read(root, "src/term/mod.rs")
    if "nexus_scrolled_rows" in term:
        print("[patch-alacritty-line-scroll] patch already applied")
        return

    # --- imports: the batch is an ordered list of grid rows --------------------------------
    term = replace_once(
        term,
        "use crate::grid::{Dimensions, Grid, GridIterator, Scroll};",
        "use crate::grid::{Dimensions, Grid, GridIterator, Row, Scroll};",
        "grid import",
    )

    # --- Term fields ------------------------------------------------------------------------
    term = replace_once(
        term,
        "    /// Config directly for the terminal.\n    config: Config,\n}",
        "    /// Config directly for the terminal.\n    config: Config,\n\n"
        "    /// Nexus: exact rows that left the top of the primary screen since the last drain,\n"
        "    /// in document order. Only populated while `nexus_scroll_capture` is enabled.\n"
        "    nexus_scrolled_rows: Vec<Row<Cell>>,\n"
        "    /// Nexus: number of primary rows scrolled off since the last drain, including rows that\n"
        "    /// were not cloned because the capture switch is off.\n"
        "    nexus_scrolled_count: usize,\n"
        "    /// Nexus: whether `nexus_scrolled_rows` should be filled.\n"
        "    nexus_scroll_capture: bool,\n}",
        "Term fields",
    )

    # --- constructor ------------------------------------------------------------------------
    term = replace_once(
        term,
        "            title: Default::default(),\n"
        "            mode: Default::default(),\n"
        "        }\n    }",
        "            title: Default::default(),\n"
        "            mode: Default::default(),\n"
        "            nexus_scrolled_rows: Vec::new(),\n"
        "            nexus_scrolled_count: 0,\n"
        "            nexus_scroll_capture: false,\n"
        "        }\n    }",
        "Term::new fields",
    )

    # --- public drain API -------------------------------------------------------------------
    term = replace_once(
        term,
        "    /// Collect the information about the changes in the lines, which\n"
        "    /// could be used to minimize the amount of drawing operations.",
        "    /// Nexus: enable or disable cloning of rows that scroll off the primary screen.\n"
        "    ///\n"
        "    /// The count is always maintained; only the row payload is optional, so a caller that\n"
        "    /// does not store output pays no per-row allocation.\n"
        "    pub fn set_scroll_capture(&mut self, enabled: bool) {\n"
        "        self.nexus_scroll_capture = enabled;\n"
        "        if !enabled {\n"
        "            self.nexus_scrolled_rows = Vec::new();\n"
        "        }\n"
        "    }\n\n"
        "    /// Nexus: drain the primary rows that scrolled off since the previous call.\n"
        "    ///\n"
        "    /// Returns `(count, rows)`. `count` is always exact. `rows` is empty when capture was\n"
        "    /// disabled; with capture enabled `rows.len() <= count` only after the safety cap was\n"
        "    /// hit, in which case the rows are the newest `rows.len()` of the batch and the caller\n"
        "    /// must offset them by `count - rows.len()`.\n"
        "    pub fn take_scrolled_rows(&mut self) -> (usize, Vec<Row<Cell>>) {\n"
        "        let count = std::mem::take(&mut self.nexus_scrolled_count);\n"
        "        let rows = std::mem::take(&mut self.nexus_scrolled_rows);\n"
        "        (count, rows)\n"
        "    }\n\n"
        "    /// Collect the information about the changes in the lines, which\n"
        "    /// could be used to minimize the amount of drawing operations.",
        "drain API",
    )

    # --- capture at the one place where rows really enter history ---------------------------
    term = replace_once(
        term,
        "        let region = origin..self.scroll_region.end;\n\n"
        "        // Scroll selection.\n"
        "        self.selection = self.selection.take().and_then(|s| s.rotate(self, &region, lines as i32));\n\n"
        "        self.grid.scroll_up(&region, lines);",
        "        let region = origin..self.scroll_region.end;\n\n"
        "        // Nexus: a region anchored at line 0 of the primary screen is exactly the case where\n"
        "        // the top rows become scrollback (or are rotated out when history is disabled).\n"
        "        // Record them before the rotation so each row is delivered once, with no guessing.\n"
        "        if origin.0 == 0 && !self.mode.contains(TermMode::ALT_SCREEN) && lines > 0 {\n"
        "            self.nexus_scrolled_count = self.nexus_scrolled_count.saturating_add(lines);\n"
        "            if self.nexus_scroll_capture {\n"
        "                for line in (0..lines).map(Line::from) {\n"
        "                    self.nexus_scrolled_rows.push(self.grid[line].clone());\n"
        "                }\n"
        "                // One PTY chunk can theoretically scroll a very large number of rows. Keep the\n"
        "                // newest rows and let the caller account for the dropped prefix via `count`.\n"
        "                const NEXUS_SCROLL_BATCH_LIMIT: usize = 131_072;\n"
        "                if self.nexus_scrolled_rows.len() > NEXUS_SCROLL_BATCH_LIMIT {\n"
        "                    let drop = self.nexus_scrolled_rows.len() - NEXUS_SCROLL_BATCH_LIMIT;\n"
        "                    self.nexus_scrolled_rows.drain(..drop);\n"
        "                }\n"
        "            }\n"
        "        }\n\n"
        "        // Scroll selection.\n"
        "        self.selection = self.selection.take().and_then(|s| s.rotate(self, &region, lines as i32));\n\n"
        "        self.grid.scroll_up(&region, lines);",
        "scroll_up_relative capture",
    )

    write(root, "src/term/mod.rs", term)
    print("[patch-alacritty-line-scroll] patch applied")


if __name__ == "__main__":
    main()
