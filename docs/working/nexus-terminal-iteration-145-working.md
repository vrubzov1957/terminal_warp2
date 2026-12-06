# Working document: iteration 145 — architectural stabilization of output, tabs and rendering

> Document status: complete — iteration report: `docs/iteration_reports/nexus-terminal-iteration-145-report.md` (PARTIAL)
> Started: 2026-12-06 · Last updated: 2026-12-07
> This is the iteration's memory. After context compaction, re-read it in full and compare it with `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

The user asked to stop fixing terminal symptoms one by one and stabilize the architecture: one source of truth for terminal output, no small cross-cutting regressions, and a clear path for future development. The concrete list (user message, translated) plus the two review documents (`tmp/rec145.md`, `tmp/rec145-2.md`) is tracked here.

| # | Task item | Acceptance criterion | State | Evidence |
|---|---|---|---|---|
| 1 | Tab "×" must run the same running-tab confirmation as Cmd-W/context menu | Pressing × on a tab with a running job/SSH always opens the guarded close dialog | done (source) | X, Cmd-W, context menu and dialog now share `request_close_tab` keyed by `TabId`; X stops mouse-down so a background tab is not rehydrated before the guard. See `workspace.rs` |
| 2 | Memory/cache must be bounded, no >1 GiB retained cache | Documented hard caps; pressure path trims; diagnostics expose the numbers | done (source + short measurement) | Caps: 12 M grid cells, 128 MiB block output, 32 MiB page cache, 8 k row memo, 896 MiB pressure threshold. The isolated harness run (800 lines + a 180-column line) peaked at 244 MiB RSS; no long soak was run |
| 3 | Scroll-to-bottom button broken after memory work | Clicking bottom/auto-follow lands exactly on the tail even when the last 24-line chunk is unmeasured | done (source) | Replaced `scroll_to_reveal_item(item_count-1)` with `ListState::scroll_to_end`; append while tail-following re-anchors to the exact tail. See `pane.rs::{apply_timeline_item_count_delta, render_timeline}` |
| 4 | Duplicate rows in a running block (`brew upgrade`, ~10 lines/s after returning to the window) | Each row scrolled off is stored exactly once; redraws/scroll regions/saturated ring do not duplicate | done (source) | Root cause removed: `alacritty_terminal` now reports the exact rows leaving the primary screen; the line-feed/history-size guess is gone. New patch + `advance_observing_scroll` rewrite |
| 5 | Duplicate names/recommendations in hints (`brew upgradebrewupgrade`) | Canonical dedup across sources; no glued command rendered | done (source) | `PickerItem::dedupe_key` collapses Nexus UUID / shell-history line / completion for the same normalized command; fallback ghost rejects `command_reintroduces_draft`; glue detector applied to fallback suggestions |
| 6 | Rare "lost space" in `python rich` output | Fallback/DOM rows use authoritative per-cell widths; one bad glyph cannot shift the rest of the row | done (source) | `terminal_grid_fragments_for_run` uses `styled_run_grapheme_spans`; `styled_line_slice` consumes cell_widths per cell group instead of per grapheme |
| 7 | Only ~50 lines visible for a running command; "N retained lines not materialized" | Running block renders store rows + live tail; no false "not materialized" notice | done (source + visual) | `TimelineOutputStorage::running_live` combines paged store rows with the live tail; the writer publishes chunk layout incrementally. The visual harness then caught a second case: a block cached while running kept its live in-memory tail after completion, so a completed durable block showed "N retained output lines are not materialized". Completion now swaps the storage when the block preview Arc changes. Verified on the real window (`/tmp/nexus-visual-145i`) |
| 8 | Background tab switch can freeze the previous TUI/log snapshot | Activation forces a snapshot + frame refresh + model invalidation + tail re-anchor | done (source) | `set_tab_active(true)` requests a snapshot, forces a Lifecycle wakeup at the authoritative revision, bumps `pane_outputs_epoch` and re-anchors the tail when it was following. `focus_prompt` now routes through the same path. See `pane.rs::set_tab_active` |
| 9 | Soft wrap/reflow is wrong on window resize | Visible/durable rows reflow to the new width; running block carry-over already works | done (source) | Completed blocks whose captured `output_terminal_columns` differs from the live layout now render from joined `wrapped` units re-wrapped at the layout width: direct scene (`terminal_scene_source_with_reflow`), DOM fallback and display chunk all share `reflow_output_chunk_rows`. Durable rows are reflowed on read, so SQLite chunks and their offsets are never rewritten. A unit spanning a 24-row chunk boundary keeps a hard break. See `pane.rs` |
| 10 | Narrow tab titles must truncate/centre instead of sliding right | Title has a real shrinkable box; ellipsis; close button overlays correctly | done (source) | Title wrapper `flex_1().min_w_0().overflow_hidden().text_ellipsis()`, adaptive gutters; Settings title too. See `workspace.rs` tab render |
| 11 | AI-agent visual test harness (launch, click, screenshots, measurements) | Repeatable script + machine-readable geometry + screenshot, isolated HOME | done (source + real captures; pointer clicks deliberately out of scope) | `scripts/visual-test.sh` + `scripts/visual_test.py`: isolated HOME/XDG, app-side command driver, permission-free self-capture through GPUI's offscreen `render_to_image` (`visual-test-capture` feature), in-app programmatic resize, CoreGraphics window lookup, RSS samples and a JSON manifest. Real PNGs and resize screenshots were produced (`/tmp/nexus-visual-145i`, `-145j`) without granting Screen Recording to the terminal. Synthetic pointer clicks were prototyped and removed: GPUI judges click eligibility from the hit test of the previous frame, and move/down/up sequences stayed timing-sensitive, so the harness does not ship a flaky "click" primitive; interactions are real commands plus real window resizes |
| 12 | Evaluate `libghostty-vt 1.0` and line-based rendering (`tmp/rec145-2.md`) | Verified assessment; implement now if low-risk, else ADR/plan for next iteration | assessment done | Verified: `libghostty-vt` 1.0.0 released 2026-11-06, 1.0.2 on 2026-11-24, semver + ABI-checked C ABI, Zig 0.17, separate `vt-X.Y.Z` tags. Migration replaces `TerminalSurfaceHandle` (3.7 k lines) and is 2–3 weeks; deferred to next iteration. Line-based rendering started now where it fits (fixed tail scroll, per-cell widths) but full custom `Element` canvas is a larger stage |

