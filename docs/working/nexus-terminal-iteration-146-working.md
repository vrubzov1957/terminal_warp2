# Working document: iteration 146 — libghostty-vt spike, canvas baseline, wrap-aware chunks and action tests

> Document status: in progress — started retroactively after the user asked for the iteration log
> Started: 2026-12-07 · Last updated: 2026-12-07 (closed)
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

The user asked to commit iteration 145 and then implement four follow-ups from the iteration-145
report:

| # | Task item | Acceptance criterion | State | Evidence |
|---|---|---|---|---|
| 0 | Commit iteration 145 | Clean commit of the 145 work, leaving unrelated user data alone | done | `bf6cbdd feat(session): iteration 145 — exact scroll capture, running paging and permission-free visual tests`; only `?? .intent-data/sources/` remains untouched |
| 1 | `libghostty-vt` spike behind a feature flag | Link the real 1.0.2 library, adapter for parsing/state only, differential corpus against `TerminalSurfaceHandle`, no UI/SSH/Windows migration | done (spike) | `crates/nexus-vt-ghostty` (FFI + tests), `scripts/prepare-libghostty-vt.sh`, wrapper hook, shared 8-case corpus + 1 documented divergence |
| 1b | No future drift between alacritty/Ghostty and across OSes | One neutral contract, one corpus, run on every target before an engine can be selected | done (seam + Linux run; CI only commented) | `crates/nexus-vt-engine` (`VtEngine`, `conformance`), `nexus-session::SurfaceVtEngine`, `crates/nexus-vt-ghostty/tests/conformance.rs`; macOS + Linux aarch64 pass |
| 2 | Incremental line-based rendering: one canvas element for the visible area | One pane-level canvas paints all visible prepared chunks; no rewrite of `pane.rs` geometry | verified already present | `pane.rs::render_terminal_viewport_scene_overlay` + `paint_terminal_scene_chunk_at_bounds`; per-chunk views contribute layout only. This was implemented during 145; 146 records the baseline |
| 3 | Remove hard breaks at 24-row chunk boundaries | Completed resident blocks group source rows into logical units before chunking, so reflow joins wrapped lines across the old 24-row boundary; large/paged blocks keep the bounded fallback | done (resident completed ≤4096 rows) | `pane.rs::logical_output_chunks`; tests `logical_chunks_do_not_split_a_soft_wrapped_line`, `large_or_running_output_keeps_uniform_chunk_ranges` |
| 4 | Harness semantic actions instead of pointer clicks | `scripts/visual-test.sh --action new-tab` dispatches the real `NewTab` handler and the screenshot shows two tabs | done | `nexus_ui::dispatch_named_action`, `install_visual_test_actions`, `visual_test.py --action`, `/tmp/nexus-visual-146-actions/initial.png` |

## 2. Initial repository state

- Branch `main` at `bf6cbdd` (iteration 145 committed).
- Uncommitted at start: `?? .intent-data/sources/` (pre-existing untracked user data; never touched).
- Pinned toolchain 1.99.1; every cargo invocation goes through `scripts/cargo-nexus.sh`.
- Source material: `tmp/rec145-2.md` (Ghostty + line rendering), ADR 0036 (reflow/paging), ADR 0037
  (migration schedule), ADR 0038 (visual harness).

## 3. Decisions taken in this iteration

1. **Platform artifacts come from the signed 1.0.2 release; Linux is built from source.** The
   release publishes a universal macOS xcframework, `windows-gnu` zips for x86_64/aarch64, wasm and
   signed source+deps tarballs; there is no Linux prebuilt. `scripts/prepare-libghostty-vt.sh`
   uses the prebuilt on macOS/Windows and builds Linux with Zig 0.17.x per
   `PACKAGING-LIBGHOSTTY.md`. Everything is staged under `target/nexus-third-party` only when
   `NEXUS_LIBGHOSTTY_VT=1`; ordinary builds never touch it.
2. **The spike is a separate crate, but both engines share one contract.** `nexus-vt-ghostty` owns
   the only `unsafe` FFI in the workspace (workspace forbids unsafe elsewhere). The neutral
   `nexus-vt-engine` crate defines `VtEngine` (write/resize/columns/rows/viewport-lines) and the
   single conformance corpus. `GhosttyVt` and `nexus_session::SurfaceVtEngine` both implement it;
   the app still uses alacritty directly. No UI, SSH, Windows, store or session runtime wiring is
   touched, so iteration 146 cannot regress the shipping engine.
