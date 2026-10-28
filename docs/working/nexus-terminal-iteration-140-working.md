# Nexus Terminal — Iteration 140 Working Notes

## Task

One user-reported regression, plus the requirement not to break the previous fix it touches.

**Report:** after the iteration-139 fix for "a running block collapses to one line", Python `rich`
programs started showing **duplicated lines**. The reproduction is a long-lived tab: several
command launches, sleep/wake of the machine, and then the same `uv run summaries …` command that
renders a `rich` `Live`/`Progress` region. A *fresh* tab running the same command on the same
directory renders correctly.

Sources of truth, in priority order:

1. The task text (including the two clarifications about the material).
2. The code and `git log` (iteration 139 is `d580f6d`).
3. `docs/iteration_reports/nexus-terminal-iteration-139-report.md` and its ADR 0031.
4. `tmp/nexus-rich-duplicates-20261028/` — logs, diagnostics snapshots, screenshots.
5. `/Users/user/Dev/warp` — architectural reference for the block model.

### Material orientation (clarified by the user)

| Path | What it is |
|---|---|
| `bug.png` | **Correct** rendering (the fresh tab). File names were swapped when the material was collected. |
| `ref.png` | **The defect**: repeated `rich` region rows in the old tab. |
| `bug/` | Application log + diagnostics snapshot taken **while the defect was on screen** (08:13). |
| `ref+bug/` | Log + snapshot taken about two minutes later (08:15), after a **new tab** was opened and the same command was re-run — that tab is correct, so this log contains both the defective tab and the healthy one. |

### Items

| # | Acceptance criterion | State at entry |
|---|---|---|
| 1.1 | A `rich` `Live`/`Progress` region that redraws in place must appear **once** in a running block, in a tab whose scrollback is saturated — no repeated rows. | not done — reproduced in a unit-level probe |
| 1.2 | The same must hold for the frozen block after completion. | not done |
| 1.3 | The iteration-139 fix must keep working: a command that really scrolls (saturated scrollback, `seq`-style output) must still show every produced row. | not done — must be re-proved |
| 1.4 | A regression test that fails on the base commit and passes after the fix. | not done |
| 1.5 | No throughput regression on the PTY hot path. | not done |

## Initial repository state

- Branch `main`, commit `d580f6d` (iteration 139). Clean tree except untracked `.intent-data/sources/`
  (not ours, untouched).
- Build blocker found before any code change: `.cargo/config.toml` pins
  `portable-pty = { path = "target/nexus-third-party/portable-pty-0.9.0" }` unconditionally, and that
  directory did not exist on this host, so **every** `cargo` invocation from the repository root
  failed with "patch location … does not contain packages matching `portable-pty`".
  `scripts/prepare-portable-pty-windows-patch.sh` restores it (it is a host-neutral source patch);
  the checked-in config is the reason a macOS checkout cannot build without it. Recorded as a
  pre-existing build-hygiene defect, not fixed here (out of scope, see "Not done").

## Code map

| Path | Responsibility | What changes |
|---|---|---|
| `crates/nexus-session/src/terminal_surface.rs` | Authoritative `alacritty_terminal::Term` per pane; block anchor, live/completed frame window, monotone row ids | exact scroll measurement (`advance_observing_scroll`), regression test |
| `crates/nexus-session/src/session.rs` | PTY reader → model worker → projection, freeze at completion | unchanged (call path only) |
| `crates/nexus-ui/src/pane.rs` | Timeline rendering of a running block from `TerminalSurfaceFrame` | unchanged — it replaces its cached lines with the frame verbatim, so the defect had to be in the frame |

## Evidence from the collected material

- `ref+bug/nexus-diagnostics-1793164544983.json`: the defective tab is `interaction_mode:
  inlinepassthrough`, `blocks_running: 1`, `terminal_revision: 248814` in the bug snapshot — a
  12.5-hour-old session (`process_uptime_ms: 45_197_746`). The healthy tab opened two minutes later
  has `blocks_total: 1`, `terminal_revision: 1721`.
- `ref+bug/nexus.log`: only seven geometry changes in twelve hours (`background pane-owned reflow
  applied columns=200|268`), the last at 05:12:21 — *before* the reported run. So the reflow
  carry-over is not the cause, and a resize-driven explanation is ruled out.
- `ref.png` (the defect): the same 6-row group (`Общий прогресс …` + five `Промптяю:` lines) is
  repeated dozens of times, with different percentages — successive redraws of one live region, not
  one region rendered once.

## Hypotheses and checks

| Hypothesis | How checked | Result |
|---|---|---|
| H1: the block frame really contains repeated rows (not a paint artifact) | read `PaneView::refresh_virtual_block_output` — it stores `frame.lines` verbatim and replaces the cache each time | **confirmed**: the UI cannot accumulate rows; the frame is the only source |
| H2: the reflow carry-over accumulates captures and prepends them | log timeline above: one geometry change before the block, none during | **rejected** |
| H3: `scroll_total` (introduced in 139) over-counts, so the window slides into the scrollback | replay of a real captured `rich` stream through the surface | **confirmed** — see the probe table below |
| H4: `alacritty_terminal`'s ring aliases out-of-range rows, so a wrong window reads other rows' content instead of panicking | `Storage::compute_index` (`src/grid/storage.rs:220`) wraps with a single subtraction | **confirmed as a contributing factor**, and the reason the symptom looks like *duplication* rather than "wrong rows" |

### Probe: real `rich` stream through the production surface

