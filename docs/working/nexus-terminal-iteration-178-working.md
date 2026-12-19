# Iteration 178 working document — coding-agent integration, tab status, macOS window drag

Status: **complete; automated gate passed; report checks passed (PARTIAL — visual/manual checks open)** (2026-12-19)

## 1. Task

From the user request and `tmp/REX_AGENT_INTEGRATION.md`:

1. Integrate Nexus Terminal with coding agents (4–7 most popular; OpenCode first, then Claude Code, Codex, Gemini CLI, Pi). Follow the Rex model: a thin CLI, a short skill stub plus a dynamic guide, `SessionStart` context hooks where the agent supports hooks, an OpenCode plugin where hooks are not supported, and terminal protocols (`OSC 7501` Program Status) for live state.
2. Extract the agent session name from the agent into the tab when the agent runs and reports one.
3. Show agent state in the tab as a status marker that does not conflict with the existing command activity dot (running / succeeded / failed).
4. CLI management of the agent skill: `nexus skill setup/status/remove/show` plus the internal guide and session-start commands.
5. Bonus: add a small left gap between the horizontal tab activity dot and the tab title when the dot is visible. The vertical tab already has a correct gap.
6. macOS: make the window draggable by its top bar without changing its appearance.

## 2. Recon

- `nexus` CLI already has `whoami`, `ls`, `inspect`, `new`, `run`, `split`, `send`, `send-key`, `capture`, `wait`, `events`, `hosts`, `server` (`crates/nexus-cli/src/main.rs`). It uses `NEXUS_PANE_KEY`, `NEXUS_SERVER`, `NEXUS_TAB_ID`, `NEXUS_BIN_DIR` in daemon-spawned shells (`crates/nexus-daemon/src/main.rs` around line 1420).
- No agent skill installer, no `SessionStart` hook, no `__internal skill`/`session-start`, no agent status protocol in the terminal yet.
- `ProjectionSnapshot` (`crates/nexus-domain/src/session.rs`) carries terminal state through daemon and UI. `ProjectionEngine` (`crates/nexus-terminal/src/projection.rs`) dispatches OSC sequences; it handles `133`, `633`, `7`, `8`, `0/1/2`, `52`.
- `TabActivity` (`crates/nexus-ui/src/pane.rs`) has `Idle`, `Running`, `SucceededRecently`, `FailedRecently`; horizontal tab renders a solid dot left of the title inside a fixed gutter, vertical tab renders the dot inline before the title.
- `PaneView` and `WorkspaceView` read `ProjectionSnapshot` from the session/daemon. Snapshots flow to the UI and trigger a repaint on change.
- macOS top bar uses `native_window::set_titlebar_window_movable(false)` on mouse down and explicit drag surfaces; check the native window helper and workspace top bar.
- Local machine has OpenCode, Claude Code and Aider installed; `~/.config/opencode/plugins/herdr-agent-state.js` shows the OpenCode plugin event API; `~/.claude/settings.json` and `~/.codex/hooks.json` show existing hook formats. `~/.gemini/settings.json` has a hooks map (`BeforeAgent`, `AfterAgent`, ...). `~/.pi` exists.

## 3. What is already there

| Item | State | Evidence |
|---|---|---|
| CLI commands for tabs/panes/input/capture | ready to reuse | `crates/nexus-cli/src/main.rs` |
| Shell env `NEXUS_PANE_KEY`/`NEXUS_SERVER` | ready to reuse | daemon `spawn_pane` |
| Agent skill installer and guide | missing | no `skill` command |
| OSC 7501 program status | missing | `projection.rs` OSC dispatch has no 7501 |
| Agent status in tab / session name in tab | missing | no field in `ProjectionSnapshot`, tab title uses command/cwd only |
| Horizontal gap between activity dot and title | missing; dot overlaps title in narrow tabs | `tab_gutter` width 24/30 while icon+dot need 34px; screenshot |
| macOS header window drag | broken | need diagnose `native_window`/titlebar drag path |

## 4. Hypotheses