3. **Differential testing, not eyeballing.** The tests feed the same corpus to
   `TerminalSurfaceHandle` and to Ghostty and compare exact viewport rows. Findings so far:
   plain text, wrapping, CR progress, scroll/scroll-region, cursor/erase and growing-width reflow
   match; shrinking a grid below an already-wrapped line anchors the viewport differently (Ghostty
   scrolls to the tail, alacritty keeps the cursor row). The divergence is pinned by its own test
   and recorded for the migration ADR.
4. **Canvas work is already at the intended baseline.** Iteration 145 introduced a single
   pane-level canvas (`render_terminal_viewport_scene_overlay`) that paints every visible prepared
   chunk/segment in one paint pass; the per-chunk elements are layout-only. Iteration 146 does not
   rewrite it. The remaining canvas step (content-driven scene without per-chunk list items) is
   future work, not a regression.
5. **Chunk boundaries should follow logical lines for small completed blocks.** The 24-row chunk is
   a virtual-list geometry unit. For completed, resident blocks (≤ 4096 source rows) we can pack
   source rows into chunks that only end at a non-wrapped line, keeping a logical line intact and
   letting render-time reflow join it. Large or paged blocks keep the bounded 24-row fallback so
   the UI never scans a million rows or creates an unbounded item.
6. **Harness interactions are semantic actions.** `Window::dispatch_action` with the real action
   types is deterministic, unlike raw pointer coordinates (ADR 0038). `dispatch_named_action` is the
   single mapping from stable harness names to workspace/prompt actions.
7. **No engine-selection layer exists yet, so the seam is the contract, not a switch.** The app has
   no `cfg(feature = "ghostty")` and no runtime config. Adding a switch before the shared corpus is
   green on a target would recreate the macOS-only drift risk. The trait + corpus land now; the
   switch stays future work.
8. **Do not link the C++ runtime.** The default 1.0.2 build bundles simdutf and its static
   pkg-config has an empty `Libs.private`; a static C hello and the Rust tests link without
   `-lc++`. Only a future `-fsys=simdutf` build would need it.
9. **CI is intentionally not added yet.** The repository still has only the manual macOS workflow
   even for the app. The Linux/Windows staging commands and the exact test are recorded as a TODO
   in `.github/workflows/ci.yml`, `build.rs` and the prepare script; the local cross-builds and the
   Linux container run prove the commands themselves.

## 4. Code map

| File / module | Responsibility | Change |
|---|---|---|
| `crates/nexus-vt-ghostty/` | new spike crate | FFI bindings, `GhosttyVt` safe wrapper, pinned divergence test |
| `crates/nexus-vt-engine/` | new neutral crate | `VtEngine` trait + one differential corpus used by every backend |
| `crates/nexus-session/src/vt_engine.rs` | new adapter | `SurfaceVtEngine` implements `VtEngine` over the shipping alacritty surface |
| `crates/nexus-vt-ghostty/build.rs` | link only with feature | searches `GHOSTTY_VT_LIB_DIR`; links `ghostty-vt` (Unix) or `ghostty-vt-static` (Windows); no C++ runtime |
| `crates/nexus-vt-ghostty/tests/conformance.rs` | new | runs the shared corpus against Ghostty and the alacritty surface |
| `scripts/prepare-libghostty-vt.sh` | new | downloads/verifies/extracts the 1.0.2 macOS archive into `target/nexus-third-party` |
| `scripts/cargo-nexus.sh` | wrapper | optional `NEXUS_LIBGHOSTTY_VT=1` hook exports the staged library path |
| `crates/nexus-ui/src/actions.rs` | new named dispatcher | `dispatch_named_action(name, …)` mapping to real actions |
| `crates/nexus-app/src/main.rs` | feature-gated harness | `install_visual_test_actions` schedules named actions |
| `scripts/visual_test.py` | harness CLI | `--action`, env wiring, manifest entries |
| `crates/nexus-ui/src/pane.rs` | virtual chunks / reflow | logical chunk ranges for resident completed blocks, wrap-aware item mapping |

## 5. Hypotheses and checks

