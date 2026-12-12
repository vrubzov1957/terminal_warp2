# Working document: iteration 163 — vertical split close has a second, un-animated layout step

> Document status: in progress (target reflow, non-blocking mirror/daemon, bounded helper and heartbeat checked; screen-recording freeze diagnosed as an OS capture-pipeline event; build 332 rebuilt; header controls now fade with focus; a real split recording pending)
> Started: 2026-12-10 · Last updated: 2026-12-11 04:20
> This is the iteration's memory. It records what is verified in code and what still needs a frame
> trace; it does not describe intentions as done.

## 1. Task

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | Record the close-animation defect | Screenshots and the user's frame order are captured in this document | done | `tmp/ani-v-1.png`…`tmp/ani-v-3.png`, §4.1 |
| 2 | Map the split-close pipeline | Every hop from the header `×` to the settle frame has a file and line reference | done | §3, §4.2 |
| 3 | Explain why vertical splits jerk and horizontal ones feel fine | The axis-dependent difference is named in code, not guessed | done | §4.4 |
| 4 | Compare with the Rex reference captured earlier | The relevant rules from `tmp/rec145-3.md` are quoted and applied | done | §6, §9.1 |
| 5 | Propose a fix and its tests | A concrete change, acceptance criteria and test list exist | done | §6, §8.1 |
| 6 | Implement the split-close fix | Code, tests and a package build | done (code + tests; package pending) | §4.5, §8.2 |
| 7 | Describe animated show/hide of the tab chrome (horizontal strip, vertical rail) | Target behaviour, triggers, timing and risks are recorded | done | §6.4 |
| 8 | Describe the animated horizontal ↔ vertical tabs mode switch | The transition shape, state and feasibility are recorded | done | §6.4 |
| 9 | Mark what is feasible now vs what needs design | Each new animation has a verdict: now / needs design / not recommended | done | §6.4 |
| 10 | Fix the tab title clipping at the ellipsis | The first character and the `…` stay inside the pill at every slot width | done | §4.6, §8.2 |
| 11 | Normalize report filenames | Every report in `docs/iteration_reports/` uses `nexus-terminal-iteration-N-report.md` | done | §4.7 |
| 12 | Remove the post-163 terminal-canvas clip and settle jump | The last output row stays visible on every spring frame and the content does not move when the spring settles | done | §4.8, ADR-0071 |
| 13 | Give the last output row terminal-row breathing room above the composer | The air is a row fraction, line-oriented scrolling still snaps to whole rows, and the PTY `rows` calculation is unchanged in kind | done | §4.8 |
| 14 | Fix the divider-drag panic and keep the ratio drag | Dragging any divider changes the adjacent pair without a panic; a stale payload is a no-op | done | §4.8 |
| 15 | Package and verify the polish build | `scripts/check.sh`, package verifier, and a manual split/drag/close pass are green | in progress | §8.2 |
| 16 | Capture the build-332 two-minute UI freeze while it is live | Main-thread/daemon samples, app/daemon logs and the live data tree are archived before the process exits | done | §4.9, `tmp/hang-ah4-001513/` |
| 17 | Explain the late multi-frame resize after a split/close | One named cause, not “animation is slow”; evidence from the real daemon log | done | §4.9.2–§4.9.3 |
| 18 | Design the Rex one-step target reflow + fade | Target geometry is computed from the final split tree at t=0; PTY receives one resize; fade is the only motion in the new/removed card | done | §4.9.5 |
| 19 | Audit every UI-thread block and the daemon request ordering | Each synchronous UI ↔ daemon path and each slow daemon request is listed with a fix | done | §4.9.6 |
| 20 | Implement one-step target reflow for split open/close | No per-frame PTY resize during the spring; one target resize at the start; no settle-frame resize | done (code + tests); real recording pending | §4.9.10, `split_axis_child_widths_*` |
| 21 | Make layout sync and pane spawn non-blocking | `layout_sync_tick` never waits on the daemon on the GPUI thread; a shell spawn cannot head-of-line-block layout/close | done | §4.9.10; daemon lifecycle tests green |
| 22 | Bound the remote-helper SSH worker | Connect/read/overall timeouts; BatchMode; no TTY; result logged with duration; never on the UI thread | done | §4.9.10 |
| 23 | Diagnose the second freeze during window recording | App state, capture process and logs correlate; no app deadlock claimed | done | §4.9.11, `tmp/hang-iter163b-005120/` |
| 24 | Fade pane header controls with focus | Split/close fades the buttons of the pane losing or gaining focus instead of popping the whole block | done | §4.9.12 |
| 25 | Lay out the pane header once per motion | During split/close/restore the header keeps its pre-motion width and is clipped while the card moves; it re-lays out once at settle (terminal reflows at t=0, header at the end) | done | §4.9.13 |

## 2. Initial repository state

- Branch `main`, commit `3e2bcda` (iteration 162 docs), working tree clean.
- No build artifacts: `target` was cleaned by the user; the installed app is build **318**
  (`/Applications/Nexus Terminal.app`), which contains the iteration-162 wrapper fix but not any
  iteration-163 change (there is none yet).
- The screenshots were taken at 09:04–09:05 local on that installed build.

## 3. Code map

| File / item | Responsibility | What to change / what to verify |
|---|---|---|
| `crates/nexus-ui/src/workspace.rs:14516` (`PaneHeaderAction::Close`) | Header `×`: focus that pane, then `close_focused_pane` | Entry point |
| `crates/nexus-ui/src/workspace.rs:9011` `close_focused_pane` | Records `pane_bounds` as `content_size`, calls `SplitTree::begin_close`, seeds close springs, pushes `PaneCloseTransition`, starts `begin_pane_layout_animation` | Starts the two-phase path |
| `crates/nexus-ui/src/split_tree.rs:309` `begin_close` | Keeps the leaf, sets its flex target to 0, equalizes survivors, returns `PaneCloseOutcome` | The closing leaf stays in the tree |
| `crates/nexus-ui/src/split_tree.rs:135` `PaneCloseOutcome` | `split_id`, `axis`, `index`, `start_flex`, `previous_flexes`, `target_flexes` | Geometry used by the renderer |
| `crates/nexus-ui/src/split_tree.rs:336` `remove` | Removes the leaf; `flexes_after_removal` re-divides the survivors equally | Runs only at settle |
| `crates/nexus-ui/src/workspace.rs:8971` `begin_pane_layout_animation` | Sets `split_layout_animating`, marks every pane `layout_animating = true`, spawns a 1200 ms fallback timer | Defers all pane resizes |
| `crates/nexus-ui/src/workspace.rs:8992` `finish_pane_layout_animation` | Clears the flag, `finalize_pending_pane_closes` (removes leaves), `set_layout_animating(false)` on the survivors | The second layout step begins here |
| `crates/nexus-ui/src/workspace.rs:9100` `finalize_pending_pane_closes` | Removes the closing leaf, closes the session, drops per-pane state, refreshes focus | Leaf removal |
| `crates/nexus-ui/src/workspace.rs:13478` `render_split_node` | Steps split springs, computes `split_grow_factors`, renders children and dividers; calls `finish_pane_layout_animation` on the settled frame | Where the two geometry states meet |
| `crates/nexus-ui/src/workspace.rs:901` `closing_divider_factor` | Collapses dividers `closing_index` and `closing_index + 1` while the card shrinks | Interior-close gap bug |
| `crates/nexus-ui/src/workspace.rs:13671` `render_split_divider` | Divider span = `3 + 14 = 17 px` (line + padding) | Size of the post-settle pop |
| `crates/nexus-ui/src/workspace.rs:13721` `render_pane_card` | Frozen `content_size`, `overflow_hidden`, closing opacity | Bottom row clipped during the motion |
| `crates/nexus-ui/src/motion.rs:140` `close_config` | Critically damped `k=1600, c=80`; ~200 ms to a pixel | Animation timing |
| `crates/nexus-ui/src/pane.rs:6615` `set_layout_animating` | On `false`: `flush_pending_pty_resize` + `schedule_row_snap` | The deferred terminal update |
| `crates/nexus-ui/src/pane.rs:6626` `flush_pending_pty_resize` | Applies the last deferred `TerminalDimensions` | `rows` change lands here |
| `crates/nexus-ui/src/pane.rs:1132` `PTY_RESIZE_DEBOUNCE` | 40 ms resize coalescing when not animating | Normal path; bypassed by the close |
| `crates/nexus-ui/src/pane.rs` `terminal_scene_viewport_bottom` | Clips the direct terminal scene to the list's live viewport bottom | Post-163 A: no row floor, no last-row clip (ADR-0071) |
| `crates/nexus-ui/src/pane.rs:14240` `maybe_snap_timeline_rows` | Two snap passes that force extra frames | Extra post-settle frames |
| `crates/nexus-ui/src/pane.rs` `render_timeline` | The list always fills the live card height; the container carries half a row of bottom air | Post-163 A/B: no settle jump; row-oriented scroll stays in the offset layer |
| `crates/nexus-ui/src/workspace.rs:20476-20514` | Chooses the chrome layout: `vertical_tabs` ? `[rail][padded content]` : `[top bar][padded content]` | The mode switch is an instant branch |
| `crates/nexus-ui/src/workspace.rs:6689` `toggle_vertical_tabs_action` | Flips `appearance.vertical_tabs`, saves config | No animation hook |
| `crates/nexus-ui/src/workspace.rs:12292` `render_top_bar` | Horizontal tab strip: height `40 px * zoom`, tab-width springs (`tab_widths`), tab opacity, drag regions, session pill, actions | Already spring-animated internally; its container is not |
| `crates/nexus-ui/src/workspace.rs:13012` `render_vertical_tabs` | Vertical rail: width `vertical_tabs_width` (140–360), 28 px rows, session pill, drag/drop | No width spring; container is not animated |
| `crates/nexus-ui/src/workspace.rs:12301-12346` | Per-tab width/opacity springs (`split_config`, `focus_config`) and the `tab_widths_seeded` first-frame rule | Reusable pattern for a chrome-level spring |
| `crates/nexus-ui/src/workspace.rs:13290` | Rail width drag updates `vertical_tabs_width` (clamped 140–360) | Must not fight an animated mode switch |
| `tmp/rec145-3.md` §1.2 | Rex close pattern: remove the node immediately + `ClosingOverlay`, survivor ratio animates to 1.0, no live PTY shrink to 0 | Design reference |

