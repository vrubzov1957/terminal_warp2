# Iteration 140 report: a redrawn `rich` region is no longer duplicated

**Project:** Nexus Terminal · **Date:** 2026-10-28 · **Working document:** `docs/working/nexus-terminal-iteration-140-working.md`

## Status

**PARTIAL**

The regression is fixed, its cause is proven, and the iteration-139 fix it interacts with still
passes. What is missing is a live GUI confirmation: this environment cannot drive the application,
so the fix is verified by replaying an authentic captured `rich` stream through the production
terminal surface and by a regression test that fails on the base commit.

## What was done

1. **Item 1.1 — a `rich` `Live`/`Progress` region is rendered once, not dozens of times** — **done**.
   Root cause: iteration 139 measured the scroll of a PTY chunk as
   `cursor_row + count('\n') − (screen_rows − 1)`, which assumes the cursor only moves down. A
   cursor-addressed renderer erases its region, moves the cursor up and rewrites it, so one 2 KiB
   chunk of `rich` output carries ~15 line feeds and scrolls nothing. `scroll_total` therefore ran
   ahead of the grid on every redraw. Because `BlockAnchor::min_absolute_line` is a running
   *minimum*, it froze at its first value while `scroll_total` grew, so `start_line` slid up through
   the scrollback; the block then rendered "the scrollback up to the live region", and
   `alacritty_terminal::Storage::compute_index` aliases out-of-range rows instead of panicking, so
   the extra rows appeared as copies of rows already shown.
   Fix: `advance_observing_scroll` feeds the chunk one line at a time and reads the cursor row where
   each `\n` applies; a feed that leaves the cursor in place is exactly one scrolled row.
   `history_size()` growth stays as a lower bound (exact while the ring is not saturated, and it also
   catches `CSI S`). A chunk that touches the alternate screen now uses `observed_scroll` alone
   instead of a blanket zero, so the primary rows that scrolled *before* the buffer swap are counted
   again. The `active_block` special case is gone, so the steady-state and block paths can no longer
   disagree.
   Evidence: `crates/nexus-session/src/terminal_surface.rs` (`advance_observing_scroll`, `advance`);
   probe table in the working document (base: 224 rows / 31 distinct / worst repeat 17 — after: 6–8
   rows, no repeats).
2. **Item 1.2 — the frozen block is clean too** — **done**. The regression test also freezes the
   block (`frame_for_completed_block`) and asserts one live region with the newest redraw.
3. **Item 1.3 — the iteration-139 fix still holds** — **done**.
   `saturated_scrollback_keeps_the_running_block_output_visible`,
   `a_dead_alternate_screen_does_not_poison_the_next_block` and
   `resize_during_the_alternate_screen_does_not_collapse_the_running_frame` pass unchanged, because a
   chunk of append-style output feeds one line at a time at the bottom row, which the new rule counts
   exactly as the old estimate did.
4. **Item 1.4 — regression test fails on the base commit** — **done**. Test
   `a_redrawn_live_region_does_not_repeat_its_rows` was appended to the `HEAD` source and run there:
   it fails with `the block must hold one live region, not its redraw history: 20 rows
   ["history-21", …]`; it passes with the fix.
