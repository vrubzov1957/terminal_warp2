# Nexus Terminal — Iteration 139 Working Notes

## Task

Two user-reported defects, both in the live terminal path. Sources of truth: the task text, the
diagnostic guide `tmp/debug-guide-single-line-output-and-mouse-ru.md` (written by the previous
investigator), the snapshot in `tmp/nexus однострочный - 20261026-0215/`, and the code.

### Item 1 — a running block collapses to one mutating line

| # | Acceptance criterion | State at entry |
|---|---|---|
| 1.1 | A running block whose command streams output keeps showing **all** rows it produced (bounded by `blocks.max_live_lines`), in a tab whose terminal scrollback is already saturated. | not done — reproduced (probe `J`): 1 row, `non_empty=0` |
| 1.2 | A TUI that is force-killed while owning the alternate screen must not poison the session: the next command must render on the primary grid with normal scrollback. | not done — reproduced (probe `K`): 1 row, and the terminal stays in `ALT_SCREEN` forever |
| 1.3 | A window resize that happens while a TUI owns the alternate screen must not leave the block anchor on a stale geometry epoch (permanent 1-row frame). | not done — reproduced (probe `H`, also confirmed by the guide §7) |
| 1.4 | A long logical line that soft-wraps must be visible as all of its physical rows, not only the row under the cursor. | covered by 1.1–1.3 (same window math) |
| 1.5 | Regression tests fail on the base commit and pass after the fix. | not done |

### Item 2 — mouse input never reaches a TUI (`opencode`)

| # | Acceptance criterion | State at entry |
|---|---|---|
| 2.1 | A left click inside an alternate-screen TUI is encoded as an SGR 1006 report and written to the PTY; the TUI reacts (opencode list selection, vim cursor placement). | not done — no encoder, no handler |
| 2.2 | Wheel events over an alternate-screen TUI become `\x1b[<64/65;…M`; over the timeline (no mouse mode) they keep scrolling Nexus history. | not done — no handler on either surface |
| 2.3 | Drag/motion reporting works when the TUI enables 1002/1003. | not done |
| 2.4 | When the TUI exits, mouse input returns to Nexus (block selection, history scroll) — no double handling. | not done |
| 2.5 | Unit tests cover the encoder mapping (button/coords/modifiers/mode gating). | not done |

## Initial repository state

- Branch `main`, commit `7e82ee9` (merge of the Windows PTY PR).
- Untracked: `.intent-data/sources/` (not ours, untouched) and
  `crates/nexus-session/examples/window_probe.rs` (temporary probe left by the previous
  investigator — this iteration folds its useful scenarios into `terminal_surface.rs` tests and
  deletes the probe).
- No modified tracked files.

## Code map

| Path | Responsibility | What changes |
|---|---|---|
| `crates/nexus-session/src/terminal_surface.rs` | Authoritative `alacritty_terminal::Term` per pane; block anchor + live/completed frame window | monotone absolute line ids, saturated-grid drift repair, alt-screen epoch repair, force-leave alt on completion |
| `crates/nexus-session/src/session.rs` | PTY reader → model worker → projection; freeze at completion | force-leave alt when a block completes |
| `crates/nexus-ui/src/pane.rs` | `render_capture` (alt screen), `render_timeline` (blocks), `write_foreground_bytes` | mouse handlers for both surfaces |
| `crates/nexus-domain/src/session.rs` | `TerminalModes` published to the UI | carry the real alacritty mouse mode |
| `docs/specs/TZ_ADR_Nexus_Terminal_Block_Architecture_v2.md` | FR-TERM-009 (mouse 1000/1002/1003/1006) | requirement being implemented |

## Hypotheses and checks

Baseline probe (`cargo run -p nexus-session --example window_probe`, 40×6 grid):