| ID | Hypothesis | Check | Result | Action |
|---|---|---|---|---|
| H1 | Agent state can follow the existing snapshot pipeline without a second state store | Trace OSC parser -> `ProjectionSnapshot` -> daemon `latest_snapshot` -> UI `PaneView` | confirmed | add `agent_status` to `ProjectionSnapshot`; parse OSC 7501; CLI report goes through a `PaneCommand`/`CoreCommand` to the projection worker |
| H2 | Skill/hook installer can be isolated in `nexus-cli` with a small agent registry and embedded assets | Inspect CLI module layout and existing config paths | confirmed | new `commands/skill.rs` + assets for stub/plugin/guide; idempotent JSON merge for hooks |
| H3 | OpenCode plugin can report without a PTY using `nexus agent report` CLI (fail-open) | Inspect local `herdr-agent-state.js` plugin API and env | confirmed | plugin spawns `nexus` with shell disabled, 500 ms timeout, ignores errors; reports state + session title |
| H4 | Agent status marker can share the tab dot slot as a ring around the solid command dot | Inspect tab render and `TabActivity` | confirmed | command activity = solid dot, agent state = outer ring; ring-only when command idle; tooltip describes both |
| H5 | Horizontal tab dot-title overlap comes from fixed `tab_gutter` smaller than icon + dot | Read `workspace.rs` `tab_gutter` and absolute left gutter | confirmed | widen the title left padding when the leading indicator is visible; keep vertical tab unchanged |
| H6 | macOS titlebar drag is disabled by the top bar's `set_titlebar_window_movable(false)` or an overlay | Read `native_window` and workspace header handlers | confirmed | GPUI `app_owns_titlebar_drag: true` plus explicit `window.start_window_move()` on blank header/settings drag regions; removed the `native_window` movable toggle |

## 5. Work plan

- [x] Step 1 — `AgentStatus` types, `ProjectionSnapshot` field, OSC 7501 parser, feature detection reply, lifecycle clearing on prompt/exit.
- [x] Step 2 — CLI report path (`nexus agent report`) -> IPC `PaneCommand` -> session projection worker -> snapshot.
- [x] Step 3 — CLI skill management (`nexus skill setup/status/remove/show`, `__internal skill`, `__internal session-start`) for OpenCode, Claude Code, Codex, Gemini CLI, Pi; embedded skill stub, guide, OpenCode plugin, hook merging.
- [x] Step 4 — Tab UI: agent status ring + command solid dot, tooltip, agent session name as tab title, horizontal dot-title gap.
- [x] Step 5 — macOS window drag by header without visual change.
- [x] Step 6 — Tests, full checks, docs (ADR, CHANGELOG), report written and checked with `check_report.py`.

Markers: `[ ]` not started · `[~]` partial · `[x]` done

## 6. Decisions and must-not-break

- Follow Rex: agent stays a regular PTY program; integration uses CLI + env + skill/hook + OSC 7501, not private agent APIs.
- Agent skill stub is tiny and points to `nexus __internal skill`; the guide comes from the installed CLI, so updating Nexus updates the guide.
- Hook install is fail-open (`2>/dev/null || true`, timeout 5 s), idempotent, and preserves existing user hooks/settings. Removal deletes only Nexus entries.
- Agent status never replaces the command activity dot: solid dot stays command lifecycle; ring is agent state (`working` accent, `blocked` warning, `done` success, `error` danger; `idle`/none hidden).
- Agent-reported title becomes the tab primary name only when the agent reports an active state and a non-empty title; otherwise the existing folder/shell label stays.
- Horizontal tab title gets extra left padding only when the leading status dot is visible; vertical tab stays as is.
- Must not break: existing OSC 133/633/7/8/52 handling, snapshot serialization of older archives, CLI target resolution, window controls/clicks on macOS, remote host behavior from iteration 177.

## 7. Open questions

- Which agents exactly? Chosen set (5): OpenCode, Claude Code, Codex, Gemini CLI, Pi. OpenCode gets native OSC-like reporting through a plugin + CLI; Claude Code gets the SessionStart hook and native OSC 7501; Codex gets the SessionStart hook (status depends on its own OSC/unknown); Gemini and Pi get the skill and native OSC 7501 support if they send it. Aider is not included because it has no skill directory or hook model (documented in the report as not done).
- Should agent status be persisted across app restart? No for now: `ProjectionSnapshot` carries it live; archives do not restore agent status (it is runtime state).
- macOS header drag: exact root cause still open (H6).

## 8. Verification log

| Date | Command | Result | Notes |
|---|---|---|---|
| 2026-12-19 | `python3 scripts/repo_recon.py .` | passed | clean tree at 3e870f8 |

## 9. Step log

- 2026-12-19 — Recon, working document created; implementation started.


## 7. Implementation record (2026-12-19)