## 4. Hypotheses and checks

### 4.1 Symptom and reproduction

#### 4.1.1 Steps

1. One tab with three panes stacked **vertically** (`Split Down` twice).
2. Close the **middle** pane with the `×` in its header.
3. Watch the close at normal speed (or record at 60/120 fps).

The user's frame order (confirmed in the conversation):

- **Frame 1** (`tmp/ani-v-1.png`): three panes before the close. The middle pane is still starting
  its shell (`Type while shell starts`); the bottom pane already shows `Type a command`.
- **Frame 1 → frame 2** (`tmp/ani-v-2.png`): the normal close animation. The middle card shrinks,
  the top and bottom cards grow; the closing card's content is clipped at the bottom while it
  shrinks (the bottom row of its inner block disappears during the motion).
- **Frame 2 → frame 3** (`tmp/ani-v-3.png`): **after** the animation has finished there is one more
  visible layout jump. The user describes it as the animation ending without the gaps between the
  panes and then the prompt/composer “jumping to compensate” without animation.
- Horizontal splits (`Split Right`) do **not** show this second step; they look smooth.

The three screenshots have different crops/sizes (`1798×1120`, `1762×1104`, `1778×1112`), so pixel
deltas between them are not a reliable measurement. The sequence is qualitative; the exact frame
timing must be captured with a recording or a trace in the next step (§8.1).

#### 4.1.2 Expected behaviour (Rex reference)

The earlier Rex analysis in `tmp/rec145-3.md` describes the target precisely:

- On close, the closing pane **is removed from the tree immediately** and its last visual state is
  moved to an **absolute overlay** that fades/scales for 160–180 ms.
- The survivor starts from its pre-close ratio and animates to 100% as the only layout change.
- The gap/divider is part of the final tree from frame 0; there is no second layout state to
  reconcile at the end of the animation.
- The terminal content is reflowed live inside the shrinking bounds (the Rex frames show a `p10k`
  prompt re-flowing every frame); the heavy PTY resize is debounced, not deferred to one event after
  the motion.

“Monolithic” in the user's wording means exactly this: the card, its content and the divider move
as one surface, and nothing re-lays out after the motion stops.

### 4.2 What the current close does, frame by frame

1. **Click.** `close_focused_pane` takes the focused pane's bounds as `content_size`, calls
   `begin_close`, and replaces the axis springs with `close_config` curves. The closing child's flex
   target is **0**; the survivors' target is `1/(n-1)`.
2. **Animation frames (state A).** The tree still has **three** children: survivor, closing leaf
   (flex → 0), survivor. Two dividers are adjacent to the closing slot; both are multiplied by
   `close_remaining` and reach **0** together with the card. The closing card's content is frozen at
   `content_size` and clipped by `overflow_hidden`; its bottom row is cut as the card shrinks.
   Every pane is marked `layout_animating`, so its PTY resize is not applied; only the newest
   `pending_pty_dimensions` is kept.
3. **Settle frame.** `render_split_node` sees every spring `near_target(0.0005)` and every close
   opacity near 0, so it calls `finish_pane_layout_animation` **during rendering**. That removes the
   leaf from `self.tabs` and clears `pending_pane_closes`, but the current frame still draws the
   cloned three-child tree it started with (state A: gaps 0).
4. **Next frame (state B).** The tree now has **two** children; the surviving divider is rendered at
   factor 1.0, i.e. **17 px**. The survivors' flexes are re-divided (`flexes_after_removal`). The
   total content height/width changes by the divider and the children jump by ~8.5 px each.
5. **Same settle moment, pane side.** `set_layout_animating(false)` applies the deferred PTY
   geometry and schedules a row snap. For a **vertical** split the card height changed, so the PTY
   `rows` changes and the timeline list stops following the live height and is pinned to
   `floor(height / row) * row`; the fractional row (up to ~15 px) is removed in one frame. The async
   terminal reflow and the two snap passes land over the next 1–2 frames.

So a vertical interior close has **two layout states** (A: three children with a zero slot and zero
gaps; B: two children with one 17 px gap), plus a **row-grid state** that changes only on the
vertical axis. The user's “animation 1→2, jerk 2→3” is exactly A→B and the row pin/reflow.

### 4.3 Hypotheses and verdicts

| # | Hypothesis | How checked | Result | Verdict |
|---|---|---|---|---|
| H1 | The closing leaf stays in the tree during the animation, so the final removal is a second layout truth | Read `begin_close` / `finish_pane_layout_animation` / `render_tab_group` (root is cloned per frame) | Confirmed by code | **Primary cause** |
| H2 | An interior close collapses the survivors' gap too and re-inserts a 17 px divider after removal | `closing_divider_factor` collapses `closing_index` and `closing_index + 1`; the existing test pins exactly that | Confirmed; the divider span is 17 px | **Primary cause (interior closes)** |
| H3 | The vertical jerk is the deferred PTY `rows` update + whole-row pin at settle; horizontal only changes `cols` | `set_layout_animating` flushes the deferred dimensions and snaps rows; `note_timeline_row_viewport` pins only while not animating | Confirmed by code; amplitude needs a frame trace | **Secondary cause, explains the axis asymmetry** |
| H4 | The bottom row disappearing during the motion is the frozen `content_size` + `overflow_hidden` clip of the closing card | `render_pane_card` freezes and clips the closing content | Confirmed; intended by the current design | **UX cause** (not the post-settle jerk) |
| H5 | The async terminal reflow lands after the settle frame and adds a third visible shift | No trace yet; the resize is flushed at settle and the model worker is async | Likely | **Needs a trace** |
| H6 | The 1200 ms fallback timer can force-finish a later frame and cause a second change | `begin_pane_layout_animation` spawns a 1200 ms timer alongside the settle path | Possible but not required to explain the screenshots | **Unconfirmed, low priority** |
| H7 | Focus/opacity changes (the header `×` focuses the pane first) cause the perceived jump | Focus changes fade opacity, not geometry | Rejected as the geometry cause | Rejected |
| H8 | The freeze is specific to Ghostty | The close path is engine-neutral (workspace + split tree + pane layout) | Rejected | Rejected |

### 4.4 Root cause

The current model deliberately keeps the closing leaf alive so the terminal is not reflowed mid
close. That decision creates **two geometry states**:

- **A (animated):** three children, the closing one at flex 0, both adjacent dividers at 0.
- **B (after removal):** two children, one divider at 17 px, equal flexes.

The frame that switches from A to B is not animated. For a **middle** close the difference includes
a 17 px divider that did not exist in A; for any close the children's bounds change when the
survivors are re-divided. The same settle frame also releases the deferred PTY geometry, and on the
**vertical** axis that changes `rows`, which triggers the whole-row list pin and the terminal reflow.

Horizontal closes share the divider math, but their card **height** does not change: `rows` stays
constant, `timeline_row_viewport` does not change, there is no row pin and no vertical reflow. That
is why the horizontal close feels smooth while the vertical close does not. The user's “not as
monolithic as Rex” is the direct consequence: Rex removes the node first (one layout truth) and
fades a snapshot overlay, while Nexus animates a slot that is later deleted.

### 4.5 Implemented split-close fix (Option B + live survivor reflow)

Option A (snapshot overlay) was not chosen: rendering a second pane entity into an absolute
overlay and terminating the session behind it is a larger ownership change for the same visible
result. The decision is recorded in ADR-0070
(`docs/adr/0070-split-close-single-layout-truth.md`). Option B removes the second layout state with a smaller, local change, which keeps the
workspace/split-tree architecture intact for a 1–2 person team:

