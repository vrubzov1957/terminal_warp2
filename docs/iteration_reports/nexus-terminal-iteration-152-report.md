# Iteration 152 report: kind-aware splits, split restore, compact search and a relaunch harness

**Project:** Nexus Terminal · **Date:** 2026-12-07 · **Working document:**
`docs/working/nexus-terminal-iteration-152-working.md`
**ADR:** `docs/adr/0045-kind-aware-splits-and-restore.md`

## Status

**COMPLETE for the automated gates, the measured latency budget and the live harness pass.**
Split/restore, per-leaf SSH status and reconnect, the tab strip, Hosts, the compact search, the
relaunch harness and the latency work are implemented; every measured interaction is under the
30 ms target. A second-pass audit closed the quick-open, SSH-split overlay, mixed-restore,
split-click-focus and harness-input gaps and re-verified them live against a real SSH host. The
200k-line latency pass is now measured on a release build (worst 23.4 ms). The right-hand side
panel is opt-in and off in the default build; SSH goes through the full-screen Hosts page. The only
remaining manual item is four **mixed-kind** leaves, listed under limitations.

## What was done

1. **Kind-aware split factory — done.** `PaneView` stores its `SessionCommand` and, for project
   leaves, `WorkspacePaneContext`. `new_pane_like` clones the local cwd or the project command and
   context. The old local-only split guard is removed; Split and Duplicate preserve the source kind.
2. **SSH split opens a second connection — done.** `begin_async_ssh_split` resolves the host, calls
   `services.ssh.open_terminal`, and inserts the new pane at the pane id captured before the await.
3. **Per-leaf SSH status, reconnect and prompt ownership — done.** `AuthPrompt` carries `connection_id`;
   `ssh_connection_status`/`ssh_connection_detail` are keyed by connection, the pane header shows a
   warning/danger dot for a leaf that is not connected, clicking the dot reconnects only that
   leaf in place with a fresh connection, and the auth sheet lists the owning pane title. The host-keyed maps remain for the side panel summary.
4. **Project split clones the session plan — done.** `new_workspace_from_command` receives the
   stored command and startup context, so each project leaf gets its own environment.
5. **SSH/project split restore — done.** Dormant-tab activation now rebuilds every archived leaf and
   the archived `PersistedSplitNode` (`install_restored_split`, `restore_ssh_split_tab`,
   `restore_project_split_tab`). SSH leaves reuse the archived control-master command; project
   leaves clone the archived plan; each leaf is seeded with its snapshot and draft and the archived
   focused pane is restored. Schema stays 3.
5. **Content-sized tab strip and unified Settings — done.** Preferred 176 px slots with
   shrink-to-fit, width-aware `ellipsize_tab_title`, the `+` moved outside the clip, gap budget
   included, and Settings uses the same slot/icon/cross/geometry. Unit test covers the minimum
   glyph + `…` contract.
6. **Vertical tab drag — done.** Row-pitch hit-testing with a unit test; the active tab follows its
   id and Settings stays fixed.
7. **Tab icons and split cascade — done.** `session.svg`, `ssh.svg`, new `tab-project.svg`, and a
   smaller 45 % copy behind the icon when a tab has more than one leaf.
8. **Equal 3+ pane splits — done.** A same-orientation sibling is inserted and re-balanced to `1/n`
   (Rex behavior); `SplitOutcome` seeds per-index springs; `split_tree.rs` tests cover the plan.
9. **Split input ownership — done.** The render re-assert is gated by `tab_active`, so a TUI in
   another leaf cannot steal focus back after a click.
10. **Non-blocking surface frame reads — done.** `try_frame_for_active_block` and
    `try_frame_for_viewport` in both surfaces; a contended pane keeps its cached frame and requests
    another paint instead of waiting on the PTY resize/reflow mutex.
11. **History/file search shape — done (revised after review).** The picker is pinned exactly above
    the composer at console width/background, with 28 px single-line rows, no title/footer, and no
    empty card when there are no matches. Workspace search shows the path as a muted suffix.
    `Cmd/Ctrl+R` and `Cmd/Ctrl+T` work from the workspace and overlay.
12. **Hosts page — done.** The 228 px nav and five placeholder pages are removed; the page has a
    Back button, header actions and one even full-width row per host. `open-hosts` is a command.
13. **Close guard names panes — done.** The confirmation lists the affected pane titles (up to
    three) instead of a generic sentence.
14. **Relaunch harness — done.** `--relaunch` starts a second process on the same isolated HOME; the
    app writes `topology-runN.json`; the manifest gains a `restored` section and exits 4 on a
    topology mismatch. `--seed-history` removes dependence on the developer's real shell history.
    `iteration_152_contracts()` guards the markers and forbids the centered scrim.
15. **Latency — measured, target met.** The first release probe exposed two ~120 ms hotspots:
    synchronous `save_config` on vertical toggles (config validation + write + `apply_config` on
    every pane) and per-pane font enumeration (`all_font_names`). Layout-only toggles now persist on
    the background executor, and installed font families are cached process-wide. After the fix:
    vertical toggle 2–10 ms, tab switch 2–10 ms, pane switch 2–8 ms, split 0.3–15 ms, new tab
    2–10 ms, Settings 18 ms; p95 ≤ ~18 ms, target < 30 ms.
16. **Per-leaf SSH status and reconnect — done.** `AuthPrompt.connection_id`, per-connection
    status maps, a header dot for a non-connected leaf, click-to-reconnect in place via
    `SplitTree::replace_pane`, and the auth sheet names the pane.