```
F  control: fresh screen                     : live_lines=31 non_empty=30 start=0 total=31 truncated=false
A  begin_block only, screen scrolled          : live_lines=30 non_empty=29 start=0 total=30 truncated=false
B  re-anchor + 1 resize mid-run              : live_lines=31 non_empty=30 start=0 total=31 truncated=false
C  re-anchor + 2 resizes back to back        : live_lines=31 non_empty=30 start=0 total=31 truncated=false
D  resize immediately after the C re-anchor  : live_lines=31 non_empty=30 start=0 total=31 truncated=false
E  late C boundary                           : live_lines=21 non_empty=20 start=0 total=21 truncated=false
G  freeze with prompt clamp                  : live=31 frozen=30 truncated=false
H  resize while in alt-screen, then exit alt  : live_lines=1 non_empty=0 start=27 total=28 truncated=true
I  alt-screen enter/exit, no resize           : live_lines=28 non_empty=27 start=0 total=28 truncated=false
J  saturated scrollback (    20)              : live_lines=1 non_empty=0 start=0 total=1 truncated=false
J  saturated scrollback (  1000)              : live_lines=1 non_empty=0 start=0 total=1 truncated=false
K  stuck in alt-screen, no resize             : live_lines=1 non_empty=1 start=0 total=1 truncated=false
R  real start_server stream (fresh/scrolled)  : 171 lines both
```

| Hypothesis | How checked | Result |
|---|---|---|
| H1a: resize while `ALT_SCREEN` leaves `anchor.geometry_epoch` stale → `start == end == cursor row` forever | probe `H` | **confirmed** (1 line; `I` without the resize is healthy) |
| H1b: anchor parked on the bottom row + `TermDamage::Full` | probe `A`/`F` | **refuted** (30–31 lines) |
| H1c: lost reflow carry-over | probe `B`/`C`/`D` | **refuted** in isolation |
| H2: history hidden (`clear_visual_history`) | `virtual_items` in the log only grows | **refuted** |
| **H5 (new): saturated scrollback freezes `history_size()`, so the absolute row ids the anchor uses stop tracking content** | probe `J` with a scrollback of 20 and of 1000 lines | **confirmed** — deterministic 1 row |
| **H6 (new): a TUI killed while owning the alternate screen never emits `\x1b[?1049l`; the terminal stays in the alt buffer where `history_size()` is permanently 0** | probe `K` | **confirmed** — 1 row, and every later command inherits it |

Why H5 matches the snapshot: the tab `uv` (session `b4d554bd…`) ran for ~103 h and completed a
block with `output_lines=3142` at 23:14:36, i.e. that block is the one that pushed the pane's
scrollback to its cap; 8 s later the next block of the *same* command reported `output_lines=1`
and the perf sample at 23:15:00 shows `source_build_rows=1 terminal_cell_rows=1
source_build_cells=215` (one wide row). No resize wake-up was recorded for that session in the
whole log (`terminal_wakeup_resize` is non-zero only for session `d154a949…`), and the tab was in
`inlinepassthrough`, so neither H1a nor H6 explains this specific snapshot — H5 does. H1a and H6
are still real defects of the same window math and are fixed here because they produce the exact
same symptom and the guide's probe already proved them.

## Work plan

- [x] Recon: task, guide, snapshot, code, probe baseline
- [x] 1.1 Monotone absolute line ids (`scroll_total`) + saturated-grid drift repair
- [x] 1.2 Force-leave a dead alternate screen at the start of the next block (`begin_block`)
- [x] 1.3 Repair the anchor epoch across an alt-screen resize
- [x] 1.5 Regression tests for J / K / H
- [x] 2.x Mouse: expose the real `TermMode`, encode SGR 1006 in `render_capture`, gate on `foreground_input_active()`
- [x] 2.5 Unit tests for the encoder mapping (6 tests in `nexus-ui::pane::tests`)
- [x] Delete `crates/nexus-session/examples/window_probe.rs` (its scenarios are now `#[test]`s)
- [x] Gates: `fmt-check`, `check`, `clippy`, `test`, `static`
- [x] ADR 0031, CHANGELOG, report

## Decisions, risks, must-not-break

- **Absolute row ids become monotone.** Today `absolute = history_size + grid_row`. Once the
  scrollback is full, `history_size` is pinned while the grid keeps rotating, so every id silently
  starts pointing at different content. Introduce `scroll_total` (lines that ever scrolled off the
  top) and use it instead of `history_size` for every absolute coordinate. When the scrollback is
  not saturated `scroll_total == history_size`, so behaviour is unchanged; the drift only has to be
  measured while saturated (or when the alternate screen is active, where ids are not folded at
  all).
- **Drift measurement.** Scrolling marks `TermDamage::Full`, so damage rows cannot report it, and a
  saturated `Grid` rotates its ring without a counter. Measure the shift by locating the rows of
  the previous frame in the new grid (signatures of the visible rows), and fall back to the
  newline count of the chunk as an upper bound. The measurement runs only while a block is active
  and `history_size()` did not grow, so the steady-state hot path is untouched.
