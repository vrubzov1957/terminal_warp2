# Iteration 147 report: split panes, command palette, animated chrome and mascot off

**Project:** Nexus Terminal · **Date:** 2026-12-07 · **Working document:** `docs/working/nexus-terminal-iteration-147-working.md`
**ADR:** `docs/adr/0040-split-panes-command-palette-and-motion.md`

## Status

**PARTIAL**

The UI shell requested for this iteration is working on the real window: tabs own a recursive split
tree, `Cmd+P` opens a searchable command palette, quick open moved to `Cmd+O`, the avatar menu is
gone, inactive panes dim, split/maximize/close/duplicate/focus work, and the mascot is compiled
out of the default build. The remaining gaps are deliberate scope cuts: splits are local-tab-only,
tab close is still instant (no closing-tab overlay), and the terminal still reflows through
`alacritty_terminal` PTY geometry rather than a line-based `TerminalCanvas`. No output-engine,
SSH, Windows or store migration was attempted.

## What was done

1. **Split tree — done for local tabs.** `crates/nexus-ui/src/split_tree.rs` defines
   `SplitNode::{Leaf, Axis}`, `SplitTree` (focused pane, id allocation, split/remove/focus/resize)
   and invariant tests. `Tab` now owns `group: SplitTree` + `maximized`; `Tab::active_pane()` is
   the compatibility accessor for tab-level reads. Tab aggregates walk every leaf for the close
   guard, running-job check, termination, draft signature and persistence.
2. **Split rendering and chrome — done.** `workspace.rs::render_tab_group` renders the tree with
   per-axis flex weights, a 3 px divider with a drag payload, a pane card (`rounded_lg`, 1 px
   border) and a compact header (`>_ title cwd` + split right/down, duplicate, maximize, close).
   A single-leaf tab keeps the original chromeless terminal so the common case is unchanged.
3. **Focus model — done.** Clicking a pane focuses it; `Ctrl+Cmd+Arrow` steps focus; the focused
   leaf gets `1.0` opacity and a brighter border, inactive leaves `0.58`. Focus changes animate on
   a 120 ms spring. `sync_tab_activity` marks only the focused leaf active for notification and
   title semantics.
4. **Command palette — done.** `CommandSpec`/`COMMANDS` in `actions.rs` is shared by the palette
   and `dispatch_named_action`. `render_command_palette` wraps `gpui-component::command` in a
   centered overlay (540 px, matte surface, border, shadow, fade-in). `Cmd+P` opens it, `Cmd+O`
   opens the existing quick open, `Cmd+,` still opens Settings as a tab. The removed avatar's
   Settings / Keyboard Shortcuts / Back to Terminal entries are commands.
5. **Chrome cleanup — done.** The `N` circle and `render_menu` were removed; the top-right slot is
   a compact `⌘` palette trigger. Header fixed-width math was adjusted. The Settings keyboard
   shortcuts page lists the new chords.
6. **Mascot feature flag — done.** `nexus-ui` has `mascot = ["dep:nexus-mascot"]`; `nexus-app`
   forwards it. Imports, fields, clock tasks, settings rows and the header slot are gated;
   `MascotConfig::default().enabled = false`. `cargo tree -p nexus-ui` contains no `nexus-mascot`
   by default and `--features mascot` compiles/tests clean.
7. **Motion and PTY policy — done.** `motion.rs` provides retargetable `SpringValue`s. The split
   spring is overdamped (`k=300, c=38`) so the two children meet monotonically; the previous
   `c=34` (ratio ≈0.95) overshot and produced the two visible twitches at the end of the open
   animation. A unit test asserts no direction reversal. PTY geometry is coalesced to 40 ms for
   ordinary resizes and deferred entirely while a split spring is active; exactly one resize is
   flushed 260 ms after the split begins. Closing a pane removes it from the tree, terminates the
   session and fades a positioned overlay for ~170 ms.