| # | Hypothesis | Check | Result | Conclusion |
|---|---|---|---|---|
| H1 | The published Ghostty archive can be linked without Zig | download + `clang` hello + Rust FFI | confirmed | prebuilt universal static lib works with `-lghostty-vt -lc++` |
| H2 | Ghostty parsing/state matches the current surface on ordinary output | differential corpus | mostly confirmed | 5 parity cases; shrinking-resize viewport anchor differs |
| H3 | The single-canvas baseline already exists | read `render_timeline` / `render_terminal_viewport_scene_overlay` | confirmed | no rewrite needed now |
| H4 | 24-row chunk boundaries split wrapped lines for resident blocks | read `reflow_output_chunk_rows` comment + chunk range code | confirmed | build logical chunk ranges for small completed blocks |
| H5 | Real actions can be driven without pointer synthesis | `--action new-tab` visual run | confirmed | two tabs in the captured frame |
| H6 | Linux can be built and run without a prebuilt | Zig 0.17.1 source build + `zig cc` link + Debian container | confirmed | x86_64 and aarch64 C programs ran; aarch64 Rust conformance passed |
| H7 | Windows static archive links with the name our build script uses | cross-link with `zig cc -target x86_64-windows-gnu` | confirmed | PE32+ executable produced with `ghostty-vt-static.lib` |
| H8 | The shared trait/corpus catches real backend differences | run the corpus on macOS and Linux | confirmed | all 8 cases pass on both; the known shrink divergence stays a separate pinned test |

## 6. Work plan

- [x] Step 0 — commit iteration 145
- [x] Step 1 — recon, read `tmp/rec145-2.md`, ADR 0036/0037/0038, store/chunk/render code
- [x] Step 2 — download/verify the prebuilt Ghostty library; prove C link
- [x] Step 3 — add `nexus-vt-ghostty` feature-gated FFI crate + safe adapter
- [x] Step 4 — differential corpus vs `TerminalSurfaceHandle`; pin the shrinking-resize divergence
- [x] Step 5 — semantic action dispatcher + app scheduler + harness `--action`
- [x] Step 6 — verify `--action new-tab` on the real window
- [x] Step 7 — logical chunk ranges for resident completed blocks + item-index mapping
- [x] Step 8 — tests for wrapped-line chunk packing and unchanged fixed layout for paged blocks
- [x] Step 9 — anti-drift seam: `VtEngine` + shared corpus, adapters for Ghostty and alacritty
- [x] Step 10 — cross-OS validation: macOS prebuilt, Linux source build/run, Windows cross-link
- [x] Step 11 — gates: fmt, clippy (workspace + feature + Ghostty feature), workspace tests, static validation
- [x] Step 12 — ADR 0039 (spike result + platform matrix), CHANGELOG, iteration report, `check_report.py`
- [x] Step 13 — remove temporary Linux/source build trees, keep only the macOS staging

## 7. Verification log

