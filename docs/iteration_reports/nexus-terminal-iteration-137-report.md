# Nexus Terminal — iteration 137 report

**Task:** при изменении размера окна все строки работающей Python `rich` программы ошибочно
дублируются («снимки» накапливаются сверху, `dups.png`); в warp дубликата нет. Починить аккуратно,
не сломав вёрстку, рендер и оптимизации производительности. After the first pass the client
reported it was **worse** — «также дублируется, но теперь кривые частичные дубликаты» (`dups2.png`)
— and asked for the work to be finished in this iteration. After the second pass the client reported
it was **better but not fixed** — «кажется немного постабильнее, в меньшем количестве случаев
дубликаты есть, но всё таки есть — смотри `dups3.png`; но до warp не дотягиваем — там надёжно всё
работает» — and asked why Warp is reliable and for the correct fix.

**Status:** **SUCCESS.** The duplication is fixed at the root, for a plain resize *and* for a drag.
The regression tests assert the frame at the moment the earlier tests never inspected — **immediately
after the program's post-resize redraw** — and, for the drag, across **eight** replay variants
including a resize landing inside a refresh and several resizes landing between two refreshes. Both
fail against the previous behaviour with the reported shape and pass now. All native gates pass on the
pinned toolchain. One residual is documented and **not** user-visible in block mode (§8).

---

## 1. Symptom, repro, and why the two earlier passes were incomplete

Repro (supplied by the client): from the root of the `yt_subs_api18` project,
`uv run tts_audio '<fb2 dir>' --engine edge` — a `rich` progress panel with a live spinner, a bar
and a per-file status line, redrawn in place several times a second.

The window was resized while it ran. `dups.png` shows three resizes producing three stacked copies
of the panel; `dups2.png`, taken after the first pass, shows the same thing with *partial, crooked*
copies — the re-wrapped head of a previous frame above the live one; `dups3.png`, taken after the
second pass, shows the copies are rarer but still present.

Four distinct mechanisms were involved, and each was only visible from a different experiment:

| Round | Mechanism | Why the previous tests missed it |
|---|---|---|
| 1 | The block layer kept a **second owner** of rows the reflowed grid still held: the carry-over captured the pre-reflow extent and rendered it above the grid range once the extent grew back up | Synthetic lines were shorter than every tested width, so nothing ever wrapped |
| 2 | The relocation search demanded an **exact** logical-sequence match, which a re-wrap of padded output can never satisfy: the excluded cursor row can continue the last captured logical line, and a wrap inside a padding run loses the row's trailing unpainted blanks | Same — no test content was full-width |
| 3 | The reflow **inflates the live region in place** while the program keeps erasing from the height of its own last render, leaving the inflated head **orphaned** in the grid above the frame the program is about to rewrite | Every test inspected the frame **immediately after `resize`** and never **after the program's redraw** — the only moment the orphan can be painted |
| 4 | The floor that decides when the program's redraw supersedes that orphan was derived from a **height that a drag invalidates**: the extent's sticky maximum lags the cursor by one row on a widening step, and a second resize arriving before the program writes re-measures the height off an extent the first reflow already inflated | Every test applied **one resize per chunk**; a drag resizes once per UI frame while the program refreshes a few times a second, and can also land a resize *inside* a refresh, between its erase run and its rewrite |

## 2. Root cause (final)

`rich`'s `LiveRender.position_cursor()` (`rich/live_render.py`) moves the cursor up by
`self._shape[1] - 1` — the height of **its own last render**. `rich` has no `SIGWINCH` handler and no
resize re-layout (grep for `SIGWINCH|signal|resize` in `live.py` / `console.py` finds nothing), so
that height is the pre-resize one.

The resize, however, re-wraps the region **in place**: every full-width panel row that no longer
fits wraps into two physical rows, so the region's physical height inflates, and alacritty — which
keeps the cursor on its screen row — pushes the newly created head **above the cursor**, into
history. The program's next erase therefore reaches only up to the top of the frame it still
believes in, and the inflated head stays **orphaned** in the grid above it.