## 2. Initial repository state

- Branch and commit at start: `main` @ `7e50f1a` (iteration 144).
- Uncommitted changes at start: `?? .intent-data/sources/` (untracked user data; not touched).
- Pinned toolchain 1.99.1. Every cargo invocation must go through `scripts/cargo-nexus.sh`; it materializes the patched `gpui-base 0.7.3` and now the patched `alacritty_terminal 0.25.1`.
- Review documents: `tmp/rec145.md` (senior review: 4 truths, patch alacritty, uniform rows, tab/hints/rich/narrow tabs) and `tmp/rec145-2.md` (libghostty-vt + line-based render). Both are gitignored source material, not requirements by themselves.

## 3. Code map

| File / module | Responsibility | What changed / what to change |
|---|---|---|
| `scripts/patch-alacritty-line-scroll.py` | new anchored patch | Adds `Term::set_scroll_capture`, `take_scrolled_rows`; records rows before `Grid::scroll_up` at primary line 0 |
| `scripts/prepare-alacritty-line-scroll-patch.sh` | new | Copies exact registry source to `target/nexus-third-party`, applies patch once, keyed by source+patcher stamps |
| `scripts/cargo-nexus.sh` | wrapper | Adds `alacritty_terminal` path patch unconditionally, includes its stamp in fingerprint |
| `crates/nexus-session/src/terminal_surface.rs` | authoritative grid + capture | `advance_observing_scroll` now feeds the whole chunk and drains the emulator's exact scroll batch; removed per-`\n` guessing and `catch_up`; `styled_line_from_row` shared by live and stored rows |
| `crates/nexus-output-store/src/lib.rs` | durable output | `publish_chunk_layout` adds committed chunks to the resident directory so a running block can page rows before completion |
| `crates/nexus-ui/src/pane.rs` | timeline / render / composer | exact tail scroll; running paged storage (in progress); picker dedupe key; ghost duplicate guard; authoritative run widths; width-aware slice |
| `crates/nexus-ui/src/workspace.rs` | tabs | TabId-keyed guarded close, X mouse-down isolation, shrinkable centred/ellipsised tab title, Settings title |
| `crates/nexus-picker/src/lib.rs` | picker state | `PickerItem::dedupe_key` + cross-source dedupe in replace/append |