5. **Item 1.5 — no throughput regression** — **done**. Release build, 120×40, 94 MiB of append-style
   output: 121.9 MiB/s (1.54M lines/s) against 121.0 MiB/s (1.53M lines/s) on the base commit;
   20 000 in-place redraws of a 20-row region: 157 ms against 169 ms.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-session/src/terminal_surface.rs` | modified | new `advance_observing_scroll` (per-line-feed scroll measurement), `advance` routes every chunk through it and drops the chunk-level estimate and the `active_block` branch; new test `a_redrawn_live_region_does_not_repeat_its_rows` |
| `scripts/static-validate.py` | modified | the `terminal-core` guard required the literal `parser.advance(term, bytes)`; it now also accepts the line-by-line call chain, with a comment stating why both satisfy "one Term, one parser" |
| `docs/adr/0032-per-line-feed-scroll-measurement.md` | new | the decision, its arithmetic, and the `Storage` aliasing hazard; supersedes decision 2 of ADR 0031 |
| `CHANGELOG.md` | modified | iteration 140 entry |
| `docs/working/nexus-terminal-iteration-140-working.md` | new | material orientation, hypotheses, probe table, verification log |

## Key decisions

- Measure the scroll **per line feed** instead of per chunk; keep `history_size()` growth as a lower
  bound; remove the `active_block` special case — ADR 0032:
  `docs/adr/0032-per-line-feed-scroll-measurement.md`.
- Do not touch the block-window math from 139: with an exact `scroll_total` it is correct, and
  changing it would put the previous fix at risk for no gain.
- Deviation from the working-document plan: none. One build-side action was necessary before any
  code could be compiled — see "Pre-existing errors" below.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `./scripts/prepare-portable-pty-windows-patch.sh` | passed | required to build at all on this host, see below; writes only under `target/` |
| `cargo test -p nexus-session --lib` | passed | 65 tests, 0 failures (includes the 3 tests from 139 and the new one) |
| `cargo test -p nexus-session` (all targets) | passed | 65 tests in the lib, the platform-gated integration binaries register 0 tests on macOS |
| `cargo test -p nexus-terminal` | passed | 55 tests, 0 failures |
| `cargo test -p nexus-ui --lib` | failed with pre-existing failures | 206 passed, 6 failed in `launch::tests::*` |
| `cargo test --locked --workspace --all-features --no-fail-fast` (pinned 1.97.1) | failed with pre-existing failures | 55 test binaries, 701 passed, 7 failed — the 1 `nexus-domain` and 6 `nexus-ui` failures listed below |
| the new test on the base commit | failed as expected | `the block must hold one live region, not its redraw history: 20 rows ["history-21" …]` |
| `cargo fmt --all -- --check` | passed | `cargo fmt --all` applied once first |
| `cargo check --locked --workspace --all-targets --all-features` | passed | `Finished dev profile in 19.90s` |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` (pinned 1.97.1) | passed | whole workspace, all targets |
| `cargo clippy` with the host's Homebrew 1.99.1 | failed with pre-existing lint | `clippy::assert_is_empty` in `crates/nexus-ergonomics/src/lib.rs:3123`, a file this iteration does not touch |
| `python3 scripts/static-validate.py` | passed | `Static validation passed: 103146 files; workspace manifest ff2dca6bc2ea` |
| `cargo run --release -p nexus-session --example advance_bench` (temporary probe, deleted after measuring) | passed | 121.9 vs 121.0 MiB/s; 157 vs 169 ms per 20 000 redraws |

**Pre-existing errors** (existed before the iteration, verified on the base commit):

- **The checkout could not be compiled at all on this host.** `.cargo/config.toml` pins
  `portable-pty = { path = "target/nexus-third-party/portable-pty-0.9.0" }` unconditionally, while
  `scripts/cargo-nexus.sh` deliberately applies that Windows-only patch only on Windows
  (commit `7ce7ff5`). With the directory absent, every `cargo` invocation from the repository root
  failed with `patch location … does not contain packages matching portable-pty`. Running
  `scripts/prepare-portable-pty-windows-patch.sh` (host-neutral, writes only under `target/`)
  restored the state iteration 139 was verified in. The checked-in config is the defect; it is left
  untouched because changing dependency wiring is outside this iteration's scope.
- `nexus-domain::shell::tests::full_paths_use_the_basename_only` — `Path::new(r"C:\Program Files\PowerShell\7\pwsh.exe").file_name()`
  has no `/` on a Unix host, so the family resolves to `Unknown`. The test can only pass on Windows;
  `crates/nexus-domain/src/shell.rs` is untouched by this iteration.