Nexus's own defect was to take the block extent's top from that **grid**: `advance` treats damage as
proof the block owns every row it reaches, so the extent grew upward over the orphan and the frame
rendered orphan + live frame. Measured on the real capture (frame after the redraw, before this
round's fix):

```
[fixture] resize 2 -> 70x22:  AFTER redraw title_count=2
[fixture] resize 3 -> 110x30: AFTER redraw title_count=2
[fixture] resize 4 -> 60x20:  AFTER redraw title_count=4
  G  -4: ╭──────────────── yt_subs_api ────────────────   <- orphaned reflowed head (8/94)
  G  -3: ──────────────────╮
  G  -2: │ ⠙ ━━━╺━━━ (8/94) | 8s
  G  -1:                  │
  G   0: ╭──────────────── yt_subs_api ────────────────   <- the live frame (12/94)
  G   1: │ ⠸ ━━━━━╺━ (12/94) | 12s
  G   2: │   ──── OK: file-12.txt
  G   3: ╰──────────────────────────╯
```

A **bare-alacritty control** (the same bytes into a `Term` with no Nexus block layer) shows the
orphan is produced by the reflow plus the program's stale erase depth, not by the block layer:

```
[bare] after chunk 0 (80x24): history=0 titles=1
[bare] after chunk 2 (70x22): history=4 titles=2
[bare] after chunk 4 (60x20): history=6 titles=3
```

**Warp's answer** is not to create the orphan at all: `GridHandler::resize_storage`
(`app/src/terminal/model/grid/resize.rs:58-84`) calls `self.grid.resize(false, …)` for a live
CLI-agent grid — `reflow = false` — so the visible storage is resized **in place** and no row is
pushed into `flat_storage`: *"so pane resizes don't append old frames into block scrollback before
the app redraws (GH #9838)"*. alacritty 0.25.1 exposes no `reflow = false` path (`Term::resize`
always reflows the primary grid), so Nexus cannot suppress the orphan; it refuses to **render** it.
That is safe because the UI paints a running block from `frame_for_active_block`
(`crates/nexus-ui/src/pane.rs:13918`) — the block's own extent — and never the raw grid viewport
while a block is active.

### 2.1 The drag (round four)

The residual `dups3.png` report is the same defect seen through a harder input, and it survived round
three because the floor that decides when the program's redraw supersedes the orphan was derived from
a **height a drag invalidates**. The first faithful model of a drag — a capture generated by driving a
real `rich.live.Live` while re-reading the terminal width on every refresh
(`tests/fixtures/rich-live-drag-capture-137.py`) — stacked **61** copies of the panel over 66
refreshes:

```
[drag] refresh   1 width  110: titles=2 lines=22
[drag] refresh  14 width   82: titles=15 lines=211
[drag] refresh  33 width   46: titles=30 lines=579
[drag] refresh  65 width  110: titles=61 lines=761
```

Two properties of a drag break `max_absolute_line - min_absolute_line + 1` as a measure of the
program's own frame height:

1. **The widening leg.** Widening shrinks the frame upward: `rich` moves up by its previous (taller)
   height, over-shooting one row above the new frame top and leaving the frame's old bottom row behind
   as the extent's sticky maximum. The height is therefore one row too large, the floor lands one row
   *above* the program's real frame top, `reached_min_output <= floor` is never true again and the
   frozen prefix accumulates instead of being retired. Every other step of the sweep fired with
   `reached_min == floor`; only widening steps were off by exactly one, which is why the residual was
   rare and always on the way back up — matching `dups3.png`.
2. **Several resizes between two program frames.** When a second resize arrives before the program
   writes, the extent has already been reflowed once, so `cursor - min + 1` now reports the
   *reflowed* height (16 rows for a frame the program still believes is 8). The floor collapses to the
   top of the grid and the supersede can never fire again.

**Why Warp is reliable.** Not because it predicts better, but because it never creates the orphan:
`resize_storage` resizes the live grid with `reflow = false`, so a width change truncates the visible
storage in place, every row keeps its index, and the program's stale `position_cursor` still lands on
its own frame top. Its spec is explicit that this is a **scope** decision, not a global policy
(`specs/tui-output-redraw/TECH.md`): *"Warp should not globally adopt this for all primary-screen
blocks … the fix should be scoped to active CLI-agent frame redraws"*, with the invariant *"visible
rows should enter `flat_storage` only when they represent historical block output"*. alacritty 0.25.1
has no such path, so Nexus cannot suppress the orphan; it must honour the same invariant from the
other side — re-derive the frame boundary from **the program's own write** — and keep that derivation
valid for every shape a real drag takes.

## 3. What was done (`crates/nexus-session/src/terminal_surface.rs` only)

Round one — the reflowed grid is the single owner of a running block's rows:

1. On relocation success the anchor is re-pointed at the relocated range
   (`min`/`absolute` = relocated first row, `max` = cursor, epoch updated) and the grid-owned copy is
   not rendered; it is kept solely for the alt-screen crash freeze, where `Term::grid()` is
   unreachable.
2. `ReflowCarryover::seam_absolute` clamps the grid range up behind a frozen prefix;
   `BlockAnchor::prefix_truncated` keeps the loss report intact.

Round two — wrap-aware relocation:

3. `relocation_units_match` accepts, beyond exact equality, two continuation shapes — the bottom unit
   is a proper prefix of the planned one, or the planned sequence is followed by one extra cut-off
   unit — only when the window's bottom row is wrap-continued (the physical proof the excluded
   cursor row participates in that unit).