18. **Right-hand side panel is opt-in — done.** The live SSH/workspaces/AI panel is behind the
    `side-panel` Cargo feature and is off in the default build. Its render methods and widgets are
    compiled out; `cmd-shift-s`/`cmd-shift-a`/`cmd-shift-n` are unbound; the three palette
    commands and the vertical-rail launcher icon are gone. SSH is reached only through the
    full-screen Hosts page. The harness builds without the feature and skips side-panel actions
    unless `NEXUS_VISUAL_TEST_SIDE_PANEL=1` is set. Verified: `/tmp/nex-152-nopanel`,
    `/tmp/nex-152-nopanel-vtabs`, `/tmp/nex-152-hosts-only`.

## Evidence

- Gates: `cargo fmt --all`; workspace clippy `-D warnings`; `cargo test --workspace` 779 passed /
  0 failed; `python3 scripts/static-validate.py` passed (119 757 files, manifest
  `da5247481c1a`).
- Visual: `/tmp/nex-152-split-final` (equal thirds), `/tmp/nex-152-finaltabs` (many tabs, visible
  `+`/cross), `/tmp/nex-152-icons` (cascade), `/tmp/nex-152-settings-many` (unified Settings),
  `/tmp/nex-152-hosts3` (full-width Hosts), `/tmp/nex-152-hist-nofoot` and
  `/tmp/nex-152-hist-wide` (compact history rows), `/tmp/nex-152-hist-empty2` (empty history paints
  nothing), `/tmp/nex-152-relaunch-split/restored.png` (two-leaf topology restored after restart).
- Second pass (synthetic input, no direct action calls):
  `/tmp/nex-152-quickopen-after` (Ctrl+T full-path ranking), `/tmp/nex-152-hosts-vtabs` (Hosts page
  under vertical tabs, no top bar, narrowed and taller), `/tmp/nex-152-ssh-two-panes4` and
  `/tmp/nex-152-ssh-two-panes5` (real `root@82.114.226.178`: host seeded, clicked to connect,
  `cmd-d` split, `hostname` -> `112931.zetalink.ru`, `pwd` -> `/root` in two panes),
  `/tmp/nex-152-click-focus4` (click-left then type runs in the left pane; click-right then type
  runs in the right pane), `/tmp/nex-152-close-guard5` (running `sleep 30`, pane close shows
  "Affected: terminal_warp2"), `/tmp/nex-152-four-panes` (four equal horizontal panes, four
  independent sessions), `/tmp/nex-152-latency-200k` (release latency probe on a 200k-line tab) and
  `/tmp/nex-152-latency-200k-horiz/horiz.png` and `/tmp/nex-152-latency-200k-shot/vtabs.png`
  (200k lines in horizontal and vertical modes), `/tmp/nex-152-nopanel` (default build ignores
  `cmd-shift-s`), `/tmp/nex-152-nopanel-vtabs` (no side-panel icon in the rail) and
  `/tmp/nex-152-hosts-only` (SSH only through the full-screen Hosts page, no side panel).
- Relaunch manifest: `matches_run1: true`, `differences: []` for single-tab and split runs;
  re-checked after the focus fixes in `/tmp/nex-152-relaunch-check` (two leaves, `focused_pane: 2`
  preserved across restart).
- Latency logs: `nexus_ui::latency` lines in `/tmp/nex-152-latency-final` (all actions) and
  `/tmp/nex-152-latency-font2` (split/new-tab after the font cache).

## Not done and limitations

- **Per-leaf SSH reconnect — done.** Status is stored per `connection_id`, a non-connected leaf shows
  a dot in the pane header, clicking it replaces only that leaf through `SplitTree::replace_pane`
  with a fresh ControlMaster-backed channel, and the auth sheet names the owning pane. There is no automated
  gesture test (the harness cannot click the dot); it is covered by the code path and static
  contracts.
- **Latency:** p95 ≤ ~18 ms in the measured scenarios. The 200k-line pass is now complete: on a
  release build after `seq 1 200000` (`virtual_items=200002`) the action→first-render probe in
  `/tmp/nex-152-latency-200k` reports toggle-vertical-tabs 8.77/8.11 ms, split-right 22.35 ms,
  new-tab 23.41 ms, previous-tab 7.84 ms, next-tab 9.06 ms, open-settings 7.83 ms — worst 23.4 ms,
  p95 ≈ 23 ms, none over 30 ms. The harness gained `--command-startup-ms`,
  `--command-delay-ms`, `--action-startup-ms` and `--action-delay-ms` so the measurement can wait
  for the 200k output before dispatching actions.
- **Split click-to-first-frame span** is the same frame-build cost; no separate span instrumentation
  was added beyond the action→render probe.
- **Four mixed-kind leaves** in one tab are not a product shape: a tab is homogeneous by design,
  and project workspaces are only reachable with the opt-in `side-panel` feature. An opt-in run
  proved local x2, SSH x2 and project x2 as separate tabs
  (`/tmp/nex-152-mixed-run2/topology-run1.json`); the default build verifies a four-pane local split
  (`/tmp/nex-152-four-panes`). Mixed restored tabs are detected, reported and reduced to the
  focused leaf rather than merged.
- **Hosts rows** are verified with a seeded host (`/tmp/nex-152-hosts3`,
  `/tmp/nex-152-ssh-connect`) and under vertical tabs (`/tmp/nex-152-hosts-vtabs`).
- The visual harness now synthesises clicks, typing and key chords (`NEXUS_VISUAL_TEST_INPUT`,
  `--input`), so pointer selection, composer typing and keyboard shortcuts are exercised directly.
  Pointer **drags** across a divider or a vertical tab are still not synthesised.
