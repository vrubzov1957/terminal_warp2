# Roadmap: iterations 152–159 (after 151 + follow-up)

> The file name is historical: the roadmap now covers 152–159.
>
> **Document status: ACTIVE — 152 (`7c86022`), 153 (`f5758ee`, CI follow-ups `1864961`/`87d8c46`),
> 154 (Rex feel, `05c98c5`), 155 and 156 are closed; 156A (CLI, `eded8d6` + `0ea7afe`) is closed.
> 156B (tray) is planned; 156C-1 (lean model, daemon store), the 156C lifecycle/update stage
> (ADR-0055) and 156C-2 (GUI adoption, layout events, `nexus new|run|split`) are delivered; 156D
> (client-resolved terminal colors) is delivered
> (protocol 4, codec v2, manual migration); 157 (remote) is partially delivered (transport, install,
> CLI/GUI sessions, restore, three-attempt reconnect); 158 (cleanup) remains planned. 156E
> (desktop packaging) is delivered; 156F (cross-platform daemon/multiplexer parity) is planned and
> depends on 156E. 159 (interface polish, localization and interaction parity) is delivered on
> macOS and Windows, with floating-pane persistence deferred to 160-F, the Ghostty one-line matrix
> pending a prebuilt `libghostty-vt`, and localization coverage at 28/68 ids. See
> `nexus-terminal-iteration-159-report.md`.**
> Written 2026-12-07 after `f8f5d26` (151 + split follow-up); revalidated after 152 and 156A. Each
> iteration gets its own working document (152–159 exist, plus the 156A/B/C companions) and its own
> report/ADR. Dates are expressed as order and effort, not calendar promises; a gate that fails
> moves the iteration, it does not get skipped.
>
> **Execution order:** 159 is recommended before the remaining 158 cleanup pass, because 158 closes
> performance/cleanup budgets and those must be measured after the UI churn. The one overlap is
> 158-A (the Settings window host): 159 writes the new settings pages behind the `SettingsView`
> boundary, so 158-A is a move whether it runs before or after 159.

## 1. Where we are

Iteration 151 is closed. Iteration 152 is closed (`7c86022`) and iteration 153 is closed
(`f5758ee`, with the `macos-latest` and root-lockfile CI fixes in `1864961`/`87d8c46`): Ghostty is
the default in builds that link it, the alacritty fallback stays first-class, the differential corpus
and a macOS/Ubuntu/Windows CI matrix are the gate, and the benchmark tool records the engine and app
tables. Iteration 152 shipped kind-aware local/SSH/project
splits with homogeneous tabs, schema-3 restore, the relaunch harness, compact composer-attached
search, the full-width Hosts page, content-sized tab slots with a 1/2/6/12 test, four-pane equal
splits, click-focus ownership, the opt-in (`side-panel` feature) right panel, and the 200k-line
latency pass. The default product build has no side panel; SSH goes through the full-screen Hosts
page.

Iteration 154 (Rex feel, `05c98c5`) is closed: line scrolling with the corrected direction and row
grid, the 41 Rex themes in `assets/themes/nexus-themes.json`, Merino defaults with
System/Light/Dark, and the Rex Settings layout in a full-window screen. The separate Settings **OS
window** hit the 154 fallback gate; it is the single carried-over feature and is planned as 158-A in
`nexus-terminal-iteration-158-working.md`.

Items from 151 and earlier that still have a home:

| Item | Origin | Where it lands |
|---|---|---|
| Harness pointer/key injection (cwd click, Git pill, palette typing/`Esc`) | 151 report | 152 (harness mode) |
| Vertical rail row add/close width animation | 151 report | 152B (tab/tab-slot rewrite) |
| Tab group overflow with many tabs (content-sized group clips) | 151 report | 152B (content-sized strip + overflow affordance) |
| Fullscreen traffic-light inset exercised by the harness | 151 report | 158-C (needs a fullscreen harness mode) |
| Split end-flicker frame assertion in CI | 151 follow-up | 153 CI job (layout unit tests already exist) |
| Cross-OS Ghostty corpus | 150 report | 153 Stage 1 |
| Ghostty `GridBudget`, selection parity, B2 bulk snapshot, shrink anchor, archive tail | 150 report | 153 Stage 2 |
| Logical-line store / A2 canvas decision | 149/ADR 0042 | 158, conditional (see the 158 working doc) |
| Rex line-scrolling feature flag (`line` default, `smooth` opt-in) | Rex evaluation 2026-12-08 | 154 (Rex feel) |
| CI beyond the manual macOS workflow | ADR 0039/0043 | 153 Stage 1 (blocks the Ghostty flip) |
| Windows named pipe + Linux daemon/multiplexer parity | 156E handoff, ADR-0048 | 156F (planned; `nexus-terminal-iteration-156F-working.md`) |
| Tab activity signals, block boundaries, floating panes, themed menus, shortcuts, localization, notification click | request 2026-12-09 | 159 (delivered; `nexus-terminal-iteration-159-report.md`) |