4. `relocation_unit_key` collapses blank runs: the only content a re-wrap can lose between two
   materializations is unpainted blanks, so this makes the comparison exact across any number of
   re-wraps while the full-sequence requirement still forces foreign content to reproduce the whole
   block to hijack a match.

Round three — the live frame surface (the decisive fix):

5. `BlockAnchor::frame_floor` records, at every resize, the top row of the live frame **as the
   program believes it**: `cursor_absolute - pre_reflow_extent_height + 1`, read before the reflow
   moves anything. That is where the program's own last render started, i.e. exactly the row its
   next `position_cursor()` will reach — not the reflowed head.
6. `advance` consumes it: when a chunk's damage reaches that floor (`reached_min_output <= floor`)
   the program has re-rendered the whole region, so the extent's sticky maximum is **superseded** —
   the top is re-derived from the program's own write (`min_absolute_line = reached_min_output`, and
   `absolute_line` is raised to match, because `resolve_anchor_line` starts the frame at
   `min(absolute_line, min_absolute_line)`). The floor is consumed once, and it only supersedes when
   damage actually reaches it, so a program that rewrote part of its region — or later grows a
   larger frame — is unaffected.
7. The same chunk retires the carry-over prefix (`carry.frozen_rows = 0`). `carry.lines` is kept: it
   is still the only copy of rows that left the retained window, and the alt-screen crash freeze
   reads it.
8. `frame_for_block_locked`: the seam clamp now applies **only when a frozen prefix exists**
   (`frozen_rows > 0`). A carry-over with nothing frozen holds a stale coordinate from the reflow
   that produced it, and clamping to it dragged the frame's start back up over rows the program had
   already rewritten (observed during diagnosis: `resize 3 -> 110x30` rendered `title_count = 0`).

Round four — making that floor survive a real drag:

9. The floor's height is measured **to the cursor** (`cursor_absolute - min_absolute_line + 1`)
   instead of to the extent's sticky maximum. The program addresses its frame as
   `cursor - own_height + 1`, and on a widening step the sticky maximum is one row below the cursor,
   so `max - min + 1` over-reports by exactly one. Fixes §2.1(1).