## 4. Hypotheses and checks

| # | Hypothesis | Check | Result | Conclusion |
|---|---|---|---|---|
| H1 | Duplicates come from guessing scrolls with `history_size()`/line feeds | Read `advance_observing_scroll` and the `brew` redraw shape; existing tests only cover append-only output | confirmed | Patch the emulator to report the exact rows; stop guessing |
| H2 | A running block only uses the live frame, never the store | `live_surface_output`/`refresh_virtual_block_output` | confirmed | Build running paged storage; publish chunk layout incrementally |
| H3 | Bottom scroll uses a measured-height reveal on an unmeasured tail | `pane.rs` pending tail block + GPUI `scroll_to_reveal_item` | confirmed | Use `scroll_to_end`; re-anchor after append while tail-following |
| H4 | Ghost duplication is a stale/fallback suffix computed from a different buffer, plus glued history rows | `resolved_suggestion`, `inline_suggestion_is_safe`, fallback chain | confirmed | Guard fallback, canonical picker dedupe, keep suffix-only painting |
| H5 | `rich` space shifts because the DOM path recomputes widths instead of using `cell_widths` | `terminal_grid_fragments`, `styled_line_slice` | confirmed | Use `styled_run_grapheme_spans`; consume widths per cell group |
| H6 | libghostty-vt 1.0 is real and stable enough to consider | GitHub tags/docs (2026-12-06) | confirmed | Real and semver/ABI-managed, but migration is a separate 2–3 week project; defer with ADR |

## 5. Work plan

- [x] Step 1 — exact alacritty scroll-observation patch + build wrapper integration
- [x] Step 2 — session capture uses the exact batch; remove scroll guessing
- [x] Step 3 — tab "×"/Cmd-W/menu share one `TabId`-keyed guarded close; narrow/centred/ellipsised tab titles
- [x] Step 4 — canonical picker dedupe and fallback ghost duplication guard
- [x] Step 5 — authoritative per-cell width layout for fallback/DOM rows
- [x] Step 6 — running block combines store pages + live tail; incremental layout publishing in the store
- [x] Step 7 — tab activation refresh (snapshot + frame + model + tail)
- [x] Step 8 — resize reflow: completed captured rows join wrap chains and re-wrap at the live layout width, including durable (store-backed) rows, without rewriting chunks
- [~] Step 9 — bounded-memory proof: short isolated run measured (~301 MiB peak); no long soak yet
- [x] Step 10 — visual test harness (`scripts/visual-test.sh`, `scripts/visual_test.py`): isolated HOME, in-app command driver, permission-free self-capture, in-app resize, geometry/RSS manifest
- [x] Step 11 — tests for the new regressions (exact capture with `\r` and `CSI S`, picker dedupe, ghost guard, slice widths, chunk reflow)
- [x] Step 12 — run gates: workspace tests, clippy, fmt and static validation pass; isolated live harness ran with resize (see verification log)
- [x] Step 13 — ADR 0036 (scroll truth + running paging + render-time reflow), ADR 0037 (libghostty-vt decision), ADR 0038 (permission-free harness), CHANGELOG, iteration report

Markers: `[ ]` not started · `[~]` partial (state what remains) · `[x]` done

## 6. Decisions, risks, must-not-break