## 2. Order and dependencies

```text
152 splits/restore/harness ──► 153 Ghostty measurements + default flip
        │                              │
        └──────────────► 154 Rex feel ◄┘
                              │
                              ▼
                        155 sessions
                              │
                              ▼
                        156 local daemon
                              │
              ┌───────────────┴───────────────┐
              ▼                               ▼
        156A CLI (done)                 156B tray (planned,
              │                         independent, small)
              ▼
        156C daemon-owned layout
        + CLI new/run/split (planned)
              │
              ▼
        157 remote daemon over SSH
              │
              ▼
        158 cleanup / perf / CI polish + 158-A Settings window
              │
              ▼
        159 interface polish, localization and interaction parity
```

156E (desktop packaging) is delivered and is the baseline for 156F. 156F is the
cross-platform daemon/multiplexer follow-up: the Windows named-pipe transport, Linux parity and
the decision for a Windows client to a remote Linux daemon. It is a 156 follow-up, not a
renumbering of 157/158. See `nexus-terminal-iteration-156F-working.md`.

159 is a separate iteration, not an extension of 158. 158 remains the cleanup/perf gate. The
recommended execution order is 159 before the remaining 158 work, because cleanup measurements
must follow the UI churn; 158-A (the Settings window host) may run before 159's settings stage,
and 159 keeps its pages behind the `SettingsView` seam so 158-A is a move either way. See
`nexus-terminal-iteration-159-working.md`.

Rules:

- **152 before 153:** 153 measures two- and four-pane layouts; 152 finalises the multi-leaf model.
- **153 before 154:** the Rex-feel pass measures the decided engine and the shipped theme/scroll
  layers; it must not start on a moving default.
- **154 before 155:** sessions and the daemon reuse the settings shell, theme registry and scroll
  model; landing them first avoids a second UI rewrite.
- **155 before 156:** the daemon needs the `SessionRecord` owner and the tab/session persistence.
- **Schema numbering is sequential:** 152 may bump the topology to 4 for leaf metadata; 155 keeps
  4 for session ownership (the committed constant is 4; the older “5” wording was corrected after
  155). 159 bumps the topology to 5 and the daemon layout to 3 for floating panes. 155 Stage 0
  reads the committed constant and does not assume a number.
  154 does not touch the topology schema; it migrates `AppearanceConfig` only.
- **156A is closed:** the thin CLI, protocol 2, session mirror, PATH publish and packaging are in
  `nexus-terminal-iteration-156A-working.md`.
- **156B stays the tray:** deferred from 156 with user approval; it is independent of 156C and can
  land before or after it (`nexus-terminal-iteration-156B-working.md`).
- **156C is the local layout migration, not 157:** it moves `SplitTree`/topology ownership into the
  daemon and adds `nexus new|run|split` (`nexus-terminal-iteration-156C-working.md`, ADR-0050).
  156C-2 completed the GUI adapter, `LayoutChanged` events and the CLI commands; 157 keeps remote
  transport and external remote-leaf adoption.
- **Do not renumber 157/158:** 157 remains remote transport; 158 remains cleanup/perf. If 156C
  needs a split, use 156C-1/156C-2 internally.
- **156F follows 156E:** it exists because the Windows daemon transport is still `Unsupported`.
  It must not be started on `main` before 156E lands; branch from `packaging/windows-linux` until
  then.
- **158 is primarily a cleanup/perf iteration:** it closes the budgets and regressions named by the
  153/154 reports. Its single carried-over feature is the separate Settings window (158-A); it is
  called out explicitly so it cannot disappear into “cleanup”. It must not absorb 156C.
- **159 is the interface polish/localization iteration, not 158:** it exists because the
  2026-12-09 request is a UI/UX, localization and interaction-correctness body of work, not cleanup.
  It must not be folded back into 158. Its settings pages live behind the `SettingsView` seam so
  158-A stays a move.

## 3. Iterations

### 152 — SSH/project splits, restore proof, harness + chrome/hosts/search/latency