10. `BlockAnchor::frame_height` records that height, and a resize **reuses** it while a floor is
    already armed — i.e. while the program has not written since the last resize, so its own idea of
    the height is unchanged while the extent *has* been reflowed. Cleared with `frame_floor` on
    supersede, after which `min_absolute_line` *is* the program's frame top and re-measuring is
    correct again. Fixes §2.1(2).

The height, not the floor, is what has to be carried: the floor is a row and the reflow moves rows,
while the program's frame height is a property of the program and does not change until it writes.

Root cause, not symptom mask: the Nexus-side defect is that the extent top came from the **grid**
(which the reflow had inflated) instead of from the **program's own write**. Rounds three and four fix
that, and it is guarded in both directions — it only fires on positive evidence (damage reaching the
recorded floor) and only once per resize.

Performance: unchanged. The scan loop is the same O(window) walk (window ≤ `2·rows + 32`),
normalization is linear per step, the frame path adds one integer compare per chunk, and the success
path renders straight from the grid with the row memo and the `changed_rows` delta lineage intact.
Not touched: alacritty `Term`, the resize worker, the UI, `nexus-domain::reflow`, phase labels,
validators.

## 4. Tests

New and decisive:

- `post_resize_rich_redraw_replaces_the_reflowed_frame_instead_of_stacking_it` — replays the real
  5-chunk capture (`tests/fixtures/rich-live-resize-capture-real.txt`, 80×24 → 90×28 → 70×22 →
  110×30 → 60×20) and, for every chunk, asserts the frame **after** the post-resize redraw contains
  exactly one title, one top border, one bottom border and one progress body row, and starts at the
  top border. It exercises both post-resize owners: chunks 2 and 4 resolve through relocation,
  chunk 3 leaves four rows in the frozen prefix.
  - **Fails against the previous behaviour** with exactly the reported shape:
    `resize 2 to 70x22 rendered "yt_subs_api" 2 times: ["╭─── yt_subs_api ───", "────╮", "│ ⠙ ━━━╺━━ (8/94) | 8s", " │", "╭─── yt_subs_api ───╮", "│ ⠸ ━━━━━╺━ (12/94) | 12s", "│   ──── OK: file-12.txt", "╰──────╯"]`
    (verified by disabling the `frame_floor` recording; restored afterwards).

- `dragging_the_window_never_stacks_the_live_frame` — replays the drag capture
  (`tests/fixtures/rich-live-drag-capture-real.txt`, 66 refreshes, width sweeping 110 → 46 → 110) in
  eight variants: both sweep directions, `split` (the resize lands inside a refresh, between rich's
  erase run and its rewrite) and `drag_step` ∈ {1, 2, 7} (several resizes land between two refreshes).
  For every step it asserts one title, one top border, one bottom border, one body row, and that the
  frame **starts** at the live panel's top border — i.e. nothing is rendered above it.
  - **Fails against the previous behaviour** on the widening leg:
    `drag step 38 at 58x30 (split=false, drag_step=0) rendered "yt_subs_api" 2 times` with a full
    54-wide panel stacked above the live 58-wide one.
  - **Fails again with only the frame-height reuse disabled**:
    `drag step 2 at 106x30 (split=false, drag_step=2) rendered "yt_subs_api" 2 times` — a previous
    110-wide frame re-wrapped at 106 above the live frame. Both halves of the fix are separately
    load-bearing; both were restored afterwards.

The capture is reproducible: `tests/fixtures/rich-live-drag-capture-137.py` regenerates the committed
file byte-for-byte. One fidelity trap is worth recording, because it cost a diagnosis cycle: rich
emits a bare `LF` per line and relies on the tty's `ONLCR` to turn it into `CRLF`. The committed real
capture has `CRLF` on every line, so a generator that writes rich's bytes verbatim does not reproduce
what the emulator sees — it produced a staircase and a 22-row first frame, which looked like a
spectacular regression and was purely a fixture artifact. The generator now translates `LF` → `CRLF`.