1. **The survivors' gap is part of the animated frame.** `closing_divider_factor` now takes the
   child count and collapses only the divider that actually disappears:
   first child → collapse the one after it; last child → collapse the one before it; interior
   child → keep the divider before it (it becomes the survivors' gap) and collapse the one after
   it. The last animated frame and the post-removal tree now have the same dividers, so no 17 px
   divider is inserted in the settle frame. The test
   `closing_dividers_leave_the_survivors_gap_in_place` pins all four cases.
2. **Survivors reflow during the motion, not after it.** `PaneView` now has two flags:
   `layout_animating` (row snapping suppressed, list follows the live height) and
   `defer_pty_resize` (queue geometry until settle). Split-open and maximize-restore keep both
   set; a pane close sets only the first. Survivors therefore use the existing 40 ms PTY debounce
   while the card moves, so the vertical `rows` change is part of the animation instead of a
   whole-row pin on the settle frame. The closing card still freezes its content, so its own PTY
   never reflows. *ADR-0071 later made the list always live; the unused `layout_animating` flag
   was removed, leaving `defer_pty_resize` as the only pane animation flag.*
3. **No new render state, no extra shaping, no worker.** The close path keeps the existing
   spring/timer and the same per-frame work; the only new work is the same PTY resize the pane
   already performs on a window drag.

The 1200 ms fallback timer, the mid-animation retarget rule and the `reduce_motion` path are
unchanged.

### 4.6 Tab title clipping at the ellipsis

`ellipsize_tab_title` used a fixed `0.62 em` advance and then the renderer centered the string in
a `text_ellipsis` box. The estimate was optimistic for the proportional UI face, so the produced
string was wider than the box and the centered overflow clipped both the first character and the
final `…`.

Fix: `tab_title_layout` shapes the candidate with the platform text system
(`Window::text_system().shape_line`) and `ellipsize_tab_title_with` binary-searches the longest
prefix whose `prefix + …` fits. The result is cached per tab keyed by source title, settled slot
width, font size and gutter, so ordinary terminal frames do no text work; a title, resize or font
change shapes at most a handful of candidates once. The label is still ellipsized against the
settled slot, not the animated pill, so the text does not re-shape during tab open/close. Tests
`tab_titles_stay_readable_and_never_empty_at_narrow_widths` and
`tab_title_ellipsis_fits_the_measured_box` cover the rule with an injected measurer.

### 4.7 Report filename normalization

Six reports still used the pre-iteration prefix (`nexus-terminal-156D-report.md`,
`156E`, `156FG`, `156K`, `161`, `162`). They are renamed to
`nexus-terminal-iteration-N-report.md` with `git mv`, and every reference in `docs/` was updated;
no stale filename remains.

### 4.8 Post-163 polish: live terminal bottom, composer air, divider resize

The senior review in `tmp/rec145-6.md` was recorded on the iteration-163 build, so the remaining
defects were not the close-divider rule. A frame-by-frame check found three independent problems.

**A. The last output row was clipped by a second geometry height.** During a split/close spring
the virtual list followed the live card height, but the direct terminal scene overlay clipped to
`floor(container_height / row) * row` from the parent bounds. On a 423.5 px viewport the list
bottom-pinned its last item to 423.5 while the overlay stopped at 420, so the 8.5 px that the last
row needed were dropped and the row disappeared. When the spring settled the list switched back to
an explicit row-quantized height, and the bottom-pinned content moved by the remainder in one
frame — the visible end-of-motion jump. This was the same class of bug as ADR-0070: two layout
truths for one surface.

Fix (ADR-0071):

- The list is always `flex_1` at the live card height; `timeline_row_viewport` and the explicit
  `h(height).flex_none()` path are removed.
- `render_terminal_viewport_scene_overlay` clips to `terminal_scene_viewport_bottom(...)`, i.e.
  the list's own viewport bottom from the same frame, intersected with the outer content mask.
  No row floor is applied there.
- Line-oriented scrolling remains: `snap_scroll_offset`, `handle_line_wheel` and
  `maybe_snap_timeline_rows` still move the scroll offset in whole rows, and the PTY still uses
  `rows = floor(usable_height / row)`. The row contract moved out of a second clipped height and
  into the scroll/resize layer where it belongs.
- Evidence: `scene_overlay_keeps_the_live_list_bottom_instead_of_flooring_rows`; visual harness
  `tmp/visual-163-fix2/app-0048…0052.png` (split open: the top row is partially clipped, the last
  row 30 stays fully visible, and the settled frame is identical to the last animated frame).

**B. Bottom air above the composer.** With the live bottom the last row sat flush against the
composer. The timeline container now has `TIMELINE_BOTTOM_AIR_ROWS = 0.5` of bottom padding, i.e.
half a terminal row (clamped to 4 px at tiny fonts). It is a row fraction, not an arbitrary pixel
inset, so the row grid, `snap_scroll_offset` and the PTY `rows` calculation stay coherent. The
overlay clips to the list bottom, so the air is clean background and never a half-painted row.

**C. Divider-drag panic.** The call stack was
`split_tree::resize_axis_to -> flexes[index + 1]` out of bounds. `render_split_node` passed the
raw child index of the divider (`1` in a two-pane split), but `resize_axis_to` expects the
boundary between `index` and `index + 1`; the two-pane case read `flexes[2]` and panicked on the
first drag. On a three-pane axis it silently resized the wrong pair.

Fix:

- `render_split_divider` receives `index.saturating_sub(1)`, the boundary before the child.
- `split_drag_fraction` subtracts the divider pixels (`index * 17 + 8.5`) before dividing by the
  children area, so the divider centre follows the pointer on 2- and 3-child axes.
- `resize_flexes_at_boundary` is a small pure helper; it validates both flex slots, treats a stale
  payload after a close as `false`, and clamps each side to `min(0.12, total / 2)` so tiny axes
  cannot produce an inverted clamp.
- Tests: `resizing_the_only_divider_moves_the_first_two_children`,
  `resizing_an_interior_divider_keeps_the_prefix_fixed`,
  `resizing_clamps_to_the_minimum_and_ignores_a_stale_boundary`,
  `split_drag_fraction_removes_the_divider_pixels`.
- Visual harness with `drag:480,282,480,430` after `split-down` moved the divider down and
  produced no panic (`tmp/visual-163-drag5`). The synthetic glide ends earlier than a real mouse
  drag, so the exact endpoint is checked by `split_drag_fraction_removes_the_divider_pixels`, not
  by the capture.

### 4.9 Build 332: the two-minute UI freeze and the late resize steps (2026-12-11)

This section is the live record of the incident that started the follow-up work. The user was recording
the horizontal-split comparison (`tmp/nex-ah4-1.mov`, `tmp/nex-ah4-2.mov`, `tmp/rex-ah4.mov`) on the
installed **build 332**, and the app stopped responding for roughly two minutes before it recovered on
its own.

#### 4.9.1 What the user saw

- `Split Right` / `Split Down` sometimes froze the whole window for 1–2 s; the new pane appeared
  after the freeze, and the typed/clicked input was delivered late.
- In the recording the left pane's text changed width in several ragged steps **after** the divider
  had already arrived, instead of once at the start.
- During the incident at ~00:15 the window was completely dead: no new tab, no typing, no focus
  response. The window was on screen and the app was frontmost. It recovered at ~00:18 without a
  restart.
- Rex (`tmp/rex-ah4.mov`) keeps the click response immediate, reflows the left pane to its final
  width on the first visible frame, and lets the divider slide while the new pane fades in.

#### 4.9.2 Evidence captured while the app was still alive

The package was still running, so the state was copied before it could exit:

| Artifact | Path | What it holds |
|---|---|---|
| App sample | `tmp/hang-ah4-001513/app-sample.txt` | `sample 67144 5`, main thread + all worker stacks |
| Daemon sample | `tmp/hang-ah4-001513/daemon-sample.txt` | `sample 67161 5`, daemon accept/client/PTY threads |
| Live data tree | `tmp/hang-ah4-001513/data-snapshot/` | `open-sessions.json`, `output.sqlite3`, `history.sqlite3`, `daemon/layout.json`, logs |
| App log | `…/logs/nexus.log` (copied in the snapshot) | bootstrap, pane samples, remote-helper update |
| Daemon log | `…/daemon/daemon.log` | pane spawns and every completed-block reflow |
| Process facts | `app-threads.txt`, `daemon-threads.txt`, `app-lsof.txt` | thread states and open sockets |
| Window state | `windows.txt`, `windows-onscreen.txt`, `lsappinfo*.txt` | main window id 72096, layer 0, onscreen, 960×601 |
| AX / screenshot | `ax-query.txt`, `capwin.txt` | blocked by missing Accessibility/Screen Recording permission, not by the app |

Key measurements:

1. **The main thread was idle, not blocked.** `sample 67144` shows 4170/4172 samples inside
   `_DPSBlockUntilNextEventMatchingListInMode` → `mach_msg2_trap` under `-[NSApplication run]`.
   There is no `__psynch_mutexwait`, no long render callback, no CPU spin. The application run loop
   was waiting for events. After `open -a "Nexus Terminal"` the same sample shows 24 main-queue
   callbacks being serviced, so the process was alive and the event loop was functional.
2. **No worker was deadlocked either.** All 36 app threads are in normal waits (`semaphore_wait`,
   `recvfrom`, workqueue sleep). The daemon has 2457 samples in its accept/idle loop and the client
   reader in `recvfrom`; no lock wait and no panicking thread.
3. **The daemon log contains the resize storm.** The main pane (`13a3437c…`, 202 blocks) reflowed
   its completed history at `21:12:03` for `columns=60`, `21:12:04` for `columns=128`, then at
   `21:12:17` for `columns=59`, `59`, `128`, `85`, `59`, `69`. Each line is a full completed-block
   reflow, and each resize also broadcasts a new viewport frame. That is exactly the “couple of
   dozen frames of resize at the end” the user sees, and it is independent of the app freeze.
4. **The app performance sampler shows long scheduling gaps.** Pane samples report
   `interval_ms=27685` at `21:17:39`, then `5150` at `21:17:45`; the 5 s sampler was not scheduled
   for ~27 s. That is the signature of the process being throttled/suspended, not of a busy main
   thread.
5. **The unfreeze correlates with the remote-helper SSH attempt ending.** At `21:18:00` the
   `nexus-helper-updater` thread logged
   `remote helper update deferred host=nexus-remote detail=… ssh to root@203.0.113.10 failed: daemon
   unavailable: the Nexus daemon helper is not installed…`. The SSH attempt was started at process
   startup and had no visible deadline; the failure and the moment the UI became responsive are the
   same few seconds.
6. **The split/shell startup itself is slow under the real profile.** The same log shows a new pane
   bootstrap taking `2230 ms` (`session_id=361ba113…`), while a synthetic isolated profile starts in
   1–10 ms. The configured host profile plus Powerlevel10k is the reason the daemon request that
   spawns a pane can hold its per-client read loop for seconds.

The screen was on screen (`CGWindowList`: id 72096, layer 0, `onscreen=1`, alpha 1, 960×601) and the
full `lsappinfo` record is a normal `Foreground` app with `parentASN=Finder`. The `-only` query that
printed `!cgsConnection` was reading a different/stale ASN view and is not evidence of a lost
WindowServer connection.

#### 4.9.3 What is proven and what is not

Proven:

- The 1–2 s split lag and the ragged end-of-animation resize are a **resize/reflow sequencing
  problem**: the current close path applies PTY geometry at 40 ms debounce during the spring, and
  the split-open path stores a near-target pending value and flushes it at settle. The result is a
  burst of `columns` values (`128 → 85 → 69 → 59`) and a full history reflow each time.
- The layout mirror is still synchronously called on the GPUI thread with 5 s request timeouts
  (`layout_sync_tick` → `DaemonClient::layout` / `mutate_layout_batch`). It did not show up as a
  large `topology_max_ms` in this incident (6.5 ms), but it is a real UI-thread block whenever the
  daemon is busy.
- The daemon per-client read loop handles `CreateOrAttachPane` synchronously and `WaitPane` sleeps
  in the loop. A slow shell spawn (2.2 s in the captured profile) therefore blocks later layout,
  close and resize requests on the same socket. This matches the video freezes on `Split Right`
  much better than any rendering cost.

Not proven:

- A classic mutex deadlock in the GPUI thread. The samples rule that out for this incident.
- The exact reason the event loop stopped receiving events for two minutes. Candidates are App Nap /
  macOS event-delivery throttling, a WindowServer/GPU surface stall, or an external resource held by
  the unbounded SSH helper. The main-thread sample was taken before and after the freeze, not during
  the event-delivery stall, so the next occurrence needs an in-process watchdog.

#### 4.9.4 Hypotheses and verdicts

| # | Hypothesis | Evidence | Verdict |
|---|---|---|---|
| H1 | GPUI main thread deadlocked on a mutex held by a reflow/SQLite worker | Main thread idle in `mach_msg`; no `psynch_mutexwait` in any thread | **Rejected** for the two-minute event |
| H2 | App Nap / macOS scheduling throttling suspended event delivery | 27 s gap between 5 s sampler ticks; spontaneous recovery; foreground app was otherwise idle | **Plausible**; needs an activity assertion + watchdog |
| H3 | WindowServer/GPU surface stall made the window unable to draw or route events | Window on screen, app renders after recovery, screenshot permission blocked; no GPU stack captured | **Plausible**; needs a system `spindump` or `sample WindowServer` during the stall |
| H4 | The unbounded remote-helper `ssh` call held a shared resource or starved the process | The only long-running operation that ended at the unfreeze time (16 min after launch); no UI stack | **Strong temporal correlation**, not yet causal; must be bounded |
| H5 | Per-frame PTY resizing during the close plus full-history reflow caused the visible ragged update | Daemon log columns 60/128/59/85/69 and `changed=1` per reflow | **Confirmed** for the animation defect; **likely contributor** to surface pressure |
| H6 | A synchronous daemon request blocked the UI thread | `layout_sync_tick` uses blocking 5 s requests on the GPUI thread | **Confirmed architectural bug**; not the large `topology_max_ms` in this capture |
| H7 | The daemon read loop is head-of-line blocked by shell spawn | `CreateOrAttachPane` calls `spawn_pane` inline; captured 2.2 s bootstrap | **Confirmed architectural bug**; explains the 1–2 s clicks |
| H8 | A hidden modal/tooltip window swallowed input | One layer-3 144×83 window was present, but the main run loop was in the default mode; no menu-tracking stack | **Rejected as the primary cause**; keep in mind if it recurs |
| H9 | The closing card's frozen content + overflow clip is the whole problem | Card clip is intentional; the ragged reflow persists after the card fades | **Rejected as the whole cause**; it is a secondary visual effect |

#### 4.9.5 Fix A — Rex one-step target reflow + fade

This is the animation part the user asked for: Rex always splits into two equal parts, so the final
geometry is known **before** the first animated frame. Nexus already has the same truth in
`SplitTree` (final flexes and the divider span), so the PTY must follow the model rather than the
animating pixel rectangle.

1. **At `t = 0`, compute the final per-pane content width from the split tree.** Walk the tree with
   the final flexes and the current `tab_group_bounds` (the renderer uses the same winding and the
   same `SPLIT_DIVIDER_SPAN = 17`), subtract the constant card border/header chrome, and store
   `layout_target_content_width` on every affected `PaneView`.
2. **Use that target for the whole spring.** While the target is set, `sync_pty_dimensions` uses the
   target width instead of `timeline_list.viewport_bounds()`, bypasses the 40 ms debounce and the
   `pending_pty_dimensions` slot, and emits a single resize if it differs from
   `last_pty_dimensions`. The terminal therefore reflows once, on the first frame of the animation.
3. **Do not resize again at settle.** `set_layout_animating(false)` clears the target; the next
   authoritative measurement should equal it, so the settle flush is a no-op. The `columns` log for
   a split/close must contain exactly one value per pane, at the start.
4. **Keep the fade as the only visible motion of the new/removed card.** The new pane already starts
   at `pane_opacity = 0` and springs to 1 with `focus_config`; the closing pane fades through
   `pane_close_opacity` and `close_config`. No extra opacity path is needed, but the target reflow
   must land before that fade starts so the first visible frame already has the final wrap.
5. **For close, compute the post-removal geometry, not the zero-slot frame.** Clone the tree after
   `begin_close`, call `remove` on the clone, and compute survivor widths from the clone. The
   closing pane gets no target and keeps its frozen content; survivors reflow once to their final
   width while their cards expand. This preserves the ADR-0070 single layout truth.
6. **Vertical axis.** The same model gives a target height, but the terminal viewport excludes the
   native composer. Either subtract the measured footer height from the target card height before
   publishing the target rows, or keep the current live/debounced row path for vertical-only changes
   until that measurement is available. The width/columns path is the user-visible Rex gap and must
   be exact first.
7. **Never send intermediate sizes.** A resize during the spring is a bug under this model: it
   reflows 202 completed blocks and broadcasts a full frame for a width that will not survive the
   animation. The target is the only legal value between the click and the settle.

Acceptance:

- Split open/close logs exactly one `reflowed completed block outputs … columns=N` per pane at the
  start of the motion; no column change after the first spring frame.
- `set_layout_animating(false)` emits no `resize.resize` and `pending_pty_dimensions` is `None`.
- A real 3-pane close shows the survivor text already at its final wrap while the closing card
  fades, and no text/track shift after the card disappears.
- `reduce_motion` applies the target immediately and skips the fade.
- Pure tests: target width for a binary split, a three-child equal share, nested horizontal axes,
  and a post-removal clone; `sync_pty_dimensions` in target mode calls the resize handle once and
  ignores viewport changes in between.

#### 4.9.6 Fix B — no blocking on the GPUI thread and no daemon head-of-line blocking

The two-minute event is not yet explained by code, but the audit found two unambiguously
architecture-level blocking paths that must be removed in this iteration:

1. **`layout_sync_tick` must not perform a blocking RPC on the UI thread.** It calls
   `client.layout()` / `client.mutate_layout_batch()` with 5 s timeouts. Move the request to a
   background executor with an in-flight flag and a latest-wins pending request; apply the returned
   `LayoutResult` through `this.update_in(...)`. While a request is in flight, the next tick only
   records that the local topology changed; it never waits and never queues a second blocking call.
   The daemon remains authoritative and conflict handling stays the same.
2. **The daemon read loop must stay a read loop.** `CreateOrAttachPane` currently calls
   `spawn_pane` inline (PTY open + shell bootstrap) and `WaitPane` sleeps in the same client thread.
   A 2.2 s Powerlevel10k startup therefore delays every later `Resize`, `MutateLayout` and
   `ClosePane` on that connection. Spawn in a worker and reply with `PaneAttached` when ready;
   implement `WaitPane` as a condition-variable wait off the read thread (or a per-request worker
   with a deadline). `ClosePane` must never queue behind a shell spawn.
3. **The client request path is already non-blocking for input/resize** (`try_send` + latest-wins).
   The remaining blocking calls are layout, status/list and wait; only layout is on the hot UI path.
   Add a `try_request`/async variant and use it for the mirror.
4. **No file IO or remote inspection on the UI thread.** The topology save already has a coalescing
   writer; keep it that way. `RemoteHostStore::open_default()` and `ssh` checks belong to the
   helper thread only (see §4.9.7).
5. **Skip mirror work during a split/close spring.** A layout batch is not needed while the user is
   dragging a divider or while the split springs move; coalesce it for the settled frame. This is a
   second-order improvement, but it removes the last reason for the UI to touch the daemon during
   motion.

#### 4.9.7 Fix C — bound the remote-helper updater

`spawn_remote_helper_updater` is already on a named thread and sleeps 20 s before its first pass,
but the pass itself is unbounded: `ssh` has no `BatchMode`, no `ConnectTimeout`, no per-command
deadline, and no overall cycle budget. In the captured run it was the only operation still active
when the UI recovered. Bounds to add:

- `-o BatchMode=yes -o ConnectTimeout=5 -o ServerAliveInterval=5 -o ServerAliveCountMax=2
  -o RequestTTY=no` and a hard `Command::output` deadline (kill the child after e.g. 20 s).
- A per-host deadline and a per-cycle budget; on timeout, log `timed_out=true` and continue to the
  next host. Never retry inside the cycle.
- A cancellation flag checked between hosts and before/after the child; the app quit path must be
  able to stop the updater without waiting for SSH.
- Log `started_at`, `duration_ms`, `host`, `endpoint` and `outcome` for every host, so the next
  freeze can be correlated with the exact window.
- Keep it off the UI thread and off any mutex used by rendering; do not open a modal credential
  prompt from a GUI app (BatchMode makes an unavailable key a fast error).

#### 4.9.8 Fix D — make the next freeze observable

The captured sample is only useful because the process was still alive. Add a small, permanent
forensics layer so the next event is diagnosable without the user racing to `sample`:

- **UI heartbeat.** A background watchdog compares the last `Render`/`on_next_frame` timestamp with
  the wall clock; after 250 ms it logs `ui_stall` with the duration and the last known operation
  name, and after 1 s it emits a second marker. This distinguishes “idle” from “not scheduled”.
- **Long-operation guard.** Log every UI-thread operation over 16 ms (layout mirror, config save,
  topology snapshot, file IO, font shaping spike) with its name and duration. The existing
  `background_metrics` is the model; extend it to a named `UiStallGuard` so the log has the culprit.
- **UI heartbeat (implemented).** A background watchdog compares the last painted frame with the
  wall clock. The threshold is 750 ms, above the roughly 500 ms cadence of an idle blinking cursor;
  a longer gap logs `ui_stall` with its duration, and a gap beyond 5 s is logged at debug because
  the window may simply be closed. This makes the next stall timestamped without touching the UI
  thread.
- **Long-operation guard.** The existing `WorkspaceBackgroundMetrics` already logs any topology
  pass over 25 ms on the interface thread. No second guard was added: the recording incident showed
  that the expensive work was outside the app, so another timer would only add noise.
- **App Nap / activity assertion (tested, then removed).** An `NSProcessInfo`
  `NSActivityUserInitiatedAllowingIdleSystemSleep` assertion was implemented and shipped in the
  first follow-up build. The next incident showed the app was painting every ~300 ms throughout the
  perceived freeze, and that the freeze ended when the system `screencapture` process exited. There
  was no App Nap log and no evidence the assertion helped; a lifetime power assertion is therefore
  removed again rather than kept as an unproven behavioural change.
- **Next-time system trace.** If a stall recurs with an idle main thread, inspect `screencapture` /
  `screencaptureui` / `replayd` and `SCStreamErrorDomain` first, then
  `spindump`/`sample WindowServer`. A GPU/SkyLight or capture-pipeline stall leaves the app sample
  idle while the window is not being refreshed.

#### 4.9.9 Acceptance matrix for the follow-up

| Check | Expected result |
|---|---|
| Real 3-pane split open, 200-block history | one `columns` value per pane at t=0; divider slides ~180 ms; new pane fades; no post-settle text shift |
| Real horizontal close | survivor wraps once at t=0; closing card fades; no `128/85/69/59` sequence |
| Real vertical close | no row pin at settle; composer moves monotonically |
| 10× rapid `Split Right` → `Close` | click response < 16 ms; no daemon request waits behind shell spawn; no lost pane |
| Slow shell profile (2 s `.zshenv`) | layout/close/typing remain responsive while the new shell starts |
| Remote host configured and unreachable | each helper ssh command is capped at 20 s (upload 120 s); a pass starts no new host after 60 s; never on the UI thread |
| Main thread watchdog | no `ui_stall` longer than one frame during the matrix |
| `scripts/check.sh` + package verifier | green |

#### 4.9.10 Implemented follow-up (2026-12-11)

| Area | Change | Where |
|---|---|---|
| One-step target reflow | `PaneView` stores `layout_target_content_width`; `sync_pty_dimensions` uses it as the sole geometry while the split/close spring runs, keeps the row count stable, sends one resize and clears the pending debounce slot | `crates/nexus-ui/src/pane.rs` |
| Target computation | `target_leaf_content_widths` walks the final tree with the renderer's exact math (children area minus `SPLIT_DIVIDER_SPAN`, flex ratio, 2 px card border); `split_axis_child_widths` is the directly tested core | `crates/nexus-ui/src/workspace.rs` |
| Split open | publish the final root widths before `begin_pane_layout_animation`; a vertical split publishes unchanged widths (no-op) | `apply_split_outcome`, `publish_split_target_widths` |
| Horizontal close | clone the tree after `begin_close`, remove the closing leaf on the clone, publish survivor widths and defer PTY; the closing pane keeps frozen content and no target | `close_focused_pane` |
| Vertical close | no width target; keeps the live debounced row path so the composer moves monotonically | `close_focused_pane` |
| Maximize restore | publish the full-tree widths before the restore spring | `toggle_maximize_pane` |
| Diagnostics | debug line when the published target differs from the settled viewport by >0.5 px, so the chrome constant can be validated in a real run | `PaneView::set_layout_animating` |
| Layout mirror | every `GetLayout` / `MutateLayoutBatch` runs on the background executor; the GPUI thread never waits for the daemon, queued revision events stay in the channel while a reply is in flight, and the reply is applied with `update_in` | `layout_sync_tick`, `begin_layout_fetch`, `begin_layout_mutation` |
| Daemon head-of-line | `CreateOrAttachPane` and `WaitPane` are queued to an 8-thread worker pool; the per-client read loop keeps serving resize/input/close; `WaitPane` waits on a pane exit condvar instead of a 50 ms poll; pane spawns are serialized per key | `crates/nexus-daemon/src/main.rs` |
| Remote helper | `BatchMode`, `RequestTTY=no`, `ConnectTimeout=10`, `ServerAliveInterval=5/CountMax=2`; per-command cap 20 s; per-pass start budget 60 s; every host logs `duration_ms` and outcome | `crates/nexus-client/src/remote.rs` |
| Freeze forensics | every painted frame updates a relaxed heartbeat; a named watchdog logs `ui_stall` after 750 ms without a frame. An App Nap activity assertion was tried in the first follow-up build and removed after the next incident showed the app was painting; see §4.9.11 | `crates/nexus-ui/src/heartbeat.rs` |

Tests added: `split_axis_child_widths_match_the_renderer_flex_contract` (binary, three-child, nested
axis, zero closing slot) and `split_axis_child_widths_use_the_post_removal_equal_share`. Full
`scripts/check.sh` (all features, clippy `-D warnings`, workspace tests) passed; daemon lifecycle
integration tests passed against the real worker-pool daemon.

Still requires a real frame recording: a horizontal split open/close with 200+ blocks to confirm the
`columns` log contains exactly one value per pane and that no `ui_stall` line appears.

The architectural decision is recorded in `docs/adr/0073-settled-split-target-and-nonblocking-daemon.md`
(it supersedes ADR-0070's debounced-close consequence for the horizontal axis).

#### 4.9.11 Second incident: window recording, not an app deadlock (2026-12-11 00:44–00:51)

The rebuilt build 332 froze again while the user was trying to record the window. The evidence was
captured live in `tmp/hang-iter163b-005120/` and points at the macOS window-capture pipeline.

What the app did:

- PID 82767 stayed alive for the whole incident; `sample` at 00:51:21 shows 4114/4121 main-thread
  samples in `_DPSBlockUntilNextEventMatchingListInMode` → `mach_msg2_trap`, and every worker in a
  normal wait (`nexus-helper-updater` was in `nanosleep`, the daemon reader in `recvfrom`). There was
  no lock wait and no render-thread stack.
- The heartbeat logged only short gaps (250–350 ms, all below a cursor-blink cadence) and no gap
  above 700 ms. The app was painting throughout the perceived freeze.
- `CGWindowList` at capture time shows the main window (960×601) as `onscreen=false` because the
  user had already switched back to the reporting app. The four panes and their sessions were
  present in `open-sessions.json`, `layout.json`, `history.sqlite3` and `output.sqlite3`.

What the system did:

| Time (UTC) | Event |
|---|---|
| 21:49:59 | `launchd` spawned a second `nexus-terminal` (pid 4992) because a new instance was opened; it asked `launchctl` to boot out the old daemon job and then forwarded to the running window |
| 21:50:42–21:50:50 | `screencapture` (pid 5537) recorded windowID 52286 for 7.9 s |
| 21:51:01–21:51:15 | `screencapture` (pid 5745) recorded windowID 70409 — the current 960×601 Nexus window — for 14.3 s |
| 21:51:15.768 | recording finished; `SCStream` deallocated and the `screencapture` process exited |
| 21:51:19 | the app log resumed its normal performance sample; the UI was responsive again |

A later controlled attempt from this session failed with
`SCStreamErrorDomain Code=-3801` ("the user declined the conditions for capturing the app, window or
display"), and `screencaptureui` logged
`-[NSWindow makeKeyWindow] called on ToolbarWindow ... returned NO from -[NSWindow canBecomeKeyWindow]`.
That is the macOS 26/27 screen-capture consent/toolbar path, not a GPUI call.

Verdict:

- **Not** a GPUI deadlock, an App Nap event or a daemon head-of-line block. The app thread state,
  heartbeat and data tree were healthy while the window was being captured.
- The freeze is tied to `ScreenCaptureKit` window capture of this GPU-rendered window: the recording
  process is created, captures, and exits; the perceived freeze ends in the same few seconds. The
  capture consent/terms dialog can also fail with `-3801` and is presented outside the app.
- App-side mitigation is limited: GPUI configures a `CAMetalLayer` with `maximumDrawableCount = 3`
  and `allowsNextDrawableTimeout = false`; if the capture pipeline holds drawables, GPUI skips
  presentation and the last frame stays on screen while the app keeps running. That would explain
  the "sometimes records, sometimes freezes" pattern, but it is not proven for this incident and is
  a third-party renderer property, not something to fork for this iteration.
- Simple app-side fixes: raise the heartbeat threshold above the cursor-blink cadence (done), keep
  the frame/data evidence, and use display recording (`screencapture -v -D1` or the full-screen
  picker) as the workaround for demos. Window capture should be retried only after the consent
  dialog has been accepted and the toolbar is key.

The App Nap activity assertion added in §4.9.10 was removed again: the app was painting during the
freeze, no App Nap log exists, and a lifetime power assertion is not justified without evidence.

#### 4.9.12 Header controls fade with focus (2026-12-11 04:20)

A Rex comparison found one remaining chrome pop in the split/close flow: the right-side pane header
controls (split right/down, float, maximize, close) switched between their active and inactive
opacity in one frame, and the whole block was mounted/unmounted by a boolean. The left title already
dimmed through `pane_opacity`, so the controls visually disagreed with it.

The controls now own a per-pane `SpringValue` (`pane_controls_opacity`) with target `1.0` while the
pane is active or hovered and `0.0` otherwise, using the same `focus_config` as the title. The block
stays mounted while the spring is above `0.001`, so:

- a split that moves focus to the new leaf fades the old pane's buttons out instead of popping them;
- a close that gives focus to a survivor fades that survivor's buttons in;
- ordinary hover still reveals the buttons, but through the same fade.

The state is dropped with `pane_opacity` when a close finalizes or a lone leaf closes. No layout or
PTY contract changes: the header slot keeps its height, only paint opacity animates.

#### 4.9.13 Header layout is one step, like the terminal content (2026-12-11 04:50)

Split motion already reflows the terminal once at `t = 0` and clips the moving card, but the pane
header still read the live `pane_bounds` width on every spring frame. That re-ran `pane_header_fit`
and the text ellipsis for the name and path each frame, so chips appeared/disappeared and the path
rewrapped during the motion instead of changing once.

The header now follows the reference timing: **content first, chrome last.** At motion start
`freeze_pane_header_widths` snapshots the pre-motion view width of every pane that already painted.
`render_pane_card` passes that width as the header's frozen width, so the header is laid out once
at its old size and merely clipped by the moving card for the whole animation — no chips toggle at
intermediate widths. `finish_pane_layout_animation` drops the snapshot, so the header re-lays out
once at the settled width. The terminal content reflowed at `t = 0`, the header changes at the end.

A pane created by a split has no pre-motion bounds; it renders at its final width while it fades
in. Vertical motion publishes no width target because the width does not change, but the frozen
header is still harmless there.

## 5. Work plan

- [x] Read the close path and the previous Rex notes.
- [x] Capture the three screenshots and the user's frame order.
- [x] Name the two geometry states and the axis-dependent row step.
- [x] Write the fix options and acceptance criteria.
- [x] Choose the split-close approach: Option B + live survivor reflow (smaller local change
  than the overlay, same visible result for the post-settle step).
- [x] Implement the split-close fix, add the tests above, run `scripts/check.sh` (see §8.2).
- [ ] Animated tab-mode switch — deferred to a follow-up: it needs the chrome spring and a
  pointer/focus owner, and is independent of the close fix.
- [ ] Tab chrome show/hide — deferred until the trigger/product decision exists.
- [ ] Package once, record a vertical middle-close and a tab-mode switch at 120 fps, compare with
  Rex.
- [x] Capture the build-332 freeze, its main-thread/daemon samples and the live data tree (§4.9).
- [x] Write the Rex one-step target-reflow design and the blocking-IPC audit (§4.9.5–§4.9.7).
- [x] Implement `layout_target_content_width` on `PaneView` and the target width computation in
  `WorkspaceView`; remove the settle flush and the live close resize (§4.9.10).
- [x] Move `layout_sync_tick` off the GPUI thread; make daemon `CreateOrAttachPane`/`WaitPane`
  non-blocking for the client read loop (§4.9.10).
- [x] Bound the remote-helper SSH pass and add the UI heartbeat/App Nap assertion (§4.9.10).
- [x] Diagnose the second freeze while recording a window; record that it is the macOS capture
  pipeline, not an app deadlock, and remove the unproven App Nap assertion (§4.9.11).
- [ ] Record a real horizontal split/close with 200+ blocks and confirm one `columns` value per
  pane, no settle resize and no `ui_stall`.
- [ ] Update `CHANGELOG.md` and write the iteration report.

## 6. Decisions, risks, must-not-break

Decision pending: Option A vs Option B for the split close (recommendation: A). The tab-chrome
items below already have a feasibility verdict.

### 6.1 Option A — recommended: Rex-style closing overlay

Matches `tmp/rec145-3.md` §1.2 and removes the second layout state entirely.

1. On close, capture the closing pane's last painted visual (or render its entity once into an
   absolute overlay) and its screen `Bounds`.
2. **Remove the leaf from the split tree immediately.** Seed the survivors' springs from the
   pre-close flexes (the current `PaneCloseOutcome::previous_flexes`) and set their targets to the
   post-removal equal shares. The divider exists at its final 17 px from the first frame; there is
   no zero slot to remove later.
3. Draw the captured pane in an absolute overlay above the tree; animate only `opacity 1 → 0` and a
   small inward inset (8–12 px) for 160–180 ms. Do not shrink a live/frozen PTY to 0 px.
4. Terminate the closing session in the background at click time (the overlay is a snapshot); keep
   the survivors' terminals live.
5. Terminal geometry for the survivors: either reflow the grid live inside the animated bounds (as
   Rex does) or debounce the PTY resize to 16–32 ms **during** the animation instead of deferring
   one flush to the settle frame. Keep `rows` changes on whole-row boundaries, but do not pin the
   list height only on the last frame: the pin/pop is the visible composer jump.

This makes the animation one continuous surface: card, content and gap move together, and the only
event after the motion is the overlay's removal (which is invisible because it is already at
opacity 0).

### 6.2 Option B — minimal patch, keeps the current architecture

1. Fix the divider accounting for interior closes: keep the divider **before** the closing child
   (it becomes the survivors' gap) and collapse only the divider **after** it; when the closing
   child is the last one, collapse the divider before it instead. This needs the child count (or a
   `closing_is_last` flag) in `closing_divider_factor`.
2. Make the last animated frame identical to the post-removal layout: compute the survivors' final
   flexes/dividers at `begin_close` (they already are) and ensure the frame that removes the leaf
   does not render state A; or remove the leaf one frame earlier and let the overlay/card fade cover
   the transition.
3. Handle the vertical row change explicitly: keep the list at a whole-row height during the
   animation as well, or animate the last fractional row, and avoid a second PTY flush plus snap
   after the motion. Do not re-pin the height on the settle frame only.

Option B removes the visible 17 px pop but still clips the closing card's bottom row and still has a
PTY/row step at the end unless step 3 is done; it is a stopgap, not the Rex look.

### 6.3 Must not break

- Horizontal split open/close, drag-resize, maximize/restore, floating panes.
- Mid-animation retarget (close during open) must keep spring position/velocity.
- `reduce_motion`: the overlay must disappear immediately, and the divider/flex must land without an
  animation.
- The closing pane's session must still terminate and its per-pane state must be dropped.
- Tests that pin the current divider behavior must be updated with the new expectation (the existing
  `closing_dividers_collapse_with_the_closing_child` asserts the interior gap collapses, which is the
  bug).

### 6.4 Animated tab chrome: show/hide and horizontal ↔ vertical switch (new scope)

The user also asked for the tab chrome to move like Rex: the top tab strip (horizontal mode) or
the side rail (vertical mode) should appear/disappear smoothly, and switching between the two tab
modes should be animated instead of the current instant branch. This is recorded here as a design
and feasibility section; no code was written.

#### Current state

- `toggle_vertical_tabs_action` flips `config.appearance.vertical_tabs` and saves it. The next
  frame takes the other branch in the render function: the top bar is replaced by the rail and the
  content container changes from `[top bar][content]` to `[rail][content]`. There is no spring, no
  fade and no size interpolation: the top strip disappears, the rail appears at its full width and
  the pane content jumps by the bar height / rail width. The pane PTY is resized by the normal
  40 ms debounce, so the jump has a second stage as well.
- The horizontal strip already animates per-tab widths (`split_config`) and opacities
  (`focus_config`); the vertical rail does not animate its width, and neither representation has a
  show/hide transition.
- There is no separate “hide the tab bar” action or auto-hide rule today; only the mode switch
  removes the top strip. Rex-style auto-hide therefore needs a product decision first.

#### Proposed transition shape (feasible now: medium)

Add one workspace-level spring `tab_chrome_mix: SpringValue`:

- `0.0` = horizontal top bar, `1.0` = vertical rail.
- Target changes on `toggle_vertical_tabs_action`; config is still the source of truth, the spring
  only animates presentation (same pattern as `split_motion`).
- Duration ~180–220 ms, critically damped (reuse `split_config`/`close_config`); `reduce_motion`
  lands immediately.
- Derive the layout from the spring each frame:
  - top bar height: `bar_height * (1 - mix)`, opacity `1 - mix`;
  - rail width: `rail_width * mix`, opacity `mix`;
  - the content container keeps its `flex_1` and its 10 px padding; its offset follows the chrome
    size automatically. Do not animate the content itself.
- Render both tab representations during the transition (they are cheap list/row builders) and
  cross-fade them. Only the representation with `mix < 0.5` (or the one whose opacity is above a
  threshold) owns pointer events and focus; the other is `pointer-events: none` / not interactive.
  Avoid duplicating the tab entities/state: both views read the same `self.tabs`.
- The pane content width/height changes during the transition. For smoothness, resize the PTY with
  the existing 16–32 ms debounce **during** the animation (the rec145-3 recommendation), not with
  the deferred-at-settle path that causes the split-close jerk. If that turns out to churn shells,
  the fallback is to keep the terminal grid and let the card clip, then flush once when `mix`
  reaches 0/1 — but that reintroduces a small final step; prefer the debounced live path.
- The native window drag regions and the macOS traffic lights must not move with the animation:
  keep a fixed-height transparent titlebar band and let only the visual tab content fade/slide. The
  rail's 28 px traffic-light inset already exists; while the chrome is between modes, keep the
  larger of the two insets so the lights never overlap a pill.

Show/hide of the panel (either mode) can reuse the same spring:

- horizontal: animate the top bar height `bar_height → 0` and the content offset; the strip content
  fades/translates up by ~8 px; on show, reverse.
- vertical: animate the rail width `rail_width → 0`; the rail content fades/translates left by
  ~8 px; the content expands into the freed width.
- Because the chrome is chrome, its removal must not recreate panes or focus; only the container
  height/width changes. Keep a persistent hit-test-free drag strip at the top of the window (macOS
  titlebar) so the window remains draggable when the strip is hidden.
- Trigger: this is the open product question. Candidates: the existing “Toggle Vertical Tabs”
  command plus a new “Toggle Tab Bar”; auto-hide with a single tab; hide on fullscreen/zen mode.
  Recommendation: implement the **mode switch** first (no new product state), then add a separate
  hide/show command with persisted `appearance` state only after the trigger and default are
  agreed.

#### Verdicts

| Item | Verdict | Why |
|---|---|---|
| Animated horizontal ↔ vertical mode switch (chrome cross-fade + height/width interpolation) | **Feasible now, recommended after the split-close fix** | Reuses the existing spring helper and per-tab springs; no new data model; one new presentation spring and a cross-fade |
| Animated show/hide of the tab chrome as a *feature* (top strip or rail) | **Animation is easy; feature needs a product decision** | There is no trigger/state today (only the mode switch). Decide the trigger, default, persistence, fullscreen behaviour and keyboard command first |
| Full Rex-style “morph” (the same pills fly from the top strip into the rail, rows re-flow individually) | **Needs design; not recommended yet** | The two representations have different geometry (40 px strip vs 28 px rows, horizontal scroll vs vertical scroll). A true morph needs shared item identity, per-item FLIP and hit-test remapping; the cross-fade is 90% of the perceived smoothness at a fraction of the risk |
| Auto-hide on single tab / on idle | **Needs design; not recommended yet** | Changes discoverability and window-drag behaviour; must be opt-in and must not hide the only affordance for creating a tab |

#### Acceptance criteria (when implemented)

- No frame shows both chrome widths at full size or neither: the sum of the top-strip height and
  rail width follows the spring monotonically; the pane content offset follows it without a jump.
- One pointer/focus owner at every frame; no double tab hit targets.
- Tab open/close animations still run while the chrome moves.
- PTY resize during the switch is debounced and the last frame has no separate reflow step (the
  same rule as the split close); no shell resize storm (< 1 resize per 16 ms).
- `reduce_motion` switches instantly.
- The macOS traffic lights and the window drag area stay usable throughout.
- Horizontal and vertical directions are symmetric: switching back retraces the same curve.
- Config persistence survives a restart; the animation does not write config every frame.

### 6.5 Risks

- The closing snapshot/overlay must survive the pixel path used by the live terminal; a captured
  texture or a re-rendered entity both have ownership and cost questions.
- A debounced PTY resize during the animation sends several `ioctl`s per close; a deferred flush
  sends one but reintroduces a small step. Choose one and measure the shell churn.
- The tab-chrome cross-fade duplicates the two tab representations for ~200 ms; pointer/focus
  ownership and the macOS titlebar drag band are the fragile parts.
- A second close during the animation must retarget, not reset; the existing spring helper supports
  it, but the overlay and divider bookkeeping must too.

## 7. Open questions

- **Option choice.** A is the Rex look and removes the second step by construction; B is smaller but
  keeps the clipping and a possible PTY/row step. Recommendation: A, with the PTY debounce from
  `rec145-3.md` §3.2.
- **Overlay source.** Render the closing pane entity into the overlay (keeps the exact last frame,
  but the entity is removed later) or capture a painted snapshot (cheaper, but needs a texture/read
  path). The current `content_size` freeze is not enough for an overlay.
- **Survivor reflow during the animation.** Applying the PTY resize at 16–32 ms gives a live reflow
  like Rex but sends several `ioctl`s; the current deferred flush sends one but causes the step. The
  user's priority is smoothness, so live/debounced is the better default.
- **Rows vs columns.** If only `cols` changes (horizontal), the current deferred flush is already
  invisible; keep the optimized path for that axis and use the debounced path only when `rows`
  changes.
- **Tab chrome trigger.** Is the request only the horizontal ↔ vertical switch (which already
  hides/shows the top strip), or also a separate “hide the tab bar” command? The animation is the
  same; the trigger, default and persistence are the product decision.
- **Cross-fade vs morph.** Confirm that a cross-fade of two tab representations with a moving
  container is enough; a per-pill morph is a separate, larger project.
- **Titlebar drag.** While the top strip height animates, the macOS window-drag band must stay at a
  fixed height. The visual strip can fade independently of the hit area; confirm this does not
  affect the traffic-light positions.

## 8. Verification log

### 8.1 Planned checks (not run)

No code was changed, so every row below is `not run`. When the fix is implemented, fill the result
and notes:

| Check | Result | Notes (what it proves) |
|---|---|---|
| Unit: `closing_divider_factor` for first/middle/last child | not run | The survivors' gap is not collapsed and re-inserted; the trailing gap still collapses for the last child |
| Unit: `SplitTree::begin_close` + `remove` | not run | The flex vector after `remove` equals the close target; no extra equalization step |
| Layout test (workspace, headless): render the settle frame and the next frame | not run | Child bounds and divider spans are identical; no 17 px pop |
| Pane test: `set_layout_animating(false)` | not run | The deferred `rows` change does not produce a second distinct list height (or the step is within one row and covered by the overlay) |
| Manual recording of a middle close in a 3-pane vertical split | not run | Frame-by-frame: one continuous motion, no post-settle shift; the composer moves monotonically |
| Same for a horizontal middle close | not run | Parity: at least as smooth as today |
| `reduce_motion` on | not run | All changes land in one frame, no overlay trail |
| Manual: horizontal → vertical → horizontal switch | not run | Chrome width/height and content offset follow one curve; no double interaction; no second-stage PTY step |
| Manual: show/hide the tab chrome (once the trigger exists) | not run | The content expands into the freed space; the window drag strip and traffic lights stay usable; `reduce_motion` is instant |
| `scripts/check.sh` | not run | Full gate |

Suggested instrumentation for the trace (temporary, removed before the commit): log at close start
and per settle frame `split_id`, `axis`, `index`, `start_flex`, survivor weights, divider factors,
`pane_bounds` per pane, `pending_pty_dimensions` vs `last_pty_dimensions`, `rows`, `row_snap_passes`,
and a frame timestamp. Then compare the last animated frame with the next one.

### 8.2 Executed checks

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-10 09:04–09:05 | — (screenshots only) | not run | `tmp/ani-v-1.png`…`ani-v-3.png`; research iteration, no build |
| 2026-12-10 20:40 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh check -p nexus-ui` | passed | Compiles with the new flags, cache and title rule |
| 2026-12-10 20:42 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-ui --lib closing_dividers` | passed | `closing_dividers_leave_the_survivors_gap_in_place` |
| 2026-12-10 20:43 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-ui --lib tab_title` | passed | 5 tests, including `tab_title_ellipsis_fits_the_measured_box` |
| 2026-12-10 20:44 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets` | passed | No warnings |
| 2026-12-10 20:45 | `python3 scripts/static-validate.py` | passed | 128979 files; iteration-151 chrome markers intact |
| 2026-12-10 20:47 | `scripts/check.sh` | passed | `CHECK_EXIT=0` |
| 2026-12-10 20:52 | `python3 scripts/visual_test.py --action split-down … close-pane` | failed | The debug app rendered but the harness could not attach to an on-screen window; app-render frames were static, so the close motion could not be captured. Code/tests only; manual recording remains. |
| 2026-12-10 21:05 | `./scripts/package-macos.sh` | passed | `PACKAGE_EXIT=0`; build 0.1.159 (329); 19 verifier checks; no Cactus prompt |
| 2026-12-10 22:10 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-ui --lib split_tree` | passed | 11 tests, including the three divider-boundary regressions |
| 2026-12-10 22:12 | `python3 scripts/visual_test.py … --action split-down` with `seq 1 30` | passed | `tmp/visual-163-fix2`: line 30 stays visible on the animated frames and the settled frame; no post-settle shift |
| 2026-12-10 23:05 | `python3 scripts/visual_test.py … --input drag:480,282,480,430` | passed | `tmp/visual-163-drag5`: divider moved down, no panic; exact pointer fraction pinned by the unit test |
| 2026-12-10 22:20 | `scripts/check.sh` | failed | Static validator still required the removed `timeline_row_viewport` / `terminal_scene_row_clip` markers; updated to the ADR-0071 markers and re-run below |
| 2026-12-10 23:24 | `scripts/check.sh` | passed | `CHECK_EXIT=0` after the live viewport, bottom air, boundary payload, pointer mapping and dead-flag removal (`tmp/check-163-polish6.log`) |
| 2026-12-10 23:52 | `./scripts/package-macos.sh` | passed | `PACKAGE_EXIT=0`; build 0.1.159 (330); 19 verifier checks; no Cactus prompt |
| 2026-12-11 00:15 | `sample 67144 5` / `sample 67161 5`, `lsof`, `ps -M`, data-tree copy | captured | Build 332 freeze at ~00:15; main thread idle in `nextEventMatchingMask`, daemon reader idle, no mutex wait; artifacts in `tmp/hang-ah4-001513/` |
| 2026-12-11 00:16 | `CGWindowListCopyWindowInfo`, `lsappinfo` | captured | Main window 72096, layer 0, onscreen, 960×601; full record is a normal `Foreground` app |
| 2026-12-11 00:18 | app/daemon log correlation | captured | Unfreeze coincides with `remote helper update … ssh root@203.0.113.10 failed` at `21:18:00`; daemon log shows reflows 60/128/59/85/69 at `21:12:03–21:12:21` |
| 2026-12-11 00:25 | document update | done | §4.9 records symptoms, evidence, hypotheses and the target-reflow / non-blocking-IPC design |
| 2026-12-11 01:05 | `cargo clippy -p nexus-ui -p nexus-daemon -p nexus-client -p nexus-app --all-targets` | passed | No warnings after the target reflow, background layout mirror, daemon worker pool, helper bounds and heartbeat |
| 2026-12-11 01:15 | `cargo test -p nexus-ui --lib` | passed | 287 tests, including the two new `split_axis_child_widths_*` tests |
| 2026-12-11 01:20 | `cargo test -p nexus-daemon --tests` | passed | Layout unit tests + 7 real-daemon lifecycle tests (spawn, reattach, close, idle timeout) with the worker pool |
| 2026-12-11 02:00 | `scripts/check.sh` | passed | `CHECK_EXIT=0` for all features: static validators, fmt, clippy `-D warnings`, workspace tests; log `tmp/check-iter163-followup.log` |
| 2026-12-11 00:51 | `sample`, `ps -M`, `lsof`, data-tree copy, `CGWindowList`, `log show` | captured | Second incident in `tmp/hang-iter163b-005120/`; app main thread idle, all panes/sessions intact, main window offscreen after the user switched away |
| 2026-12-11 00:52 | system-log correlation (`screencapture`, `tccd`, `replayd`, `WindowServer`) | captured | Two window recordings captured the Nexus window (52286 for 7.9 s; 70409 for 14.3 s); the app log resumes when `screencapture` exits at 21:51:15.768; later controlled attempt failed with `SCStreamErrorDomain -3801` |
| 2026-12-11 00:56 | controlled `screencapture -v -l72363 -V8` | failed | `SCStreamErrorDomain -3801`: the capture consent/terms dialog was declined or not key; confirms the OS consent path is involved |
| 2026-12-11 02:40 | `cargo clippy -p nexus-app -p nexus-ui --all-targets` | passed | No warnings after removing the unproven App Nap assertion and raising the heartbeat threshold |
| 2026-12-11 02:45 | `scripts/check.sh` | passed | `CHECK_EXIT=0` for all features; log `tmp/check-iter163-followup2.log` |
| 2026-12-11 02:48 | `./scripts/package-macos.sh` | passed | `PACKAGE_EXIT=0`; build 0.1.159 (332) rebuilt without the App Nap assertion; 19 verifier checks |
| 2026-12-11 04:25 | `scripts/check.sh` | passed | `CHECK_EXIT=0` after the header-control fade; log `tmp/check-iter163-followup3.log` |

## 9. Step log

- 2026-12-10 09:30 — Read the close path (`begin_close`, `close_focused_pane`,
  `render_split_node`, `finish_pane_layout_animation`, `set_layout_animating`, the row viewport
  helpers) and the earlier Rex notes in `tmp/rec145-3.md`.
- 2026-12-10 09:40 — Reconstructed the sequence from the user's clarification (animation 1→2, jerk
  2→3) and identified the two geometry states and the vertical-only row pin.
- 2026-12-10 09:45 — Wrote this document. Next: choose Option A/B, then implement and record.
- 2026-12-10 10:05 — Added the tab-chrome scope: animated mode switch, show/hide, feasibility and
  verdicts (§6.4); no code changed.
- 2026-12-10 10:25 — Restructured this worklog to the nine mandatory iteration sections; content
  preserved, internal references renumbered.
- 2026-12-10 20:35 — Field check of the iteration-162 daemon update: the installed daemon binary
  mtime is 20:39:32 and the running daemon started at 20:39:54, i.e. after the package, so it is
  fresh and correctly not retired. `daemon.json` records `started_at_unix_ms`; the daemon log has
  no retirement line. The client/server update path works on the installed build.
- 2026-12-10 22:00 — Reviewed `tmp/n163-ani2.mov` and `tmp/n163-crash.md`. Measured the overlay
  clip against the live list bottom, removed the row-quantized second height (ADR-0071), added
  half a row of composer air, and fixed the divider boundary index + stale-payload guard.
- 2026-12-11 00:15 — The user reported a live two-minute UI freeze on build 332 while recording the
  horizontal split. Captured both process samples, thread states, the open data tree, window
  records and logs before the app exited. The app main thread was idle in the AppKit event wait,
  so this was not a classic mutex deadlock; the daemon log shows the late resize storm
  (columns 60/128/59/85/69), and the unfreeze coincides with the unbounded remote-helper SSH
  attempt ending at `21:18:00`.
- 2026-12-11 00:25 — Wrote §4.9: evidence, hypothesis table, the Rex one-step target-reflow design
  (target width from the final split tree at t=0; one resize; fade only), the UI-thread/daemon
  head-of-line audit, bounded remote-helper rules and the UI-stall watchdog plan.
- 2026-12-11 02:00 — Implemented §4.9.10: tree-derived target widths for split open, horizontal
  close (post-removal clone), vertical no-op and maximize restore; one target resize with stable
  rows; background-executor layout mirror; daemon slow-request worker pool plus condvar wait;
  bounded SSH options and per-cycle budget; UI heartbeat and `NSProcessInfo` activity assertion
  (the assertion was later removed in the same iteration; see §4.9.11).
  `scripts/check.sh` is green.
- 2026-12-11 00:45–00:56 — Captured the second freeze live. The app was healthy (idle main thread,
  all workers waiting, no >700 ms frame gap), and the freeze ended when the system `screencapture`
  process exited; two window recordings of the Nexus window are in the system log, and a later
  controlled attempt failed with `SCStreamErrorDomain -3801` (capture consent). Raised the heartbeat
  threshold above the cursor-blink cadence and removed the App Nap assertion as unproven; recorded
  the finding as §4.9.11.
- 2026-12-11 04:20 — Added the header-control fade (§4.9.12): `pane_controls_opacity` springs the
  right-side buttons to zero when a split moves focus away and back to full when a close gives
  focus to a survivor; hover uses the same fade. The block is mounted while opacity is non-zero.
  Recorded as item 24 of the report follow-up.

### 9.1 References

- `crates/nexus-ui/src/workspace.rs`: `target_leaf_content_widths`, `split_axis_child_widths`,
  `publish_split_target_widths`, `apply_layout_target_widths`, `apply_split_outcome`,
  `close_focused_pane`, `toggle_maximize_pane`, `layout_sync_tick`, `begin_layout_fetch`,
  `begin_layout_mutation`.
- `crates/nexus-ui/src/pane.rs`: `layout_target_content_width`,
  `set_layout_target_content_width`, `sync_pty_dimensions`, `set_layout_animating`.
- `crates/nexus-ui/src/heartbeat.rs`: `note_ui_frame`, `spawn_ui_stall_watchdog`.
- `crates/nexus-daemon/src/main.rs`: `SlowRequest` worker pool, `dispatch_client_message`,
  `create_or_attach` spawn lock, `WaitPane` condvar, `exit_signal` notify.
- `crates/nexus-client/src/remote.rs`: `run_ssh`, `upload_remote_helper`,
  `remote_daemon_endpoint`, `spawn_remote_helper_updater`.
- `crates/nexus-ui/src/split_tree.rs:135-145, 309-348, 401-420, 482-530`
  (`PaneCloseOutcome`, `begin_close`, `remove`, `flexes_after_removal`, `closing_flex_targets`,
  `prepare_closing_leaf`).
- `crates/nexus-ui/src/motion.rs:17-25, 125-145` (`MAX_SPRING_STEP`, `close_config`).
- `tmp/rec145-3.md` §1.2 (Rex split state machine, `ClosingOverlay`), §3 (GPUI engineering rules:
  live `TerminalCanvas`, debounced PTY resize, motion ends when its job is done).
- `tmp/rec145.md` (earlier Rex comparison; less specific about the close).
- Evidence: `tmp/ani-v-1.png`, `tmp/ani-v-2.png`, `tmp/ani-v-3.png`, `tmp/hang-ah4-001513/`.
- Tab chrome: `crates/nexus-ui/src/workspace.rs:6689-6699, 12292-12410, 13012-13200, 20476-20514`;
  config `appearance.vertical_tabs` / `appearance.vertical_tabs_width` (see
  `crates/nexus-domain/src/config.rs`).
- `tmp/rec145-3.md` §3.2-§3.3 (live `TerminalCanvas`, debounced PTY resize during animation,
  motion ends when its job is done) and §0 (upper chrome direction).