- Decision: patch `alacritty_terminal` 0.25.1 rather than migrate to `libghostty-vt` now. The patch is 3 anchored edits plus one API; migrating the 3.7 k-line surface and all Windows/SSH tests is a separate 2–3 week project and would destabilize this iteration.
- Decision: `libghostty-vt` is the strategic next step, not a rewrite of the UI. It owns parsing/state/scrollback/dirty tracking; keep `nexus-ui`, `TextareaState`, SSH, Windows and the store. Record as ADR and a spike in iteration 146.
- Decision: line-based rendering is adopted incrementally. The tail is now pinned exactly; cell layout uses authoritative per-cell spans. A full single `Element` canvas is the next stage, not a same-iteration rewrite of the 32 k-line pane.
- Decision: running blocks read from the durable store while still running. The store's chunk directory is published by the writer per 256-line chunk; the UI treats the live grid tail as the resident preview.
- Risk: patching a third-party crate increases build surface. Mitigation: anchored patcher fails loudly, source stamp includes patcher checksum, patch is host-neutral.
- Risk: running paged storage changes delta-merge accounting. Keep the delta compared against the resident tail; merge ranges are only paint metrics.
- Risk: `PickerItem::dedupe_key` deliberately collapses same-command rows from different sources. Source badges remain on the first row; files/navigation return `None` and stay distinct.
- Must not break: completing a block still freezes from the authoritative grid; alt-screen/TUI completion; SSH/Windows paths; restore of older archives; `open-sessions.json` compatibility.

## 7. Open questions

- Question: should the memory pressure threshold drop from 896 MiB to e.g. 768 MiB? → cautious: keep 896 MiB until an isolated measurement shows the real steady state; add diagnostics/plan instead of guessing.
- Question: should durable completed blocks be reflowed eagerly in SQLite or lazily on read? → cautious: implement on-read logical reflow first (no migration, no rewrite of stored chunks), then measure.
- Question: how far to take the visual harness in this iteration? → resolved: permission-free app self-capture, commands through the real submit path and real window resizes; synthetic pointer clicks were prototyped and removed because GPUI derives click eligibility from the previous frame's hit test and the sequence stayed timing-sensitive.
- Question: does the user want the X to prompt also for connected SSH tabs? Current explicit policy closes connected SSH without a prompt (`close_other_tabs` comment). The shared close path preserves that for single-tab close, but the bulk policy is intentionally SSH-exempt.

## 8. Verification log

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-06 | `scripts/prepare-alacritty-line-scroll-patch.sh` | passed | Patch applied to the private staged source |
| 2026-12-06 | `scripts/cargo-nexus.sh check -p nexus-session` | passed | Patched alacritty compiled; one unused `Point` import fixed afterwards |
| 2026-12-06 | `scripts/cargo-nexus.sh test -p nexus-session live_capture_writes_every_scrolled_row` | passed | 1 test, exact-batch capture path |
| 2026-12-06 | `scripts/cargo-nexus.sh check -p nexus-ui` | passed | Before the running-paged/storage edits |
| 2026-12-06 | `scripts/cargo-nexus.sh check -p nexus-output-store -p nexus-picker -p nexus-ui` | passed | After running-paged wiring and picker brace fix |
| 2026-12-06 | `scripts/cargo-nexus.sh check -p nexus-ui` | passed | After tab-activation refresh |
| 2026-12-06 | `cargo fmt --all -- --check` | passed | After formatting the new tests |
| 2026-12-06 | `scripts/cargo-nexus.sh test --workspace` | passed | 61 suites, exit 0 |
| 2026-12-06 | `scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` | passed | Exit 0; direct clippy needed the alacritty patch in `.cargo/config.toml` |
| 2026-12-06 | `python3 scripts/static-validate.py` | passed | 83 993 files |
| 2026-12-06 | `scripts/visual-test.sh` isolated live run | passed | App-rendered PNGs (no Screen Recording permission), 960×601 window, peak RSS 244–300 MiB over the run; caught the completed-durable materialization bug |
| 2026-12-07 | `scripts/visual-test.sh --resize 700x820` | passed | Window narrowed to 700×820; the 300-column line reflowed and `seq 1 30` stayed materialized (`/tmp/nexus-visual-145j`) |
| 2026-12-07 | `scripts/cargo-nexus.sh clippy -p nexus-app --all-targets --features visual-test-capture -- -D warnings` | passed | Feature-gated capture/resize code, exit 0 |
| 2026-12-07 | `cargo fmt --all -- --check` | passed | Final formatting check |
| 2026-12-07 | `scripts/cargo-nexus.sh test --workspace` | passed | 61 suites, exit 0 |
| 2026-12-07 | `python3 scripts/static-validate.py` | passed | 95 590 files, workspace manifest `c383fdf51cf1` |
| 2026-12-07 | `scripts/visual-test.sh --out /tmp/nexus-visual-145-final --resize 700x820` | passed | Final clean build; app-captured PNGs, resize reflow, peak RSS ~301 MiB |