8. **Persistence — done.** Topology schema v3 adds `panes`, `split` and `focused_pane` to
   `PersistedTabState`. A split local tab restores every leaf with its own cwd/archive snapshot;
   v2 archives restore as a single leaf. Restore depth is bounded to 16; invalid trees fall back
   to the tab-level pane state. A `PersistedSplitNode` round-trip test was added.
9. **Visual harness — done.** `--action open-command-palette`, `split-right`, `split-down`,
   `close-pane`, `maximize-pane`, `focus-pane-left/right/up/down` dispatch the same actions. Real
   window runs produced palette, 3-pane, maximized and closed screenshots.

## Key decisions

1. **A recursive `SplitTree`, not a flat pane vector.** Axes carry stable flexes; animation is
   presentation state in `motion.rs`. This is the Zed-proven shape and keeps split/remove/resize
   testable without an entity context.
2. **`Tab::active_pane()` is the compatibility seam.** Tab-level title/cwd/draft/guard reads use the
   focused leaf; aggregates walk all leaves. This avoided a risky all-at-once rewrite of 48 call
   sites while keeping split semantics correct.
3. **Local tabs only in 147.** SSH/project tabs have tab-level connection metadata and restore
   semantics; splitting them needs per-leaf metadata. The action returns a clear message instead
   of creating a pane that cannot reconnect or persist.
4. **One command registry.** `CommandSpec` is used by both the palette and
   `dispatch_named_action`, so the visual harness cannot drift from the product palette.
5. **Overdamped split spring.** `k=300, c=38` approaches 50/50 monotonically. The earlier `c=34`
   was slightly under-damped and produced the visible end-of-animation twitch reported during
   review.
6. **PTY geometry is deferred during split springs.** The rectangle animates every frame; the
   shell gets one exact resize after the spring settles. Ordinary window resizes are coalesced to
   40 ms with a trailing apply.
7. **Mascot is a default-off Cargo feature.** The default dependency graph has no
   `nexus-mascot`; `--features mascot` still compiles and renders when enabled in config.
8. **Schema v3 is additive and bounded.** v2 files restore as a single leaf; tree depth is capped
   at 16 on restore.

## Verification

### Visual runs (real app window, isolated HOME)

| Output | What it proves |
|---|---|
| `/tmp/nexus-visual-147-palette/palette.png` | `Cmd+P` palette: search field, grouped rows, real shortcut glyphs, selection |
| `/tmp/nexus-visual-147-splits/splits.png` | Split right + split down: 3 independent panes, focused leaf bright, others dim, per-pane header |
| `/tmp/nexus-visual-147-max2/max.png` | Maximize fills the tab; only the focused leaf is visible |
| `/tmp/nexus-visual-147-close3/closed.png` | Close pane leaves the correct sibling layout and focuses a neighbour |
| `/tmp/nexus-visual-147-settings/settings.png` | Settings still opens as a tab; no mascot rows in the default build |

### Startup / engine measurements (from the split run log)

| Stage | Value |
|---|---|
| PTY open | 1 ms |
| Session spawn | 2–5 ms total |
| Runtime workers ready | 6–7 ms |
| Bootstrap worker complete | 6–17 ms |
| UI attach overhead | 11–80 ms (first tab with full UI) |
| First terminal snapshot | 17–38 ms |
| Second split pane attach | 17 ms UI elapsed, 6 ms backend |

The split itself creates the new `PaneView` and PTY before the first animation frame; the pane
header shows `>_` immediately while the shell prompt arrives afterwards, matching the reference
behaviour.

### Gates (pinned 1.99.1 via rustup)

| Command | Result |
|---|---|
| `scripts/cargo-nexus.sh fmt --all` | clean |
| `scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` | pass |
| `scripts/cargo-nexus.sh clippy -p nexus-app --all-targets --features visual-test-capture -- -D warnings` | pass |
| `scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features mascot -- -D warnings` | pass |
| `scripts/cargo-nexus.sh test --workspace` | 66 suites, 0 failures |
| `python3 scripts/static-validate.py` | pass |
| `cargo tree -p nexus-ui` / `--features mascot` | 0 / 1 `nexus-mascot` entries |