- Working doc: `nexus-terminal-iteration-152-working.md` (scope extended 2026-12-07).
- Goal: every pane kind can split (homogeneous tabs: Local / SSH host / Project); restore survives a
  real relaunch; Hosts becomes a full-width even list; history/file search is a compact
  single-line panel pinned above the composer; tabs use one content-sized width model with icons, split cascade and
  width-aware `…` truncation; vertical tab switching/toggling stops stalling 1–2 s.
  Split input ownership is fixed: clicking a pane routes keys there for both a TUI and the
  composer, and a TUI in another pane cannot steal focus back; the split action starts within one
  frame instead of waiting on the shell/reflow.
  A third split re-balances the axis to equal shares (Rex), not a nested 50/50 inside one half.
- Exit gate: the acceptance checklist in the working doc, including the measured vertical latency
  budget (click-to-first-frame p95 < 100 ms; the release floor is documented, 153 owns the
  frame-build follow-up) and 1/2/6/12-tab width tests.
- Effort: 1–2 iterations. If it exceeds the budget, split into 152A (leaf splits/restore/harness) and
  152B (Hosts/style/search/tabs/latency) without changing the decisions.
- Key revalidation: `PaneView` already carries `pane_kind`/`workspace_context`; do not add a new leaf
  enum; decide schema 3 vs 4 before writing a migration.

### 153 — Ghostty default promotion with measurements and compile-time fallback

- Working doc: `nexus-terminal-iteration-153-working.md`.
- Goal: flip the default only when the measurement table passes; keep alacritty compiled and
  shippable on any target.
- Exit gate: §3.3 thresholds on macOS (gate) and recorded on Linux/Windows; CI corpus; fallback
  build smoke; ADR 0046.
- Effort: 1–2 iterations (CI + B2/GridBudget/selection if measurements demand them).
- Key decision: per-target feature matrix; never remove the alacritty path.

### 154 — Rex feel: line scrolling, Rex settings and themes

- Working doc: `nexus-terminal-iteration-154-working.md`.
- Goal: the Rex interaction and visual baseline on our own stack:
  line-based terminal scrolling with native momentum and an optional pixel-smooth mode; a settings
  screen rebuilt in the Rex visual language (colored memoized icons, cards, popover selectors,
  animated toggles, unified tab chrome); and the full Rex theme set with separate dark/light
  selection plus a system mode, defaulting to Merino.
- Exit gate: line scrolling is the default and `smooth` is an off-by-default setting; the settings
  screen matches the reference screenshots in light/dark; all 41 Rex themes load and Merino is the
  default; config migration preserves existing choices; visual harness screenshots and scroll
  measurements are recorded.
- Effort: 2–3 iterations. If it exceeds the budget, split into 154A (scroll + themes) and 154B
  (settings shell + animation) without changing the decisions.

### 155 — Sessions as first-class workspaces (in-process)

- Working doc: `nexus-terminal-iteration-155-working.md`.
- Goal: session record, pill, `Cmd+K` switcher, per-session tabs, project-workspace mapping,
  schema 4.
- Exit gate: two sessions with independent tabs/closed-tab history; restart restores ownership;
  v3 migration; no regression in 151/152.
- Effort: 1 iteration.

### 156 — Local daemon (`nexus-daemon`)

- Working doc: `nexus-terminal-iteration-156-working.md`.
- Goal: PTYs, engine, sessions and archive live in a background process; GUI reattaches.
- Exit gate: Stage 1 `SessionClient` seam with no behaviour change; kill GUI → processes survive;
  `Cmd+Q` detaches; idle shutdown; budgets in the doc; in-process fallback.
- Effort: 2–3 iterations (the seam alone is one).
- Key risk: the `pane.rs` frame source refactor; land it separately and behaviour-preserving.

### 156A — `nexus` CLI (closed)

- Working doc: `nexus-terminal-iteration-156A-working.md`; report: `nexus-terminal-iteration-156A-report.md`.
- Goal: thin daemon client with `status`/`ls`/`whoami`/`inspect`/`send`/`send-key`/`capture`/`wait`/
  `events`/`server`/`completion`; protocol 2; stable JSON, exit codes and target resolution; GUI
  workspace-session mirror; `~/.local/bin/nexus` from the installed app.
- Exit gate met: workspace tests 845/75, live protocol-2 GUI check, signed package and PATH link.
- Deferred: layout mutation (`nexus new|run|split`), `api`/`skill`, Windows pipe, non-macOS
  installers. Layout mutation owns 156C; the rest stay in the ledger.

### 156B — Menu-bar/tray control (planned, independent)

