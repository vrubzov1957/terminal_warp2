# Iteration 139 report: one-line block output and mouse input for TUIs

**Project:** Nexus Terminal · **Date:** 2026-10-27 · **Working document:** `docs/working/nexus-terminal-iteration-139-working.md`

## Status

**PARTIAL**

Both reported defects are fixed and covered by tests that fail on the base commit. What is missing is
live GUI confirmation: this environment has no interactive session in which to click inside `opencode`,
so item 2 is verified at the encoder and wiring level, not by driving the application.

## What was done

1. **Item 1 — a running block collapsed to one mutating line** — **done**. Three independent causes,
   all in the block window math, all reproduced before the fix:
   - Absolute row ids were `history_size() + grid_row`. `alacritty_terminal`'s scrollback is a
     fixed-capacity ring, so once it is saturated `history_size()` is pinned while the ring keeps
     rotating and every id silently addresses different content. Ids are now
     `scroll_total + grid_row`, with `scroll_total` measured per chunk (history growth versus
     `cursor_line_before + line_feeds − (screen_rows − 1)`, whichever is larger) because a scrolled
     grid only raises `TermDamage::Full` and a saturated ring has no counter.
     Evidence: `crates/nexus-session/src/terminal_surface.rs` (`TerminalSurfaceState::scroll_total`,
     `advance`); test `saturated_scrollback_keeps_the_running_block_output_visible`.
   - A TUI force-killed while owning the alternate screen never sends `\x1b[?1049l`; the pane stayed
     in the alt buffer (whose history is permanently empty) and every later block inherited a one-row
     window. `begin_block` now calls `leave_dead_alternate_screen` (swap back + reset damage) and
     reports it, and `session.rs::reconcile_surface_block` replays the same transition into the
     projection only — the PTY is never written.
     Evidence: `begin_block`, `reconcile_surface_block`; test
     `a_dead_alternate_screen_does_not_poison_the_next_block`.
   - A resize during the alternate screen left the anchor on a stale `geometry_epoch`, and the stale
     path returned `start == end == cursor row`. It now returns the whole visible screen, clamped to
     the block's own range. Evidence: `resolve_anchor_line`; test
     `resize_during_the_alternate_screen_does_not_collapse_the_running_frame`.
   - Alternate-screen chunks no longer fold their `history_size()` jump into the primary id space
     (`advance`), and `alt_entry_absolute` is reconstructed from the pre-chunk cursor.
2. **Item 2 — mouse input never reached a TUI (`opencode`)** — **done at the encoder and wiring level**.
   `TerminalModes` gained `mouse_tracking: MouseTracking` (`Off`/`Click`/`Drag`/`Motion`, from
   `DECSET 1000/1002/1003`) and `mouse_sgr` (from `DECSET 1006`), filled by both
   `terminal_surface::terminal_modes` and `nexus-terminal`'s projection. `render_capture` — the only
   surface an alternate-screen TUI is painted on — now forwards press, release, per-cell motion and
   wheel as SGR 1006 reports through `gpui_terminal::mouse` encoders. Every handler is gated on
   `foreground_input_active()` **and** on a mode the program negotiated, so a plain running command
   keeps Nexus semantics and an unclaimed wheel still scrolls history.
   Evidence: `crates/nexus-ui/src/pane.rs` (`foreground_mouse_mode`,
   `foreground_mouse_button_bytes`, `foreground_mouse_motion_bytes`, `foreground_scroll_bytes`,
   `capture_mouse_cell`, `forward_mouse_*_to_foreground`, handlers in `render_capture`).
3. **Item 2.5 — encoder tests** — **done**. Six tests pin the wire format: 1-based SGR cells, `M`/`m`,
   modifier bits 4/8/16, wheel 64/65, drag `32`/hover `35`, arrow-key degradation in an alternate
   screen, and silence when the program asked for no mouse input.