Toolchain note: the host's `cargo` can resolve to Homebrew 1.100.0 before rustup. That compiler
adds `map_unwrap_or`/`unused_self`/`cast_possible_truncation` lints across untouched crates. The
repository's `rust-toolchain.toml` pins 1.99.1; every gate above was run with
`PATH="$(dirname "$(rustup which cargo)"):$PATH"`, which is also what `scripts/visual-test.sh`
does.

## Commands

```bash
# Pinned 1.99.1 must win over any Homebrew cargo earlier on PATH.
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

scripts/cargo-nexus.sh fmt --all
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh clippy -p nexus-app --all-targets --features visual-test-capture -- -D warnings
scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features mascot -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py
scripts/cargo-nexus.sh tree -p nexus-ui | grep -c nexus-mascot   # 0
scripts/cargo-nexus.sh tree -p nexus-ui --features mascot | grep -c nexus-mascot  # 1

NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh \
  --out /tmp/nexus-visual-147-splits \
  --action split-right --action split-down --screenshot splits=9 --wait 4
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh \
  --out /tmp/nexus-visual-147-palette \
  --action open-command-palette --screenshot palette=6 --wait 4
```

## Not done and limitations

1. **SSH and project tabs cannot split.** Their metadata, reconnect and restore semantics are
   tab-level; `Split` shows “Splits are available for local tabs in this release.” Leaf metadata
   is the next design step.
2. **Tab close does not animate.** New tabs fade in; a closing tab disappears immediately. A
   closing-tab overlay is a follow-up, not a correctness issue.
3. **Per-frame text reflow is not available.** During a split spring the rectangle moves every
   frame, but the shell geometry is deferred to one settled resize. That avoids `zsh`/`p10k`
   thrash on the current PTY engine. Continuous reflow belongs to the line-based
   `TerminalCanvas`/Ghostty path from ADR 0039.
4. **Divider hit target is 3 px.** The painted line is 3 px inside a 6 px gap; a wider invisible
   hitbox is polish.
5. **Topology migration is tested for the split node, not end-to-end with a live multi-process
   restore.** `activate_persisted_tab` creates every leaf and the v2 fallback is covered by code
   review; a deterministic restart test would need a harness action that waits for restore.

## Changed and new files

- `crates/nexus-ui/src/split_tree.rs` (new), `motion.rs` (new)
- `crates/nexus-ui/src/workspace.rs`, `actions.rs`, `lib.rs`, `Cargo.toml`
- `crates/nexus-ui/src/pane.rs` (layout-animation flag, 40 ms coalescing, trailing apply)
- `crates/nexus-activity/src/lib.rs` (schema v3 types/test)
- `crates/nexus-domain/src/config.rs` (`MascotConfig` default off)
- `crates/nexus-app/Cargo.toml` (`mascot` feature forward)
- `crates/nexus-app/src/main.rs` (no code change needed; harness is action-driven)
- `CHANGELOG.md`, `docs/adr/0040-...`, this report, working doc
- Minor clippy fixes in `nexus-history`, `nexus-intelligence`, `nexus-session` so the pinned
  workspace gate stays green.

## Notes for the next iteration

1. **Leaf metadata first, then SSH/project splits.** Move SSH host/project root and reconnect
   state into `SplitNode::Leaf`, then remove the local-only guard and test a reconnect after
   restore.
2. **Add a closing-tab overlay.** Tab add fades; tab close is still instant. A row-height/opacity
   spring (or an overlay of the removed pill) would finish the tab motion.
3. **Widen the divider hit target.** The painted line is 3 px inside a 6 px gap; an invisible
   4–8 px hitbox would make drag-resize forgiving without changing the visual.
4. **Continuous reflow belongs to the output engine.** When the line-based `TerminalCanvas` or the
   Ghostty engine lands, the split model can feed it per-frame bounds instead of deferring the
   PTY resize; do not add a second resize path before that.
5. **End-to-end restore test.** The split node round-trips; a harness action that relaunches with
   the same isolated HOME would prove multi-leaf restore through the real topology writer.