- `nexus-ui::launch::tests::{explorer_launch_opens_a_tab_in_the_inherited_directory, a_positional_directory_wins_and_relative_paths_resolve_against_the_cwd, an_explicit_cwd_flag_is_honoured_for_a_second_window, the_elevated_instance_is_ephemeral_and_uses_its_cwd, a_system_folder_is_not_a_folder_the_user_browsed_to, unknown_flags_are_ignored_rather_than_fatal}`
  — `std::env::temp_dir()` (`/var/folders/…`) versus the canonicalized `/private/var/folders/…`; a
  macOS-host path identity issue in `crates/nexus-ui/src/launch.rs`, not modified here.
- `just clippy` with the host's default `cargo` (Homebrew 1.99.1) — `assert_is_empty` in
  `nexus-ergonomics`, a lint 1.97.1 does not emit. Reported above as the pinned-toolchain run, which
  is green.

**Fixed errors and their regression tests** (test failed before the fix):

- A redrawn live region repeats its rows in a running block — test
  `a_redrawn_live_region_does_not_repeat_its_rows`:
  `crates/nexus-session/src/terminal_surface.rs`.

## Commands

```bash
# build
./scripts/cargo-nexus.sh check --locked --workspace --all-targets --all-features

# tests
./scripts/cargo-nexus.sh test -p nexus-session --lib
./scripts/cargo-nexus.sh test -p nexus-terminal
./scripts/cargo-nexus.sh test -p nexus-ui --lib

# full gates with the toolchain the repository pins
PATH="$HOME/.rustup/toolchains/1.97.1-aarch64-apple-darwin/bin:$PATH" \
  ./scripts/cargo-nexus.sh clippy --locked --workspace --all-targets --all-features -- -D warnings
PATH="$HOME/.rustup/toolchains/1.97.1-aarch64-apple-darwin/bin:$PATH" \
  ./scripts/cargo-nexus.sh test --locked --workspace --all-features --no-fail-fast

# run
just run
```

**Manual verification:**

1. Open a tab and let its scrollback fill (`seq 1 20000`). Run the reported command in that tab:
   `cd /Users/user/Dev/yt_subs_api18 && uv run summaries /Users/user/Desktop/Валом/subtitles/ --modes default#mistral#medium#1,socratic#5-mistral-medium`.
2. While it runs, the block must show **one** live region: the `Общий прогресс …` header and the
   task lines, updating in place — not a growing column of repeated groups.
3. Resize the window during the run: the region must stay one region (a reflow may re-shape rows).
4. Let the command finish: the frozen block must keep the final region only.
5. Repeat in a fresh tab: behaviour must be identical to the long-lived tab (this is the difference
   the report was about).

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Live GUI confirmation of items 1.1–1.3 | No way to drive the application from this environment, and the user's own session was not touched; verification is a replay of an authentic captured stream through the same `TerminalSurfaceHandle` the pane uses, plus a regression test that fails on the base commit | probe table in `docs/working/nexus-terminal-iteration-140-working.md`; manual steps above |
| `alacritty_terminal`'s out-of-range row aliasing left as is | `Storage::compute_index` wraps instead of failing, which is what turned a wrong window into plausible-looking duplicated rows. A clamp inside `styled_line_from_grid` would hide the next window bug behind blank rows rather than surface it | ADR 0032, "Consequences" |
| The checked-in `.cargo/config.toml` still cannot build on macOS without the prepared `target/` directory | Dependency wiring is outside this iteration's scope | "Pre-existing errors" above |

## Notes for the next iteration

- A scroll produced without any line feed (`CSI S`, `ESC D`, `ESC E`) is counted only while the
  scrollback is not saturated. `ESC D`/`ESC E` could be observed the same way `\n` is, if a program
  ever needs it; `CSI S` would need its parameter.
- A feed that neither moves the cursor nor scrolls — the cursor parked below a `DECSTBM` region —
  counts as one row. Rare next to the fixed case, and it degrades to a bounded offset.
- `scroll_total` is still exact only while the surface is alive: it is not persisted, so a restored
  session starts a new id space (already true of block anchors).
- `.cargo/config.toml` should get the same host conditional the wrapper already has, or the wrapper
  should be the only source of the patch section; today a macOS checkout cannot build without running
  the Windows prepare script first.