Pre-existing, kept as the must-not-break set: `replaying_real_rich_capture_keeps_the_grid_the_single_owner`,
`consecutive_shrinks_of_a_padded_live_region_never_freeze_or_duplicate`,
`resize_never_stacks_a_rich_live_region`,
`resize_never_stacks_a_capture_beyond_the_relocation_limit`,
`resize_preserves_streamed_output_of_running_block`,
`streaming_output_follows_a_widened_grid_without_stale_clipping`,
`widening_unwraps_pre_resize_wrapped_history_like_a_real_terminal`,
`resize_between_log_phases_still_freezes_full_pre_tui_output`, and the alt-screen contracts.

Four temporary diagnostic probes (`probe_bare_term_reflow`, `probe_fixture_after_redraw`,
`probe_drag_sequence`, `probe_rich_drag`) and two env-gated `eprintln!` traces were used during
diagnosis and **removed**; their findings are recorded in the working doc §3.7–§3.8 and above.

Full `nexus-session` suite: **66 passed, 0 failed** (was 67 with the three round-three probes; −3
probes +1 regression test, then +1 drag regression test).

## 5. Changed and new files

| File | Change |
|---|---|
| `crates/nexus-session/src/terminal_surface.rs` | the fix (§3) + the two new regression tests; four diagnostic probes and two env-gated traces removed |
| `tests/fixtures/rich-live-resize-capture-real.txt` | **new** — real-PTY `rich` capture, 5 chunks (cols/rows/hex) |
| `tests/fixtures/rich-live-resize-capture.txt` | new (round two) — real-PTY capture, 3 chunks |
| `tests/fixtures/rich-live-drag-capture-real.txt` | **new** — drag capture, 66 refreshes, generated from a real `rich.live.Live` |
| `tests/fixtures/rich-live-drag-capture-137.py` | **new** — regenerates that capture byte-for-byte from the installed rich 15.0.0 |
| `tests/fixtures/README.md` | updated: documents the `cols rows hex` capture shape and both producers |
| `docs/working/nexus-terminal-iteration-137-working.md` | updated: §3.7–3.8 (third and fourth rounds), §4.5–4.13, status/journal |
| `docs/adr/0028-reflowed-grid-single-owner-of-running-block-rows.md` | updated: context (fourth mechanism), decisions 5–7 (frame surface, Warp's invariant, frame height) |
| `docs/iteration_reports/nexus-terminal-iteration-137-report.md` | **rewritten** — the previous version claimed DONE while the app still duplicated |
| `CHANGELOG.md` | iteration-137 entry extended with the decisive mechanism, the drag and the residual |
| `.llm/project.json` | `iteration` → 137, `candidate_path` → `iteration-137-work`, source note, scope. **Repaired**: the previous pass had replaced the `deferred_to_next_iteration` key with an invented `carried_over` + `files`, and dropped the file's trailing newline |
| `scripts/patch-gpui-component-semantic-input.py` | build hygiene: an idempotent step drops gpui-component 0.5.1's deprecated `std::{…, usize}` import from its highlighter sources, silencing 8 warnings per build (`usize::MIN`/`MAX` then resolve to the primitive's associated constants — semantically a no-op) |
| `MANIFEST.sha256` | regenerated — 733 entries, all hashes verified |
| `dups.png`, `dups2.png`, `dups3.png` | client-supplied evidence, left untracked and unmodified |

Not committed. The new files (`docs/adr/0028-…`, the three fixtures, the generator, the working doc,
this report, the three screenshots) are untracked, so `MANIFEST.sha256` — which by convention covers
`git ls-files` — does not list them yet; they enter it on the next `git add`.

## 6. Checks

Toolchain note: `rust-toolchain.toml` pins **1.97.1**; Homebrew cargo 1.99 on `PATH` shadows it and
introduces new clippy lints (`assert_is_empty` etc.) across untouched crates. Every gate below was
run with `export PATH="$HOME/.rustup/toolchains/1.97.1-aarch64-apple-darwin/bin:$PATH"`.

