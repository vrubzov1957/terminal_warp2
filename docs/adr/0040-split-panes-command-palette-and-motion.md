# ADR 0040 — Split panes, command palette and the animated chrome policy

- **Status:** accepted (iteration 147)
- **Date:** 2026-12-07
- **Supersedes:** none
- **Related:** ADR 0038 (permission-free visual testing), ADR 0039 (libghostty-vt spike)

## Context

Iteration 146 de-risked the output engine. Iteration 147 is deliberately a UI-shell iteration:
it must run on the current `TerminalSurfaceHandle` and later on Ghostty without a rewrite. The
requested surface was a Rex-like shell: split panes, a `Cmd+P` command palette, no top-right
avatar, smooth motion, and a mascot that is off by default.

The repository had one pane per tab (`Tab { pane: Entity<PaneView>, ... }`) with ~48 reads of that
field. The tab title, cwd, close guard, persistence archive and mascot activity all assumed the
single pane, so splits were primarily a careful model migration.

## Decision

### 1. The split model is a recursive tree with stable flexes

`nexus-ui/src/split_tree.rs` owns:

```text
SplitNode::Leaf { pane_id, pane }
SplitNode::Axis { id, axis: Horizontal | Vertical, children: Vec<SplitNode>, flexes: Vec<f32> }
```

`SplitTree` also owns the focused `PaneId` and allocates ids monotonically. `Tab.group` is the
tree; `Tab.active_pane()` is the compatibility accessor used by tab-level operations (title,
cwd, draft, close guard). Tab aggregates (`has_running_job`, `requires_close_confirmation`,
`terminate_all_sessions`) walk every leaf.

The model never stores an animated ratio. `flexes` are the stable layout truth; animation lives in
`nexus-ui/src/motion.rs` as per-axis `SpringValue`s keyed by `(SplitId, child_index)`.
Dragging a divider writes flexes directly and drops the spring for that axis, so the next frame
starts exactly at the pointer.

### 2. Splits are local-tab-only in iteration 147

SSH and project-workspace tabs keep a single leaf. Their connection metadata, reconnect flow and
restore semantics are tab-level today; a split there needs per-leaf metadata and a separate
review. `Split Right/Down` on those tabs returns a status message instead of creating a broken
pane. The tree model already allows leaf metadata later.

### 3. Persistence is schema v3

`nexus-activity` adds:

- `PersistedPaneState` (kind, title, lineage, draft, snapshot) and `PersistedTabState.panes`;
- `PersistedSplitNode` (leaf indexes into `panes`, or an axis with flexes);
- `PersistedTabState.split` and `focused_pane`.

Older files have no `panes`/`split`/`focused_pane` and restore as the original single leaf. The
reader accepts any version ≤ 3; the writer normalizes to 3. Restore bounds tree depth to 16 and
uses the saved pane order for ids. An empty/invalid tree falls back to the single tab-level pane
state, so a corrupt tree cannot lose the archive.

### 4. Commands are one registry shared by the palette and the harness

`nexus-ui/src/actions.rs` exposes `CommandSpec { id, label, keywords, action }` and `COMMANDS`.
`dispatch_named_action` resolves an id through that registry first, then a small harness-only
set. The palette renders `COMMANDS`; a command cannot exist in one path and be missing in the
other. `Cmd+P` opens the palette; quick open moves to `Cmd+O`.

The palette is `gpui-component::command`, wrapped in a workspace overlay. `Settings` is a command
and still opens the existing settings tab; `Keyboard Shortcuts` and `Back to Terminal` replace the
removed avatar popup.

### 5. The top-right profile circle is removed

The `N` circle and its popup menu are deleted. The header keeps Hosts, fullscreen, side panel,
notifications and a compact `⌘` palette trigger. Header width math was adjusted to the new slot.

### 6. Motion is finite and retargetable

- Split ratios and pane focus use `SpringValue`, which keeps position and velocity when the target
  changes. `with_animation` is not used for split ratios because it restarts on retarget.
- The split spring is overdamped (`k=300`, `c=38`, `m=1`) so the two children approach the centre
  monotonically. A ~0.95 damping ratio let the divider cross the centre and come back, which read
  as two twitches at the end of the opening animation; a unit test now asserts no reversal.
- Frames are requested only while a spring is unsettled (or a closing overlay is fading). Idle
  windows request none. `reduced_motion` snaps every target immediately.
- The palette fades in over its first frames; new tabs fade from 0 to 1.

### 7. PTY geometry is coalesced, and deferred during a split spring

The pane rectangle animates every frame, but the shell must not receive a resize every frame.
`PaneView` keeps one geometry path:

- window drags and ordinary layout changes are coalesced to at most one material PTY/grid resize
  per 40 ms, with a trailing task so the final size is never lost;
- while a split/duplicate spring is moving, the workspace sets `layout_animating` on every leaf;
  geometry is queued and exactly one resize is applied 260 ms later when the spring has settled.

This is why the user sees the animated rectangle move smoothly and the text reflow at most a few
times during the transition (and once at the end), instead of a `zsh`/`p10k` redraw storm. True
per-frame text reflow is a property of the line-based `TerminalCanvas`/Ghostty work (ADR 0039),
not of resizing `alacritty_terminal` through `ioctl` at 120 Hz.

Closing a pane removes it from the tree immediately, terminates its session, and fades a
positioned overlay for ~170 ms; the neighbour takes the space underneath. The overlay never
squeezes a live PTY to zero.

### 8. The mascot is an opt-in Cargo feature

`nexus-ui` has `mascot = ["dep:nexus-mascot"]`; the dependency is optional. `nexus-app` forwards
`mascot = ["nexus-ui/mascot"]`. All mascot imports, fields, clock work, settings rows and header
slot are behind the feature or the runtime config. `MascotConfig::default().enabled = false`, so
even a feature-enabled build starts without the mascot. The default binary has no
`nexus-mascot` in its dependency graph and no mascot UI.

## Consequences

- `Tab.active_pane()` is a deliberate compatibility seam. Future per-leaf metadata (SSH, project,
  leaf titles) can move into `SplitNode::Leaf` without changing the renderer.
- The topology schema is now richer; the v2 → v3 path is one-way on write but lossless on read.
- Split animations are smooth without a per-frame reflow. If the output engine moves to Ghostty,
  the same model can reflow continuously by changing the pane's geometry consumer, not the tree.
- The divider drag uses a 3 px hit target inside a 6 px gap. A future polish pass can widen the
  invisible hitbox without moving the painted line.
- Tab close is still instant (the row is removed); only tab add/selection fade. A closing-tab
  overlay is a follow-up if the row removal becomes visually distracting.