- **Force-leaving the alternate screen** at the start of the next block (not at completion: the
  completed frame still has to read the alt buffer) is what Warp does and what the existing
  `frame_for_completed_block` doc comment already promises. Risk: a program that legitimately stays
  in the alt screen after its marker is gone — it cannot, because a block completes only after
  `OSC 133;D`, i.e. after the program exited, and a new block can only start after that.
- **Must not break:** `resize_preserves_streamed_output_of_running_block`,
  `resize_between_log_phases_still_freezes_full_pre_tui_output`,
  `alternate_screen_damage_does_not_corrupt_the_block_anchor`,
  `resize_without_active_block_stays_loss_free_for_the_next_lifecycle`, and the Windows deferred
  completion path (`markers_precede_screen_rows`).
- **Mouse must not steal input from Nexus.** Gate strictly on `foreground_input_active()` **and** a
  mouse mode requested by the program; otherwise wheel/click keep their current meaning.

## Open questions

- Should a saturated-scrollback pane keep attributing rows at all, or degrade to "show the visible
  screen"? Acting on the conservative option: keep exact attribution via `scroll_total`, and clamp
  to the retained range (with `truncated_before=true`) when the block's start fell off the top.
- The probe's scenario `K` shows the alt-screen poison also affects `freeze_surface_output`. Acting
  on: force-leave at completion, which restores the primary grid before the freeze.
- `window_probe.rs` is a temporary artifact. Acting on: delete it once its scenarios exist as
  `#[test]`s (the tests are the durable form).

## Verification log

| Command | Result | Note |
|---|---|---|
| `cargo run -p nexus-session --example window_probe` (base) | passed | baseline table above |
| `cargo run -p nexus-session --example window_probe` (after the fix) | passed | `H` 6 rows, `I` 28, `J(20)` 26, `J(1000)` 30, `K` 30; probe then deleted |
| `cargo test -p nexus-session --lib` | 64 passed | includes the 3 new regression tests |
| the same 3 tests on the base worktree (`/tmp/nexus-base`) | **failed** | `1 rows`, `the primary grid must be active again`, `1 row(s)` |
| `cargo test -p nexus-ui --lib mouse_` | 6 passed | SGR 1006 encoder mapping |
| `cargo test -p nexus-ui --lib` | 206 passed, 6 failed | the 6 are `launch::tests::*`, pre-existing (`/var` vs `/private/var` on macOS) |
| `cargo test -p nexus-terminal --lib` | 55 passed | |
| `just fmt-check` | passed | |
| `just check` | passed | |
| `just clippy` (pinned 1.97.1) | passed | `-D warnings`, whole workspace, all targets |
| `just test` (pinned 1.97.1) | 7 pre-existing failures | `nexus-domain::shell::tests::full_paths_use_the_basename_only` (Windows-only) + 6 `nexus-ui::launch::tests::*`; both files untouched by this iteration |
| `just static` | passed | 107664 files; manifest `ff2dca6bc2ea` |

Environment note: the host resolves `cargo` to Homebrew 1.99.1 while `rust-toolchain.toml` pins 1.97.1.
`scripts/lib/toolchain.sh` only prepends `~/.cargo/bin` when `cargo` is *absent*, so `just` bypasses the
pin. With 1.99.1, `just clippy` fails on pre-existing lints in `nexus-mascot`, `nexus-domain`
(`assert_is_empty`) and `nexus-session` (`map_unwrap_or` in `profile.rs`) that 1.97.1 does not emit.
Gates were therefore run with `PATH="$HOME/.rustup/toolchains/1.97.1-aarch64-apple-darwin/bin:$PATH"`.

## Step log

- 2026-10-27: recon; baseline probe run; root causes H1a/H5/H6 isolated; working document created.
- 2026-10-27: item 1 fixed (`scroll_total`, alt force-leave, stale-epoch window) + 3 regression tests;
  probe re-run and deleted.
- 2026-10-27: item 2 — `MouseTracking`/`mouse_sgr` published by the surface and the projection,
  SGR 1006 forwarding on `render_capture` (press/release/motion/wheel, per-cell motion dedupe),
  6 encoder tests.
- 2026-10-27: gates, ADR 0031, CHANGELOG, report.