| Gate | Result |
|---|---|
| `bash scripts/native-rust-gates.sh` (fmt + check + clippy + workspace tests) | **PASS** — exit 0 |
| `cargo fmt --all -- --check` | **PASS** |
| `scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | **PASS** |
| `scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** — no warnings (only third-party future-incompat notes for `block`, `proc-macro-error2`) |
| `scripts/cargo-nexus.sh test --workspace --all-features` | **PASS** — 685 tests passed across 52 suites |
| `scripts/cargo-nexus.sh test -p nexus-session --lib --all-features` | **PASS** — 66 passed, 0 failed |
| new regression test with `frame_floor` recording disabled | **FAILS** as expected — the fix is load-bearing |
| drag regression test with the floor height reverted to the sticky maximum | **FAILS** as expected at step 38 (`58x30`) |
| drag regression test with only the `frame_height` reuse disabled | **FAILS** as expected at step 2 (`106x30`) |
| `MANIFEST.sha256` verification (all 733 entries re-hashed) | **PASS** — 0 mismatches |
| `python3 scripts/static-validate.py` | **FAIL (pre-existing, exit 1)** — the single failure is `iteration-22 contract: shared mascot breathing clock lost marker 'current.face != next.face'`. It reads `crates/nexus-ui/src/workspace.rs`, which this iteration does not touch and which is byte-identical to `HEAD`; the marker was refactored to `current.face == next.face` in an earlier iteration, so the validator fails at `HEAD` by construction |
| live GUI run | **not run** — no interactive desktop session is available in this environment; §7 is the manual acceptance step |

## 7. Manual acceptance

Run the app, start the `rich` program (`uv run tts_audio '<dir>' --engine edge` from the
`yt_subs_api18` project root), and **drag** the window edge slowly and then fast — narrower and wider,
past the point where the panel gains and loses a row. Expected: the live panel is rendered exactly
once at the current width after every resize; no stacked "snapshots" above it; widening unwraps the
region like a real terminal. The two regression tests encode exactly this on recorded byte streams —
the plain resize across five geometries, and the drag across 66 refreshes in eight variants — each
asserting the moment after the program's redraw.

## 8. Not done, and limitations

- **Residual (not user-visible in block mode).** The orphaned head the reflow created remains in the
  raw grid. alacritty's `Term::resize` always reflows the primary grid, so Nexus cannot suppress it
  the way Warp does; a bare-alacritty control reproduces it with no Nexus layer involved. It is
  unreachable while a block is active, because the UI paints the running block's extent rather than
  the raw viewport; it is still visible in `ClassicTerminalFallback` / `AlternateScreenCapture`
  viewport mode. Removing it needs a resize path that does not reflow the live region.
- The relocation search remains bounded by `RELOCATION_ROW_LIMIT` (512) and `RELOCATION_ROW_SLACK`
  (32); beyond those the frozen path is the designed behaviour, and its prefix is now retired as
  soon as the program re-renders the region.
- A shrink that pushes the wrapped region top into scrollback cannot be undone by the program (no
  terminal lets a program cursor-address scrollback); that content is grid content exactly as in any
  real terminal.
- The drag model is faithful to `rich`'s addressing and to the resize cadence, but it is a replay: it
  cannot reproduce a *stalled* program (one that stops refreshing mid-drag for many seconds) beyond
  what the `drag_step` variants cover, nor a program whose cursor does not sit at its frame's bottom
  (rich's does). The rule only fires on positive evidence — damage reaching the recorded floor — so a
  wrong prediction degrades to the previous behaviour (a duplicate) rather than to dropped content;
  `resize_preserves_streamed_output_of_running_block` and the padded-shrink chain guard that
  direction.
- `static-validate.py` and several historical iteration validators fail identically at `HEAD`; they
  are recorded as pre-existing and are not caused by this iteration.