- `nexus-domain`: `AgentState`/`AgentStatus` and `ProjectionSnapshot.agent_status`.
- `nexus-terminal`: OSC `7501` parsing/feature query reply, prompt/child-exit transient clearing, `apply_agent_status`.
- `nexus-session`/`nexus-ipc`/`nexus-client`/`nexus-daemon`: `ReportAgent` command path and `PaneInfo.agent_status` for `nexus inspect --json`.
- `nexus-cli`: `agent report`, `skill setup/status/remove/show`, hidden `__internal skill` and `session-start`, OpenCode plugin, skill stub and guide.
- `nexus-ui`: agent status ring around the command dot, tooltip `Agent` row, agent session title override, horizontal title gutter `TAB_STATUS_TITLE_GAP`; vertical rail unchanged.
- macOS drag: `WindowOptions.app_owns_titlebar_drag: true` on main and settings windows; explicit `window.start_window_move()` on blank header, tab gap (single click), settings drag strip and middle blank area; removed `crates/nexus-ui/src/native_window.rs` and all `set_titlebar_window_movable` calls.
- OpenCode plugin exports a plugin function (`NexusAgentState` / default) and maps `session.idle` to `done` after work; syntax checked with Node.

### Verification so far

- `cargo check -p nexus-ui -p nexus-app` passed.
- Targeted tests passed: terminal OSC 7501 (5), UI agent title/color (2), CLI skill/hook/plugin + e2e agent report (19 + 6).
- Temp-HOME CLI smoke test passed for `skill setup --dry-run`, `skill setup`, `skill status --json`, `skill remove`, `__internal skill`, `__internal session-start`.
- Pending: workspace `check.sh`, visual check of tab ring/gap and manual macOS drag check.


## 8. Full implementation log (updated 2026-12-19, intermediate)

### 8.1 Agent state model and parser

- `crates/nexus-domain/src/session.rs`: added `AgentState { Idle, Working, Done, Blocked, Error }` with `parse`, `as_str` and snake_case serde; added `AgentStatus { state, app, title, message, kind, progress, session_id }` with `is_active()` (`true` for every state except `Idle`); added `ProjectionSnapshot.agent_status: Option<AgentStatus>` with serde default; copied the field in `bounded_clone` and `empty`.
- `crates/nexus-terminal/src/projection.rs`: OSC `7501` is parsed in the existing OSC dispatch. Format is `7501;key=value:...`; unknown keys/values are ignored or bounded; `title` and `msg` decode base64 UTF-8 or tolerate plain text; `state=clear` clears the record; `OSC 7501;?` queues a reply listing `states=idle,working,done,blocked,error` and `kinds=permission,question,auth`. Added `take_terminal_replies`, `apply_agent_status`, and transient clearing: prompt start and child exit clear `working`/`blocked`, while `done` stays. Added 5 unit tests covering parse/decode, clear/unknown state, feature query, prompt lifecycle, and CLI apply.

### 8.2 CLI -> daemon -> projection path

- `crates/nexus-session/src/session.rs`: added `CoreCommand::ReportAgent(Option<AgentStatus>)` and `SessionHandle::report_agent_status`; projection worker handles it, publishes a snapshot, and flushes `OSC 7501` replies to `writer_tx`.
- `crates/nexus-session/src/remote.rs`: added `RemoteSessionOps::report_agent_status`.
- `crates/nexus-ipc/src/lib.rs`: added `PaneCommand::ReportAgent { status: Option<AgentStatus> }`; added `PaneInfo.agent_status: Option<AgentStatus>` with serde default.
- `crates/nexus-client/src/lib.rs`: added `DaemonClient::report_agent_status` and remote implementation.
- `crates/nexus-daemon/src/main.rs`: handles `ReportAgent` and fills `PaneInfo.agent_status` from the latest snapshot.
- `crates/nexus-cli/src/commands/agent.rs`: `nexus agent report --state idle|working|done|blocked|error|clear --agent NAME --title TEXT --message TEXT --kind KIND --progress N --session-id ID` with normal `-p/-t/-s` selectors; trims and bounds strings; emits `{reported, pane_key, state}` with `--json`.
- `crates/nexus-cli/src/commands/inspect.rs`: prints `agent: <state> (<app>)` in text mode and `agent_status` in JSON.

### 8.3 Skill and hook management