Capture: a small `rich` `Live`/`Progress` program (header + six tasks, 10 refreshes/second) run
under a pty of 24×80, every byte recorded. Replay: `TerminalSurfaceHandle` at 80×24 with a
saturated scrollback (200 lines of filler first), the stream fed in 2 KiB chunks like a PTY reader,
`frame_for_active_block` read after every chunk.

Base commit `d580f6d`:

```
chunk   0 start=    0 total=   17 rows=17 distinct=17 worst_repeat=0
chunk   1 start=    0 total=   33 rows=33 distinct=18 worst_repeat=2
chunk   4 start=    0 total=   70 rows=70 distinct=21 worst_repeat=5
chunk   8 start=    0 total=  124 rows=124 distinct=25 worst_repeat=9
chunk  15 start=    0 total=  220 rows=220 distinct=32 worst_repeat=16
chunk  21 start=   79 total=  303 rows=224 distinct=31 worst_repeat=16
```

After the fix:

```
chunk   0 start=    0 total=    6 rows=6 distinct=6 worst_repeat=0
chunk   1 start=    0 total=    7 rows=7 distinct=4 worst_repeat=0
chunk  15 start=    0 total=    7 rows=7 distinct=1 worst_repeat=0
chunk  22 start=    0 total=    8 rows=8 distinct=7 worst_repeat=0
```

`worst_repeat` is the number of times the most frequent non-empty row text occurs; `distinct` is the
number of distinct non-empty rows. On the base commit the block grows without bound while the live
region stays 6–8 rows tall: the window slides up through the scrollback, and because
`Storage::compute_index` wraps, rows outside the window are read back as other rows' content — the
"duplicated rich frames" the user saw.

### Root cause

`advance()` measured the scroll for a chunk as

```
overflow = cursor_line_before + count('\n' in chunk) - (screen_rows - 1)
scrolled = max(history_growth, overflow)
```

That formula assumes the cursor only ever moves **down**. A `rich` `Live` region is redrawn in
place: erase the line, move the cursor up, rewrite it. The captured stream shows the exact shape —
`\x1b[2K\x1b[1A` repeated once per region row, then the rows again separated by `\r\n`. One 2 KiB
chunk carries ~15 line feeds and scrolls **zero** rows, but the chunk-level estimate counted
`cursor_row + 15 - (rows-1)`, i.e. ~12–15 phantom rows, and `scroll_total` ran ahead of the grid on
every redraw.

Consequences, in order: `anchor.max_absolute_line` keeps growing with `scroll_total`, so
`end_line = max_absolute - scroll_total` stays on the live region, but `anchor.min_absolute_line` is
a running **minimum** and freezes at its first value, so `start_line = min_absolute - scroll_total`
marches upward — past the anchor, into the scrollback, and finally below `-history_size`. The block
then renders "everything from the scrollback up to the live region", and the ring aliasing turns the
out-of-range part into repeats of rows already shown.

Why a fresh tab looks fine: the same inflation happens, but there is no scrollback for the window to
slide into, so `start_line` clamps at the top of the (short) history and the block still looks like
the live region. That matches the report exactly.

## Decisions

1. Measure the scroll **per line feed**, not per chunk: split the chunk at every `\n` and read the
   cursor row where the feed actually applies. A feed either moves the cursor down or scrolls, so
   "cursor did not move" is exactly one scrolled row. This is correct on a full screen and inside a
   scroll region, and it removes the need for the `active_block` special case.
2. Keep `history_size()` growth as a lower bound (`max`), because it is exact while the ring is not
   saturated and it also catches scrolls that produce no line feed (`CSI S`). A chunk that touches the
   alternate screen uses `observed_scroll` alone: `history_size()` jumps through the alt buffer's empty
   history there, and the previous blanket zero also discarded the primary rows that scrolled *before*
   the swap.
3. Do **not** change the block-window math from 139: with an exact `scroll_total` the existing
   `min`/`max` anchor logic is correct, and touching it would risk the previous fix.

## Verification log

| Check | Result |
|---|---|
| `cargo test -p nexus-session --lib` | 65 passed |
| `cargo test --locked --workspace --all-features --no-fail-fast` (pinned 1.97.1) | 55 binaries, 701 passed, 7 failed — all 7 pre-existing (`nexus-domain` Windows-only basename, 6× `nexus-ui::launch` macOS path identity) |
| New test on the base commit (`git show HEAD:…` + the test appended) | failed: `the block must hold one live region … 20 rows ["history-21" …]` |
| `cargo test -p nexus-terminal` | 55 passed |
| `cargo test -p nexus-ui --lib` | 206 passed, 6 failed (`launch::tests::*`, pre-existing macOS path identity) |
| `cargo fmt --all -- --check` | passed |
| `cargo clippy --locked --workspace --all-targets --all-features -D warnings` (pinned 1.97.1) | passed |
| `cargo clippy` with the host's Homebrew 1.99.1 | failed on pre-existing `assert_is_empty` in `nexus-ergonomics` (file untouched) |
| `python3 scripts/static-validate.py` | failed first: `terminal-core contract: authoritative alacritty terminal surface is incomplete` — the guard requires the literal `parser.advance(term, bytes)`. Updated to accept the line-by-line call chain with a comment; then passed (`103146 files; workspace manifest ff2dca6bc2ea`) |
| Throughput probe (release, 120×40, 94 MiB of append-style output) | 121.9 MiB/s after vs 121.0 MiB/s before; 1.54M vs 1.53M lines/s |
| Redraw probe (20 000 in-place redraws of a 20-row region) | 157 ms after vs 169 ms before |