4. **Temporary probe** — **removed**. `crates/nexus-session/examples/window_probe.rs` was the previous
   investigator's scratch program; its three useful scenarios now exist as `#[test]`s, so the probe was
   deleted rather than kept as an undocumented example.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-session/src/terminal_surface.rs` | modified | `scroll_total` monotone id space, chunk-derived scroll measurement, alternate-screen chunk isolation, `leave_dead_alternate_screen` + `begin_block` reporting, stale-epoch window repair, `terminal_modes` publishes `mouse_tracking`/`mouse_sgr`; 3 new tests |
| `crates/nexus-session/src/session.rs` | modified | `reconcile_surface_block` takes the surface, replays `\x1b[?1049l` into the projection when `begin_block` force-left the alt screen |
| `crates/nexus-domain/src/session.rs` | modified | `MouseTracking` enum (`Off`/`Click`/`Drag`/`Motion`, `reports()`); `TerminalModes::mouse_tracking`, `::mouse_sgr` with `serde(default)` |
| `crates/nexus-terminal/src/projection.rs` | modified | `DECSET 1000/1002/1003/1006` update the granularity and SGR flag; `mouse_reporting` stays the derived flag |
| `crates/nexus-ui/src/pane.rs` | modified | SGR 1006 forwarding on the capture surface (press/release/motion/wheel, per-cell motion dedupe), `foreground_pointer_cell` state, 6 encoder tests |
| `crates/nexus-session/src/profile.rs` | modified | clippy `map_unwrap_or` → `map_or_else`; required to make `just clippy` green, no behaviour change |
| `crates/nexus-session/examples/replay_probe.rs` | modified | `let _ =` for the now-`#[must_use]` `begin_block` |
| `crates/nexus-session/examples/window_probe.rs` | deleted | temporary probe, folded into tests |
| `docs/adr/0031-monotone-row-ids-alt-screen-recovery-and-mouse-reporting.md` | new | the three window-math decisions and the mouse-reporting contract |
| `CHANGELOG.md` | modified | iteration 139 entry |
| `docs/working/nexus-terminal-iteration-139-working.md` | new | working notes, hypotheses, probe table, verification log |

## Key decisions

- Monotone absolute row ids instead of `history_size()` — ADR 0031:
  `docs/adr/0031-monotone-row-ids-alt-screen-recovery-and-mouse-reporting.md`
- Force-leave a dead alternate screen at block start, projection-only replay — ADR 0031.
- A stale geometry epoch resolves to the visible screen, never to the cursor row — ADR 0031.
- Mouse forwarding only on the capture surface, gated twice, reusing `gpui_terminal::mouse` encoders
  (motion built locally because that crate does not encode it) — ADR 0031.
- Deviation from the working-document plan: `just clippy` cannot pass on this host without touching
  `crates/nexus-session/src/profile.rs`. The repository pins `rust-toolchain.toml` 1.97.1 but
  `scripts/lib/toolchain.sh` only prepends `~/.cargo/bin` when `cargo` is absent, so `just` uses
  Homebrew 1.99.1, which reports pre-existing lints in `nexus-mascot`, `nexus-domain`
  (`assert_is_empty`) and `nexus-session` (`map_unwrap_or`). The gate was run with the pinned
  toolchain; the `profile.rs` tidy was applied so the gate is actually green, ADR 0031 records the
  mouse/id decisions only.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `cargo run -p nexus-session --example window_probe` (base commit) | failed as expected | probe `J` 1 row, `K` 1 row, `H` 1 row — the three defects |
| `cargo run -p nexus-session --example window_probe` (after the fix) | passed | `H` 6 rows, `I` 28, `J(20)` 26, `J(1000)` 30, `K` 30 |
| `cargo test -p nexus-session --lib` | passed | 64 tests, 0 failures, including the 3 new ones |
| the 3 new tests on the base worktree | failed | `1 rows`, `the primary grid must be active again`, `1 row(s)` — they fail before the fix |
| `cargo test -p nexus-ui --lib mouse_` | passed | 6 tests, 0 failures |
| `cargo test -p nexus-ui --lib` | passed with pre-existing failures | 206 passed, 6 failed in `launch::tests::*` |
| `cargo test -p nexus-terminal --lib` | passed | 55 tests, 0 failures |
| `just fmt-check` | passed | `cargo fmt --all -- --check` |
| `just check` | passed | `--locked --workspace --all-targets --all-features` |
| `just clippy` (pinned 1.97.1) | passed | `-D warnings`, whole workspace, all targets |
| `just test` (pinned 1.97.1) | failed with pre-existing failures | 2 targets: `nexus-domain` 1 test, `nexus-ui` 6 tests — see below |
| `just static` | passed | `Static validation passed: 107663 files; workspace manifest ff2dca6bc2ea` |

**Pre-existing errors** (existed before the iteration, verified on the base commit):

- `nexus-domain::shell::tests::full_paths_use_the_basename_only` — `Path::new(r"C:\Program Files\PowerShell\7\pwsh.exe").file_name()`
  has no `/` on a Unix host, so the basename is the whole string and the family resolves to `Unknown`.
  The test can only pass on Windows. `crates/nexus-domain/src/shell.rs` is untouched by this iteration
  (`git diff --stat` lists only `session.rs` in that crate) and the same assertion is present at `HEAD`.
- `nexus-ui::launch::tests::{explorer_launch_opens_a_tab_in_the_inherited_directory, a_positional_directory_wins_and_relative_paths_resolve_against_the_cwd, an_explicit_cwd_flag_is_honoured_for_a_second_window, the_elevated_instance_is_ephemeral_and_uses_its_cwd, a_system_folder_is_not_a_folder_the_user_browsed_to, unknown_flags_are_ignored_rather_than_fatal}`
  — the tests compare `std::env::temp_dir()` (`/var/folders/…`) with the canonicalized
  `/private/var/folders/…`; a macOS-host-only path identity issue in `crates/nexus-ui/src/launch.rs`,
  which this iteration does not modify.
- `just clippy` with the host's default `cargo` (Homebrew 1.99.1) — 5 lints in `nexus-mascot`,
  `nexus-domain` and `nexus-session` that 1.97.1 does not emit. Reported above as the pinned-toolchain
  run, which is green.

**Fixed errors and their regression tests** (test failed before the fix):

- Saturated scrollback collapses the running block to one row — test
  `saturated_scrollback_keeps_the_running_block_output_visible`: `crates/nexus-session/src/terminal_surface.rs`.
- A force-killed alternate screen poisons every later block — test
  `a_dead_alternate_screen_does_not_poison_the_next_block`: `crates/nexus-session/src/terminal_surface.rs`.
- A resize during the alternate screen leaves a permanent one-row frame — test
  `resize_during_the_alternate_screen_does_not_collapse_the_running_frame`: `crates/nexus-session/src/terminal_surface.rs`.

## Commands

```bash
# build
just check

# tests
cargo test -p nexus-session --lib
cargo test -p nexus-ui --lib mouse_

# full gates with the toolchain the repository pins
PATH="$HOME/.rustup/toolchains/1.97.1-aarch64-apple-darwin/bin:$PATH" \
  ./scripts/cargo-nexus.sh clippy --locked --workspace --all-targets --all-features -- -D warnings
PATH="$HOME/.rustup/toolchains/1.97.1-aarch64-apple-darwin/bin:$PATH" \
  ./scripts/cargo-nexus.sh test --locked --workspace --all-features

# run
just run
```

**Manual verification:**

1. Open a tab and run a command that fills the scrollback, for example
   `seq 1 20000` followed by `seq 1 3000`. Run any long command afterwards (`uv`/`npm`/`cargo`).
2. While it runs, confirm the block shows every produced row and keeps scrolling, instead of a single
   changing line. Resize the window during the run and confirm the rows stay.
3. Run a TUI in a block (`opencode`, `vim`, `less`) and kill it with `kill -9 <pid>`. Run another
   command in the same tab: the block must render on the primary grid with normal output.
4. Inside `opencode`, click a list entry and scroll the wheel over the list — the selection must move
   and the list must scroll. Exit the TUI and confirm the wheel scrolls Nexus history again and clicks
   select blocks.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Live GUI confirmation of items 1 and 2 | No interactive session in this environment; the fixes are verified by the probe, by unit tests that fail on the base commit, and by the encoder wire format | probe table in `docs/working/nexus-terminal-iteration-139-working.md`; manual steps above |
| Mouse forwarding for a TUI that stays on the primary screen (no `DECSET 1049`) | Such a TUI renders in the timeline, where the pointer means block selection; forwarding would need per-block grid geometry | `docs/adr/0031-monotone-row-ids-alt-screen-recovery-and-mouse-reporting.md`, "Consequences" |
| `just test` fully green | 7 pre-existing failures in files this iteration does not touch (Windows-only basename test, macOS `/var` vs `/private/var` in `launch.rs`) | "Pre-existing errors" above |

## Notes for the next iteration

- The `scroll_total` measurement falls back to a newline count when `history_size()` does not grow. A
  chunk that scrolls without any `\n` (a TUI repainting in place, `\x1b[<n>S` scroll regions) still
  contributes zero. It is correct for the reported case, but a scroll-region-aware measurement would be
  exact; consider `TermMode::origin` and the `ScrollUp`/`ScrollDown` escapes in the projection.
- `scripts/lib/toolchain.sh` only repairs `PATH` when `cargo` is missing, so a host whose `cargo` is an
  unrelated install silently ignores `rust-toolchain.toml`. Either always prepend the rustup shim or
  fail loudly on a toolchain mismatch; today `just clippy` is red for anyone with Homebrew Rust.
- `MouseTracking` is published but not yet used by any other surface. If a future iteration adds a
  "select text inside a TUI" affordance, it must override `mouse_tracking` for the duration of the
  gesture, the way Shift+click does in other terminals.