- Working doc: `nexus-terminal-iteration-156B-working.md`.
- Goal: a native macOS `NSStatusItem` while the local daemon is alive: status, Start, Reconnect,
  Restart, Stop, Open Nexus, Quit; thin calls into `nexus-client`.
- Exit gate: icon works with all windows closed; status matches `nexus status`; destructive actions
  keep the palette confirmations; no session/layout ownership and no new protocol.
- Effort: 3–5 focused days including the AppKit/GPUI spike. Linux/Windows tray is deferred.

### 156C — Daemon-owned layout and CLI layout mutation (156C-1 PARTIAL)

- Working doc: `nexus-terminal-iteration-156C-working.md`; ADR-0050 and ADR-0053.
- Goal: move sessions/tabs/split tree/focus and topology persistence into the daemon; GUI becomes a
  renderer/intent sender; add `nexus new|run|split` (then rename/move/kill/focus) that works with
  the GUI closed and is adopted by an open GUI.
- 156C-1 done: lean `WorkspaceLayout`, pure commands/revision, atomic `layout.json` with one-time
  schema-4 import, protocol 3 `GetLayout`/`MutateLayout`, idempotency and tests. No user-visible
  layout command yet.
- 156C-2 next: layout change events, GUI adoption (single writer), then `nexus new|run|split`.
- 156C lifecycle stage delivered (`ADR-0055`): stable `Control` API v1, legacy protocol-1..4
  retirement, GUI startup replacement, `server restart`/`stop --if-idle`, `--exit-empty`, and
  digest-based background updates for remote Linux helpers. 156C stays PARTIAL only because the
  layout GUI adapter and `new|run|split` remain open.
- Exit gate: CLI-created layout survives GUI close/daemon restart; one layout writer; schema-4
  migration; protocol bump; no orphan/duplicate panes; 152 split feel and 155/156 restore tests pass.
- Effort: 1–2 focused weeks. Recommended before 157 (now landed first; reconcile in C4). Do not
  fold into 158.

### 156D — Client-resolved terminal colors (COMPLETE)

- Working doc: `nexus-terminal-iteration-156D-working.md`.
- Finding: `TextStyle` carries resolved RGB from the daemon, and `TerminalPalette` is process-global,
  so a remote daemon's theme decides ANSI colors for every client. The neutral `VtColor` contract is
  correct; the adapters/IPC flatten it.
