# Iteration 181 report: Git Review context menu opens at the mouse press position

**Project:** Nexus Terminal · **Date:** 2026-12-25 · **Working document:** `docs/working/nexus-terminal-iteration-181-working.md`

## Status

**PARTIAL**

The requested fix, the 0.1.181 version bump and the full gate are done: `./scripts/check.sh` passed with exit 0 under the pinned Rust 1.99.1 toolchain (static validation, i18n, fmt, check, clippy `-D warnings`, workspace tests: 1134 passed, 0 failed). A live GUI visual check of the right-click menu in a running window was not done.

## What was done

1. **Menu anchors to the Git Review overlay's own bounds — implemented (unit-tested; live UI not visually verified).**
   `PaneView` gains `git_review_overlay_bounds: Rc<Cell<Option<Bounds<Pixels>>>>`, captured every frame by a prepaint canvas inside `#git-review-overlay` and cleared in `close_git_review`. `render_git_review_context_menu` now subtracts these bounds from the window-space mouse-down anchor instead of using timeline-only `content_bounds`, which is not painted while Git Review is open (including a restored Git Review pane from iteration 180) and was stale after resize/split. The window viewport size is used only as a fallback for the frame before first paint. Evidence: `crates/nexus-ui/src/pane.rs`; ADR-0108.

2. **Edge flipping and clamping extracted to a pure helper — implemented (unit-tested).**
   `context_menu_origin(anchor, container, menu_width, menu_height, margin)` converts the window-space click to container-local pixels, prefers right/below with `margin`, flips left/above when it would overflow, and clamps both axes inside the container with `margin` (a menu larger than the container stays at the margin). It uses the existing `clamp_pixels` / `pixels_max` helpers and is shared by the Git Review menu. Evidence: `crates/nexus-ui/src/pane.rs`; new test `context_menu_origin_tracks_the_click_and_clamps_inside_the_overlay` passed.

3. **Product version bumped to 0.1.181 — done and gate-verified (per user request).** `[workspace.package].version` in `Cargo.toml` and all 40 workspace package entries in `Cargo.lock` changed from `0.1.159` to `0.1.181`. Crates inherit the workspace version (`version.workspace = true`), so no crate manifest needed an edit. `validate-current.py` passed and the build reported `nexus-app v0.1.181` in `./scripts/check.sh`. Evidence: `Cargo.toml`, `Cargo.lock`; ADR-0068.

4. **Iteration documents and checks — working document, ADR-0108, CHANGELOG entry and this report are written.** Report checked by `check_report.py`; gate result and toolchain details are recorded in Verification and Commands.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ui/src/pane.rs` | modified | `git_review_overlay_bounds` field/init/clear + prepaint canvas in `#git-review-overlay`; pure `context_menu_origin` helper; menu placement uses overlay bounds; unit test |
| `docs/adr/0108-git-review-context-menu-anchors-to-overlay-bounds.md` | new | architecture decision for overlay-anchored menu placement |
| `Cargo.toml` | modified | workspace product version `0.1.159` → `0.1.181` |
| `Cargo.lock` | modified | 40 workspace package versions `0.1.159` → `0.1.181` |
| `CHANGELOG.md` | modified | Iteration 181 section and version bump note |
| `docs/working/nexus-terminal-iteration-181-working.md` | new | iteration memory and verification log |
| `docs/iteration_reports/nexus-terminal-iteration-181-report.md` | new | this report |

## Key decisions

- Use the overlay root's own prepaint bounds as the coordinate authority, because the menu is its child — ADR-0108.
- Keep one pure `context_menu_origin` helper for anchored placement/flip/clamp; the block menu was left unchanged since it runs in the timeline where `content_bounds` is painted every frame.
- Use the pinned project toolchain (Rust 1.99.1 from `rust-toolchain.toml`) by prepending the directory of `rustup which cargo` to `PATH`; this shell otherwise resolved Homebrew cargo 1.100.1 first, which did not match the warm check cache.
- Bump the single workspace product version to `0.1.181` and all `Cargo.lock` workspace entries together; crates inherit it per ADR-0068.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `PATH="$(dirname "$(rustup which cargo)"):$PATH" ./scripts/cargo-nexus.sh test -p nexus-ui --lib -- context_menu_origin` | passed | 1 test, 0 failed; first run failed due to a wrong expected X in the split-pane test assertion (test bug), fixed and reran |
| `PATH="$(dirname "$(rustup which cargo)"):$PATH" ./scripts/check.sh` | passed | exit 0: static validation (98011 files), i18n (984 ids), current validation, completion/intent checks, fmt check, check/clippy `--all-features`, workspace tests 1134 passed / 0 failed; `CHECK_EXIT=0` in `/tmp/iter181-check.log` |
| `python3 /Users/user/Dev/skills_collection1/iterative-development/scripts/check_report.py docs/iteration_reports/nexus-terminal-iteration-181-report.md` | passed | `OK: report is complete, no contradictions found.` |
| Visual / manual right-click check in a running window | not run | running app/processes were not touched |

**Pre-existing errors** (existed before the iteration): none observed; the focused unit test and `./scripts/check.sh` in the table succeeded.

**Fixed errors and their regression tests**:
- New helper test initially expected `(406, 206)` for a click at local `(400, 200)`, but `406 + 190` overflows the 600 px container minus the 6 px margin and correctly flips left. Test anchor changed to local `(380, 180)` and expected `(386, 186)`; test passes.
- A typo `size(600.0, 400.0)` in that test failed compilation; corrected to `size(px(600.0), px(400.0))`.

## Commands

```bash
# checks (pinned Rust 1.99.1 must be first on PATH)
export PATH="$(dirname "$(rustup which cargo)"):$PATH"
./scripts/cargo-nexus.sh fmt --all
./scripts/cargo-nexus.sh test -p nexus-ui --lib -- context_menu_origin
./scripts/check.sh
python3 /Users/user/Dev/skills_collection1/iterative-development/scripts/check_report.py \
  docs/iteration_reports/nexus-terminal-iteration-181-report.md

# run
just run
```

**Manual verification:**
1. Open Git Review in a normal pane and right-click inside the diff: the Copy / Select all menu must open just below/right of the press point.
2. Right-click near the right and bottom edge of the pane/window: the menu must flip left/above and stay inside the pane with a visible margin.
3. Split the tab, open Git Review in the right pane, and right-click: the menu must still open at the pointer, not offset by the pane's window origin.
4. Restart the app with Git Review open (restored review pane), then right-click: the menu must open at the pointer in the first session.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Live GUI right-click check | Running app/processes were not touched; no visual harness run this iteration | Manual steps above; focused unit test passed in `docs/working/nexus-terminal-iteration-181-working.md` |
| Block context menu refactor | Not needed: it runs in the timeline where `content_bounds` is painted every frame | `crates/nexus-ui/src/pane.rs`; ADR-0108 |

## Notes for the next iteration

- If the block context menu is ever shown outside the timeline, switch it to `context_menu_origin` with its parent's own prepaint bounds.
- Consider a small shared menu-placement component if a third context menu is added.
- Keep using the pinned Rust 1.99.1 toolchain (prepend `rustup which cargo`'s directory) so checks reuse the warm `target` cache.
- Future iterations should bump `[workspace.package].version` to `0.1.<iteration>` in `Cargo.toml` and refresh workspace entries in `Cargo.lock` (the version bump in this iteration was requested explicitly); ADR-0068.
