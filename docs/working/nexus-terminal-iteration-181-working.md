# Working document: iteration 181 — Git Review context menu anchored to the click

> Document status: done (gate passed; live visual check not run)
> Started: 2026-12-25 · Last updated: 2026-12-25
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

User request (translated from Russian): in the Git Review panel, right-clicking to open the copy
menu shows the menu away from the pointer press position. The menu must open at the mouse press
position, with correct clamping so it never extends past the screen edge. Solve it cleanly and
architecturally; this is a small iteration.

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | Git Review right-click menu appears at the pointer press position | Menu is placed next to the click position converted from window space to the Git Review overlay's local space; a unit test covers in-pane and split-pane origins | done (unit-tested; live UI not visually verified) | `crates/nexus-ui/src/pane.rs` |
| 2 | The menu never extends past the screen/pane edge | Right/below placement flips left/above when it would overflow and is clamped inside the overlay bounds with a margin; tests cover right/bottom edges and an undersized container | done (unit-tested; live UI not visually verified) | `crates/nexus-ui/src/pane.rs` |
| 3 | Iteration documents and checks | Working document, ADR-0108, CHANGELOG entry, report checked by `check_report.py`; `./scripts/check.sh` passes or the exact result is recorded | done (gate exit 0) | this document, report |
| 4 | Bump product version to 0.1.181 (user request) | `Cargo.toml` workspace version and `Cargo.lock` workspace entries read `0.1.181`; `validate-current.py` passes | done (gate exit 0) | `Cargo.toml`, `Cargo.lock` |

## 2. Initial repository state

- Branch `main` at `86d255d` ("feat: restore tab status, Git Review, tab history (iteration 180)"),
  clean working tree.
- Version in `Cargo.toml` was `0.1.159`; at the user's request this iteration bumps the workspace
  product version to `0.1.181` in `Cargo.toml` and all 40 workspace entries in `Cargo.lock`
  (ADR-0068: one product version, `0.1.<iteration>`).
- Git Review is a full-pane overlay (`#git-review-overlay`, absolute inset 0) inside `PaneView`.
  Its right-click menu is a child of that overlay.

## 3. Recon findings

- `PaneView::render_git_review_context_menu` (`crates/nexus-ui/src/pane.rs`) positions the menu
  using `self.content_bounds`, which is captured by a canvas inside `render_timeline`.
- `render()` deliberately does not build the timeline tree while Git Review is open
  (`review_surface_open`), so `content_bounds` can be `None` (restored Git Review pane, iteration
  180) or stale after a resize/split while the review is open. The fallback bounds are `(0, 0)`
  with size `360×480`, which places/clamps the menu away from the click.
- The overlay already captures `git_review_body_bounds` for selection hit-testing, but the menu is a
  child of the overlay root, not of the body, so the correct local-space reference is the overlay's
  own bounds.
- The clamping/flip algorithm exists in two places (`render_git_review_context_menu` and
  `render_block_menu_overlay`); the Git Review copy can use one pure helper with unit tests.

## 4. Plan

1. Add `git_review_overlay_bounds: Rc<Cell<Option<Bounds<Pixels>>>>` to `PaneView`; capture it from
   a prepaint canvas inside `#git-review-overlay`; clear it with the other review bounds on close.
2. Extract the anchored-menu placement into a pure helper
   `context_menu_origin(anchor, container, menu_size, margin) -> Point<Pixels>`:
   - convert the window-space pointer anchor to the container's local space;
   - prefer below/right with margin, flip above/left on overflow;
   - clamp both axes inside the container with the margin (minimum margin if the menu is larger).
3. Use the helper and the overlay bounds in `render_git_review_context_menu`; fall back to the
   window viewport size while the overlay has not painted yet.
4. Add unit tests for the helper (normal click, right/bottom edge flip, split-pane origin, tiny
   container) and a source-level assertion if the repo's validators support one.
5. Run targeted `nexus-ui` tests, then `./scripts/check.sh`, and record results here.

## 5. Verification log

Toolchain note: this shell puts `/opt/homebrew/bin` before any rustup shim, so plain
`scripts/cargo-nexus.sh` resolved Homebrew cargo 1.100.1 instead of the pinned
`rust-toolchain.toml` 1.99.1. All checks below prepend
`$(dirname "$(rustup which cargo)")` to `PATH` (the same way the warm check was run) so cargo and
rustc are 1.99.1. The earlier plain invocation was stopped and its partial artifacts are separate
by profile/fingerprint; it did not change source files.

| Command | Result |
|---|---|
| `PATH="$(dirname "$(rustup which cargo)"):$PATH" ./scripts/cargo-nexus.sh test -p nexus-ui --lib -- context_menu_origin` | passed after test fix: 1 passed, 0 failed |
| `PATH="$(dirname "$(rustup which cargo)"):$PATH" ./scripts/check.sh` | passed, exit 0: static validation, i18n, current validation, completion/intent checks, fmt, check/clippy all-features, workspace tests 1134 passed / 0 failed (log `/tmp/iter181-check.log`) |
| `check_report.py docs/iteration_reports/nexus-terminal-iteration-181-report.md` | passed (`OK: report is complete, no contradictions found.`) |

## 6. Outcome notes

- `PaneView` now has `git_review_overlay_bounds: Rc<Cell<Option<Bounds<Pixels>>>>`, captured by a
  prepaint canvas inside `#git-review-overlay` and cleared in `close_git_review`.
- `context_menu_origin(anchor, container, menu_width, menu_height, margin)` is a pure helper next
  to `clamp_pixels`; it converts window-space anchor to container-local coordinates, flips
  left/above on overflow, and clamps within the container margin.
- `render_git_review_context_menu` uses the overlay bounds (window viewport only as the
  before-first-paint fallback) and the helper. New test
  `context_menu_origin_tracks_the_click_and_clamps_inside_the_overlay` covers normal click,
  right/bottom edge flip, top-left clamp, split-pane origin and tiny container.
- ADR-0108 and the Iteration 181 CHANGELOG entry were added. Block context menu was left as is
  (it runs in the timeline where `content_bounds` is painted every frame).
- Product version bumped to `0.1.181` per user request: one line in `Cargo.toml` plus 40 workspace
  package versions in `Cargo.lock`.