- Goal: `TerminalColor::{Indexed(u8), Rgb}` in `TextStyle`; alacritty/transcript preserve indices;
  Ghostty returns palette indices where its API allows; the GUI resolves indices through its own
  theme at paint time. No old-client compatibility required and no in-app migrator: a one-off
  local script (or deleting the archive) migrates `open-sessions.json` and the SQLite output store,
  with a backup and a clear refusal if skipped. Protocol bump to 4 (or share 156C-2's bump).
- Delivered: tagged `TerminalColor` through domain/adapters/transcript/UI; both VT engines keep
  palette references; protocol 4; output codec `nexus-binary-deflate/2`; a one-off
  `tools/migrate-terminal-colors` with a backup, plus a clear refusal for unmigrated data. The 41
  Rex themes were already ported (0 ANSI mismatches), so no import was needed. Report:
  `nexus-terminal-iteration-156D-report.md`; ADR-0054. Remote helpers still need a protocol-4 rebuild.

### 157 — Remote sessions over SSH (PARTIAL, in progress)

- Working doc: `nexus-terminal-iteration-157-working.md`; ADR-0051.
- Delivered: `ssh -L` transport; `nexus-daemon --print-endpoint`; static Linux helper build and
  bundle resource; `nexus server install|uninstall ssh://...` (copy + systemd user unit + linger);
  `nexus hosts add|list|remove|check`; `--server`/`-S` label; remote `status|ls|capture|send`;
  GUI add dialog, remote switcher rows, remote session/tab, dormant restore and danger toast with
  Retry. Live-verified on an Ubuntu 24.04 x86_64 host.
- Remaining: automatic reconnect/backoff, `aarch64` helper verification, remote checksum, TLS,
  Windows server and the 50 ms RTT budget. Remote layout mutation remains 156C.
- Excluded from 157: `nexus new|run|split` (156C), queue/traffic telemetry (measure after
  reconnect), project workspaces on remote roots (later).

### 158 — Post-flip cleanup, performance and the deferred Settings window

- Working doc: `nexus-terminal-iteration-158-working.md` (created 2026-12-08 while closing 154).
- Carried-over feature — **158-A separate Settings window:** 154 shipped the full-window fallback
  (`Cmd+,` swaps `WorkspaceScreen::Settings` into the main window, no tab, Done/Esc returns). 158-A
  extracts `SettingsView`, opens it with `cx.open_window`, moves config to a shared store, keeps the
  in-window screen as the headless fallback, and adds a harness window selector. Acceptance and
  risks are in the working doc; do not start it before phase 0 (harness) can see a second window.
- Candidate scope (pull only what reports demand):
  - 158-A: separate Settings window (the only carried feature);
  - 158-B: “Improve text contrast” and “Force theme palette”;
  - 158-C: fullscreen traffic-light inset in the visual harness;
  - A2: visible-row canvas if `ListState` cost is still above budget after 153;
  - logical-line store + reflow-on-read if resize p95 misses;
  - GridBudget retirement/accounting trait;
  - selection parity and copy semantics;
  - tab overflow (horizontal scroller or min-width floor) and vertical-row motion;
  - CI coverage for the app build on macOS/Windows/Linux.
- Exit gate: the specific budgets/regressions named in the 153–158 reports are closed; 158-A meets
  the acceptance checklist in its working doc or is explicitly moved to a numbered feature
  iteration (do not leave it as an unowned “later”).

### 159 — Interface polish, localization and interaction parity

- Working doc: `nexus-terminal-iteration-159-working.md`. Report:
  `nexus-terminal-iteration-159-report.md`. **Delivered** on macOS and Windows; the remaining
  items are floating-pane persistence (160-F), the Ghostty one-line matrix (needs the prebuilt
  library) and a wider Russian catalog.
- Goal: the chrome and the block timeline tell the truth and feel like Rex — tab activity signals
  (blue running, red failed, green background success), a themed scroll-to-bottom affordance, a
  real floating pane instead of “duplicate”, a clean/branch Git badge, accent maximize, themed
  menus and confirmations, the private `P` badge, and the `Cmd+,`/`Cmd+.` settings entry.
- Terminal correctness: the block freeze gets a prompt-row anchor recorded at the trusted `OSC 133;A`
  boundary, implemented on **both** alacritty and Ghostty. This closes the coalesced SSH/ConPTY
  prompt leak, the Windows extra `PS ` line and the macOS one-line empty body. Unknown exit codes
  render neutral; a failed block uses a low-alpha theme `danger` fill.
- Locale: a `nexus-i18n` crate with English-as-message-id, a Russian catalog, a
  developer/translator round trip (`scripts/i18n_task.py`, `scripts/i18n_catalog.py`) and a
  Settings language row that appears only when a catalog exists.
- Settings: editable shortcuts (Rex `Record Shortcut` layout) through `clear_key_bindings` +
  `bind_keys`, and a type scale (smaller tooltips, slightly larger tabs) derived from the UI font
  size.
- Composer: an idle placeholder and a caret choice (accent color; block shape subject to the
  Stage 0 spike). Notifications: a real macOS notification bridge so a click opens the terminal and
  the finished tab, not Script Editor.
- Exit gate: every E item in the working doc has its acceptance evidence; the macOS 904/78/0 gate,
  Windows 900/79/0 gate and Linux package/CLI checks stay green; visual evidence per stage.
- Effort: 2 iterations. If it exceeds the budget, split into 159-1 (chrome, blocks, menus, composer)
  and 159-2 (floating, Git, shortcuts, localization, notifications); do not renumber 158.

## 4. What "done" means for this arc

1. Any pane kind can split and restore; no local-only guard remains.
2. Ghostty is the default where measurable, alacritty is a first-class fallback, and a per-OS corpus
   prevents drift.
3. The terminal feels like Rex: line scrolling with momentum, themed chrome and a polished settings
   screen, with a feature flag for the pixel-smooth variant.
4. Sessions group tabs and survive restart; the daemon keeps them hot; remote sessions survive
   disconnects.
5. Every iteration leaves: working doc, report, ADR (if a decision), CHANGELOG entry, gates, and
   visual evidence. Commits stay separate; no amends.

## 5. Commit and documentation discipline

- One commit per iteration (or one per iteration + one follow-up fix, as in 151); never amend.
- Reports use `SUCCESS` only when every item is done; otherwise `PARTIAL` with the remaining work
  and the reason, or `BLOCKED` with the decision/data needed.
- Static validation gains one `iteration_<N>_contracts()` per iteration, guarding the invariants
  that are cheap to check and expensive to lose.
- ADR numbering continues from 0044; 152 → 0045, 153 → 0046, 154 → 0047, 155 → 0048, 156 → 0049,
  157 → 0050, 158 → 0051 (confirm at write time).