## 9. Step log

- 2026-12-06 — Recon: read `rec145.md`, iteration 143/144 ADRs/reports, code map. Confirmed four-truth problem and the 24-line chunk scroll model.
- 2026-12-06 — Implemented the exact scroll-observation patch for `alacritty_terminal`, integrated it into `scripts/cargo-nexus.sh`, rewrote `advance_observing_scroll`.
- 2026-12-06 — Tab close unified on `TabId`; X no longer activates a background tab first; narrow tab titles shrink and ellipsise.
- 2026-12-06 — Picker cross-source dedupe and ghost fallback duplicate rejection; authoritative widths for DOM fallback and sliced rows.
- 2026-12-06 — Store publishes committed chunk layouts; UI running-paged storage added; wired into run-block construction, refresh and delta fallback.
- 2026-12-06 — Tab activation refresh: `set_tab_active(true)` requests a snapshot, forces a Lifecycle frame, bumps the output epoch and re-anchors the tail; `focus_prompt` shares the path.
- 2026-12-06 — Resize reflow: `reflow_output_chunk_rows` joins `wrapped` rows per visible chunk and re-wraps at the live layout width; the direct terminal scene, DOM fallback and display chunk all use it, so completed durable blocks reflow without rewriting SQLite chunks. Running capture rows keep their physical grid.
- 2026-12-06 — Regression tests added: `\r` progress settles to one row, `CSI 5 S` captures exactly six top rows, cross-source picker dedupe, glued-draft ghost rejection, captured-width reflow, and the existing per-cell slice/width tests still pass.
- 2026-12-06 — Added `scripts/visual-test.sh` + `scripts/visual_test.py`: isolated HOME, scripted PTY input, CoreGraphics window lookup, screenshots, RSS sampling and a JSON manifest.
- 2026-12-07 — Replaced system `screencapture` with permission-free app self-capture: GPUI `render_to_image` behind `nexus-app/visual-test-capture`, written as PNG frames; the app also runs the scripted commands and resizes itself, because a GUI process does not read stdin. The harness then found and we fixed the completed-durable materialization bug (cached running tail survived completion).
- 2026-12-06 — Fixed direct `cargo clippy`: `.cargo/config.toml` now patches `alacritty_terminal` too, so the clippy shim does not silently resolve the registry source.
- 2026-12-06 — Verified libghostty-vt 1.0/1.0.2 release and ABI policy from upstream; decided to defer migration and record an ADR/spike for iteration 146.
- 2026-12-06 — Wrote this working document to survive context compaction.
- 2026-12-07 — Prototyped synthetic pointer clicks in the harness (`MouseMove`/`Down`/`Up` through `Window::dispatch_event`). Hover worked, activation was timing-dependent because GPUI consults the previous frame's hit test; the primitive was removed rather than shipped flaky, and the harness documented commands + real resizes as its interaction model.
- 2026-12-07 — Final gates: fmt, workspace clippy, feature clippy, 61 test suites and static validation passed. Final isolated visual run (700×820) captured the real window and reflowed a 300-column line.
- 2026-12-07 — Wrote `docs/iteration_reports/nexus-terminal-iteration-145-report.md` (PARTIAL: pointer clicks, long soak and live Windows/SSH remain) and passed `check_report.py`.