| Date | Command | Result | Notes |
|---|---|---|---|
| 2026-12-07 | `git commit` iteration 145 | passed | `bf6cbdd`; `.intent-data/sources/` left untracked |
| 2026-12-07 | `clang … libghostty-vt.a` hello | passed | printed a 6-line scrollback from a 4-row terminal |
| 2026-12-07 | `scripts/prepare-libghostty-vt.sh` | passed | SHA256 verified, library + headers staged |
| 2026-12-07 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt` | passed | 6 tests: 5 parity, 1 pinned divergence |
| 2026-12-07 | `scripts/cargo-nexus.sh build -p nexus-app --features visual-test-capture` | passed | action dispatcher compiles |
| 2026-12-07 | `scripts/visual-test.sh --action new-tab` | passed | `/tmp/nexus-visual-146-actions/initial.png` shows two tabs |
| 2026-12-07 | Zig 0.17.1 source build on macOS | passed | `libghostty-vt.a` + dylib; path must not be under the `/tmp` symlink |
| 2026-12-07 | Zig `-Dtarget=x86_64-linux-gnu` build | passed | `libghostty-vt.a`; C hello cross-linked |
| 2026-12-07 | Linux x86_64 C hello in Debian (colima/docker, qemu) | passed | printed `ghostty hello ok` |
| 2026-12-07 | Zig `-Dtarget=aarch64-linux-gnu` build | passed | `libghostty-vt.a`; C hello cross-linked |
| 2026-12-07 | Linux aarch64 Rust tests in `rust:1.99.1-bookworm` | passed | 1 divergence + shared conformance test, 0 failures |
| 2026-12-07 | Windows x86_64 cross-link | passed | `zig cc -target x86_64-windows-gnu -DGHOSTTY_STATIC … ghostty-vt-static.lib` produced PE32+ |
| 2026-12-07 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt` | passed | shared corpus on macOS, 0 failures |
| 2026-12-07 | `scripts/visual-test.sh --command 'yes WRAP \| head -c 3000' --action new-tab --resize 640x480` | passed | action + resize path; command output not visible because the action switched to the new tab (documented) |
| 2026-12-07 | `scripts/visual-test.sh --command 'yes WRAP \| head -c 3000' --resize 640x480` | passed | `/tmp/nexus-visual-146-wrap-final/resized.png` shows the wrapped block after reflow |
| 2026-12-07 | `cargo fmt --all -- --check` | passed | final tree |
| 2026-12-07 | `scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` | passed | final tree |
| 2026-12-07 | `scripts/cargo-nexus.sh clippy -p nexus-app --all-targets --features visual-test-capture -- -D warnings` | passed | final tree |
| 2026-12-07 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh clippy -p nexus-vt-ghostty --all-targets --features libghostty-vt -- -D warnings` | passed | final tree |
| 2026-12-07 | `scripts/cargo-nexus.sh test --workspace` | passed | 66 test binaries/suites, 0 failures |
| 2026-12-07 | `python3 scripts/static-validate.py` | passed | final tree, manifest `da5247481c1a` |
| 2026-12-07 | `python3 …/check_report.py docs/iteration_reports/nexus-terminal-iteration-146-report.md` | passed | complete, no contradictions |

## 8. Step log

- 2026-12-07 — Committed 145; confirmed the working tree only has the pre-existing `.intent-data/sources/`.
- 2026-12-07 — Recon: Ghostty 1.0.2 release assets, headers, examples; store chunk code; 24-row reflow comment; action registry; existing pane-level canvas.
- 2026-12-07 — Downloaded and verified the macOS xcframework; linked a C hello and a resize/reflow example.
- 2026-12-07 — Added `nexus-vt-ghostty`, `prepare-libghostty-vt.sh`, wrapper env hook; first FFI wrapper then switched viewport reads to the render-state row iterator (formatter includes scrollback and trims blanks).
- 2026-12-07 — Fixed wide-cell spacer handling via `ghostty_cell_get(WIDE)`; differential tests now pass. Documented shrinking-resize anchor divergence.
- 2026-12-07 — Added `dispatch_named_action`, `install_visual_test_actions`, `--action`; verified two tabs in a real capture.
- 2026-12-07 — Finished logical chunk ranges and their tests; fixed the two anchor tests by rebuilding cached chunks after direct test output replacement.
- 2026-12-07 — Installed Zig 0.17.1 via Homebrew; built libghostty-vt from the signed source for macOS, x86_64 Linux and aarch64 Linux. The macOS source build exposed a Zig relative-path bug under the `/tmp` symlink; the staging script now builds inside `target/nexus-third-party`.
- 2026-12-07 — Cross-linked C hello programs for Linux x86_64/aarch64 and Windows x86_64; ran Linux binaries in Debian containers and the aarch64 Rust conformance suite.
- 2026-12-07 — Added `nexus-vt-engine` (`VtEngine` + one corpus), `SurfaceVtEngine`, `GhosttyVt` impl and `tests/conformance.rs`; macOS and Linux both pass.
- 2026-12-07 — Removed the unnecessary `-lc++` link (default release bundles simdutf); recorded CI as a TODO comment rather than adding a workflow.
- 2026-12-07 — Final gates green (fmt, workspace/feature/Ghostty clippy, workspace tests, static validation). Updated the root `Cargo.lock` local entries for the two new crates.
- 2026-12-07 — Deleted the Linux staging directories, the container target tree, the Zig source/deps checkout and all `/tmp` Ghostty build trees; kept only `target/nexus-third-party/libghostty-vt-1.0.2` (macOS) and the visual evidence under `/tmp/nexus-visual-146-*`.

## 9. Open questions

- Should the migration preserve Ghostty's tail-visible viewport anchor on shrinking resize, or Nexus's current stored-row reflow? ADR 0039 records the choice for the spike; the migration iteration must decide.
- When CI is introduced, run the shared corpus on macOS, Linux x86_64 and Windows (not only aarch64 Linux); the Windows link is proven but no runtime exists on this host.
- Logical chunk ranges for resident completed blocks cost one scan (≤ 4096 rows) at freeze. If profiling shows a stall, persist per-chunk wrap metadata at write time instead.
- The action harness currently exposes workspace and prompt actions; per-block filters need a block-index parameter and remain manual.