- `crates/nexus-cli/src/commands/skill.rs`: supports OpenCode, Claude Code, Codex, Gemini CLI and Pi. `nexus skill setup [--agent ... --dry-run --force]` writes the shared `~/.agents/skills/nexus/SKILL.md` (Claude uses `$CLAUDE_CONFIG_DIR` or `~/.claude/skills/nexus/SKILL.md`), installs `~/.config/opencode/plugins/nexus-agent-state.js`, and merges `SessionStart` hooks into Claude `settings.json`, Codex `hooks.json` and Gemini `settings.json`. Paths respect `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `OPENCODE_CONFIG_DIR`, `XDG_CONFIG_HOME`, `PI_CODING_AGENT_DIR`. Existing JSON/hooks are preserved; malformed JSON is refused; own entries are detected by `__internal session-start`; removal deletes only own files/entries. `nexus skill status` shows `current/outdated/foreign/missing`; `show` prints the guide; hidden `nexus __internal skill` prints the dynamic guide and `nexus __internal session-start --agent X` prints context (Gemini gets hook JSON with `hookSpecificOutput.additionalContext`).
- Assets: `crates/nexus-cli/assets/nexus-agent-skill.md` (stub with front matter and owner marker) and `crates/nexus-cli/assets/nexus-opencode.js` (fail-open plugin: 500 ms timeout, `NEXUS_PANE_KEY` guard, root/child sessions, reports state + session title via `nexus agent report`; maps `session.idle` to `done` after work; exports named/default plugin function plus `id`/`server` properties).
- `crates/nexus-cli/src/main.rs`: added `agent`, `skill` subcommands and hidden `__internal`; moved `ReportOptions` by reference to satisfy clippy.
- Isolated temp-HOME smoke test passed: `skill setup --dry-run`, full `skill setup`, `skill status --json`, `skill remove`, inspect generated files/hooks, `__internal skill`, `__internal session-start` plain and Gemini JSON; real user config directories were not touched.
- Node syntax check passed: `node --input-type=module --check < crates/nexus-cli/assets/nexus-opencode.js`.

### 8.4 Tab UI

- `crates/nexus-ui/src/pane.rs`: `PaneView::agent_status`, `agent_tab_title` (non-empty title only while active), persisted snapshot copies `agent_status`; snapshot loop captures `old_agent_status` and treats agent-status changes as `lifecycle_changed` so the workspace repaints the tab.
- `crates/nexus-ui/src/workspace.rs`: `focused_pane_tab_title` takes `agent_title: Option<&str>` and prefers it over command/host/folder; helper `tab_agent_color` (working accent, blocked warning, done success, error danger, idle none); `tab_status_indicator` keeps the solid command dot and draws an outer 10 px hollow ring around a 4.5 px command dot (or ring alone); tooltip gets an `Agent` row (`ru.json` already had the key); horizontal tab computes `leading_gap` (`TAB_STATUS_TITLE_GAP = 8.0`, +4.0 when the agent ring shows) and widens `title_gutter`/left padding; vertical rail keeps existing flex gap. Added two tests: agent title precedence and blank-title fallback; ring colour per state.

### 8.5 macOS header drag

- Root cause confirmed: `native_window::set_titlebar_window_movable(false)` on top-bar hover/mouse-down toggled `NSWindow.isMovable`, blocking normal AppKit titlebar drag.
- Fix: set `app_owns_titlebar_drag: true` in both main window `WindowOptions` (`crates/nexus-app/src/main.rs`) and settings window options (`workspace.rs`); call `window.start_window_move()` explicitly on blank header drag area (`window-drag-area`), single click on `workspace-tab-gap` (double-click still creates tab), Settings drag strip and blank middle of the Settings titlebar. Removed `crates/nexus-ui/src/native_window.rs`, `mod native_window;`, the `native_window` import, and every `set_titlebar_window_movable` call. Tab drag and button clicks stay UI-owned. ADR-0103 records this. The historical `scripts/validate-iteration-90.py` still expects the old names, but `scripts/check.sh` retired point-in-time validators (ADR-0066) and does not run it.

### 8.6 Checks and failures fixed

- Clippy `-D warnings` issues fixed: doc backticks (`OpenCode`, `SessionStart`), `needless_pass_by_value` (`ReportOptions` reference), `unnecessary_option_map_or_else`, `useless_format`/`implicit_clone` in plugin install, `format_push_string` replaced by `writeln!`/`write!`, redundant `|this, indicator| this.child(indicator)` replaced by `gpui::ParentElement::child`.
- CLI test bug fixed: outdated-file test used lowercase owner marker; now writes `OWNER_MARKER`.
- Full gate passed: `./scripts/check.sh` exit 0 (static validation, i18n catalog, current contracts, completion/intent tools, fmt, check, clippy, workspace tests, shell syntax). Sum of reported passing tests: 1125.
- End-to-end CLI test added and passed: `agent_report_updates_the_pane_snapshot_and_inspect_json` starts a real daemon/PTY, sends blocked report with title/app/kind/message/progress/session id, verifies `inspect --json` fields and `clear`.
- Visual stand attempt: `NEXUS_VISUAL_TEST_SKIP_BUILD=1 ./scripts/visual-test.sh --out /tmp/it178-visual ...` built `nexus-app --features visual-test-capture` successfully, but the harness exited 3 (`no on-screen window found for the process`); app-render captures were identical before/after the command, so the ring, horizontal gap, agent title and macOS drag were NOT visually confirmed. Manual drag check on a real window is still required.

### 8.7 Docs

- Added `docs/adr/0102-coding-agent-state-uses-osc-7501-and-cli-report.md` and `docs/adr/0103-macos-titlebar-drag-is-app-owned.md`.
- Added Iteration 178 section at the top of `CHANGELOG.md`.
- Wrote `docs/iteration_reports/nexus-terminal-iteration-178-report.md`; `check_report.py` reports `Status in report: PARTIAL` and `OK: report is complete, no contradictions found.`

## 9. Follow-up: window drag still failed in the user's vertical-tab layout (2026-12-19)

### 9.1 Root cause

- The user's active config (`~/Library/Application Support/dev.nexus.NexusTerminal/config.toml`) has
  `appearance.vertical_tabs = true`.
- With `vertical_tabs = true` the workspace renders `render_vertical_tabs` instead of
  `render_top_bar`. The vertical rail has a 28 px traffic-light band above its header row, but no
  drag surface at all.
- `app_owns_titlebar_drag: true` disables AppKit's native titlebar dragging. The installed 19:45
  build called `window.start_window_move()` only in horizontal top bar and Settings regions, so in
  vertical mode nothing could move the window — the reported "cannot move the window by the header".
- The uncommitted working tree had meanwhile switched to a manual pointer-tracking drag
  (`native_window::begin_window_drag/update_window_drag/end_window_drag`). That variant was worse:
  the Settings window root (`settings-window-root`) never registered `update_window_drag`, so the
  Settings window could not be dragged at all, and tracking stalled whenever the pointer left the
  window. It also contradicted ADR-0103 and the docs.

### 9.2 Fix (compact)

- Restored the single mechanism from ADR-0103: `window.start_window_move()` called synchronously
  from each blank header region's mouse-down handler. Deleted `crates/nexus-ui/src/native_window.rs`
  and its module/import, removed the root `on_mouse_move`/`on_mouse_up` tracking handlers.
- Added two vertical-mode drag surfaces in `render_vertical_tabs`:
  - `vertical-tabs-drag-band`: absolute band over the `rail_top_inset` traffic-light strip above
    the rail;
  - `vertical-tabs-drag-spacer`: the previously empty `div().flex_1()` in the rail header row
    (between the palette button and `+`).
- Horizontal top bar, tab gap (double-click still creates a tab) and both Settings titlebars keep
  their `start_window_move()` calls; no visual change.
- `gpui-component` 0.7.3 `TitleBar` uses the same `app_owns_titlebar_drag: true` +
  `start_window_move()` pattern, confirming the API path in this GPUI version.

### 9.3 Verification

- `scripts/cargo-nexus.sh check -p nexus-ui -p nexus-app` passed.
- `scripts/cargo-nexus.sh test -p nexus-ui --lib agent_` passed (2 tests).
- Visual run in the user's vertical-tab config (`python3 scripts/visual_test.py --out
  /tmp/it178-vertical --seed-config <user config copy> --wait 5 --quit-after-ms 7000`) passed with
  exit 0, 12 app captures; `/tmp/it178-vertical/app-captures/app-0009.png` shows the vertical rail
  with the blank traffic-light band above the header row and the blank spacer between the palette
  button and `+`, no visual change.
- Full gate: see section 9.4.
- Not verified: a real hand/synthetic OS mouse drag. The sandbox process is not trusted for
  Accessibility (`AXIsProcessTrusted() == false`), so posted `CGEvent` mouse events are dropped;
  visual-test synthetic input bypasses AppKit and cannot exercise `performWindowDragWithEvent:`.
  The user should confirm dragging by the top band or the rail header blank space (and the
  horizontal top bar gap if they switch back) on a real window.

### 9.4 Full gate and package

- `./scripts/check.sh` — passed, exit 0, 1125 passing tests, clippy `-D warnings`, fmt, static
  validation, i18n, shell syntax.
- `./scripts/package-macos.sh` — passed, exit 0, `verify-package` OK (22 checks), rebuilt
  `dist/Nexus Terminal.app` and `dist/Nexus-Terminal-macos-unsigned.zip`; the bundle was copied to
  `/Applications/Nexus Terminal.app` (old 19:45 bundle kept at `/tmp/Nexus Terminal.app.backup-1945`)
  and `codesign --verify --deep --strict` passed. The installed binary contains
  `vertical-tabs-drag-band`/`vertical-tabs-drag-spacer` and no manual-drag symbols.
