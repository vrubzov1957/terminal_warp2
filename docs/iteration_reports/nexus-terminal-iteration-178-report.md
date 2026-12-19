# Iteration 178 report: coding-agent integration, agent state in tabs, horizontal dot gap, macOS header drag

**Project:** Nexus Terminal · **Date:** 2026-12-19 · **Working document:** `docs/working/nexus-terminal-iteration-178-working.md`

## Status

**PARTIAL**

Implementation, targeted tests, isolated CLI smoke tests and the full `scripts/check.sh` gate
(1125 passing tests, clippy `-D warnings`, fmt, static validation, i18n) passed. A second visual run
in the user's vertical-tab config passed (exit 0, 12 app captures) and shows the vertical rail with
its blank traffic-light band and header spacer. The agent ring, horizontal title gap and agent
title were still not visually confirmed in the horizontal capture (the first visual stand exited 3
and its captures were identical before and after the OSC command). Dragging a real macOS window by
the header was not tested with a real mouse: the sandbox process lacks Accessibility trust, so
posted `CGEvent` mouse events are dropped and visual-test synthetic input cannot exercise AppKit's
`performWindowDragWithEvent:`. Real OpenCode/Claude/Codex/Gemini sessions were not run; hook JSON
shapes matched the existing local config examples and the OpenCode plugin only passed a Node syntax
check.

## What was done

1. **Agent state model and OSC 7501 — done.** `AgentState`/`AgentStatus` were added to
   `nexus-domain`, `ProjectionSnapshot.agent_status` carries the record, and the terminal projection
   parser handles Rex-compatible `OSC 7501` (`state`, `app`, `kind`, `progress`, base64 `title`/`msg`,
   `session_id`, `clear`, feature query `OSC 7501;?`). Prompt start and child exit clear transient
   `working`/`blocked`, `done` stays. Evidence: 5 passing unit tests in `nexus-terminal`
   (`osc_7501_updates_agent_status_and_decodes_title_and_message`,
   `osc_7501_clear_removes_the_record_and_unknown_state_is_ignored`,
   `osc_7501_query_returns_supported_states_and_kinds`,
   `prompt_start_clears_transient_agent_state_but_keeps_done`,
   `apply_agent_status_updates_snapshot_for_cli_reports`).
2. **Agent report CLI path — done.** `nexus agent report` (states `idle|working|done|blocked|error|clear`
   plus `--agent --title --message --kind --progress --session-id`, selectors) flows through
   `PaneCommand::ReportAgent` -> daemon -> `CoreCommand::ReportAgent` -> projection worker ->
   snapshot. `PaneInfo.agent_status` exposes it in `nexus inspect --json` and text mode. Evidence:
   `cargo test -p nexus-cli --test cli_daemon agent_report` passed, starting a real daemon/PTY and
   checking the reported fields and `clear`.
3. **CLI skill and hook management — done for OpenCode, Claude Code, Codex, Gemini CLI, Pi.**
   `nexus skill setup/status/remove/show`, hidden `nexus __internal skill` and `nexus __internal
   session-start --agent X`. Skill stub points to the dynamic guide; hooks merge idempotently into
   `SessionStart` for Claude, Codex and Gemini and are fail-open; OpenCode gets a plugin that calls
   `nexus agent report`; Pi gets the skill only. Config dirs respect `CLAUDE_CONFIG_DIR`,
   `CODEX_HOME`, `OPENCODE_CONFIG_DIR`, `XDG_CONFIG_HOME`, `PI_CODING_AGENT_DIR`. Existing JSON/hooks
   are preserved and malformed JSON is refused. Aider is not integrated (no skill/hook mechanism
   used). Evidence: 18 `nexus-cli` unit tests, temp-HOME smoke test of setup/status/remove/show/
   internal commands, generated hooks inspected, Node syntax check of plugin passed.
4. **Agent state in tabs without conflicting with command activity — implemented, not visually
   verified.** The solid command dot keeps running/success/failure meaning; agent state is an outer
   hollow ring around it (working accent, blocked warning, done success, error danger), or a ring
   alone when the command is idle. Tooltip has an `Agent` row. Agent session title replaces the tab
   primary title only while active (`PaneView::agent_tab_title`); snapshot agent-status changes mark
   `lifecycle_changed` so the tab repaints. Evidence: unit tests `agent_title_overrides_the_tab_primary_title_when_active`
   and `agent_status_ring_has_a_colour_only_for_live_states`; rendering not visually checked.
5. **Horizontal tab dot-title gap — implemented, not visually verified.** `TAB_STATUS_TITLE_GAP`
   (8 px, +4 px with agent ring) widens `title_gutter`/left padding only while a leading marker is
   visible; vertical rail unchanged. Evidence: code review and successful compile; visual stand
   could not display the test window.
6. **macOS header drag — implemented for horizontal and vertical tabs, not manually verified.**
   Root cause: the old `native_window::set_titlebar_window_movable(false)` toggling
   `NSWindow.isMovable` on top-bar hover/mouse-down blocked AppKit drag. Main and Settings windows
   now use `WindowOptions.app_owns_titlebar_drag: true` and call `window.start_window_move()`
   explicitly on blank header regions: the traffic-light inset drag area, a single click on the
   tab-list gap (double-click still creates a tab), the Settings drag strip and the blank Settings
   titlebar middle. The follow-up found why the user still could not move the window: their config
   uses `appearance.vertical_tabs = true`, where `render_top_bar` is not rendered and
   `render_vertical_tabs` had no drag surface at all. Two vertical drag surfaces were added — the
   traffic-light band above the rail (`vertical-tabs-drag-band`) and the blank middle of the rail
   header row (`vertical-tabs-drag-spacer`). The intermediate manual pointer-tracking drag was
   removed (`native_window.rs` deleted): its Settings root never updated the drag, and it stalled
   outside the window. Evidence: compiles, full check passed; vertical-tab visual capture passed
   (exit 0); a real mouse drag was not tested (no Accessibility trust for synthetic OS events).

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-domain/src/session.rs` | modified | `AgentState`, `AgentStatus`, `ProjectionSnapshot.agent_status`, clone/empty updates |
| `crates/nexus-terminal/src/projection.rs` | modified | OSC 7501 parser, feature query replies, transient clearing, `apply_agent_status`, tests |
| `crates/nexus-session/src/session.rs` | modified | `CoreCommand::ReportAgent`, `report_agent_status`, reply flush |
| `crates/nexus-session/src/remote.rs` | modified | remote `report_agent_status` trait method |
| `crates/nexus-ipc/src/lib.rs` | modified | `PaneCommand::ReportAgent`, `PaneInfo.agent_status` |
| `crates/nexus-client/src/lib.rs` | modified | daemon/remote `report_agent_status` |
| `crates/nexus-daemon/src/main.rs` | modified | handle `ReportAgent`, expose `agent_status` in `PaneInfo` |
| `crates/nexus-cli/src/main.rs` | modified | `agent`, `skill`, hidden `__internal` subcommands; doc fixes |
| `crates/nexus-cli/src/commands/agent.rs` | new | `nexus agent report` |
| `crates/nexus-cli/src/commands/skill.rs` | new | skill/hook/plugin setup, status, remove, show, guide, session-start, tests |
| `crates/nexus-cli/src/commands/mod.rs` | modified | register `agent` and `skill` modules |
| `crates/nexus-cli/src/commands/inspect.rs` | modified | show agent status in text and JSON |
| `crates/nexus-cli/src/target.rs` | modified | test fixture `agent_status: None` |
| `crates/nexus-cli/assets/nexus-agent-skill.md` | new | thin skill stub with front matter and owner marker |
| `crates/nexus-cli/assets/nexus-opencode.js` | new | fail-open OpenCode status plugin |
| `crates/nexus-cli/tests/cli_daemon.rs` | modified | end-to-end agent report/inspect test |
| `crates/nexus-ui/src/pane.rs` | modified | pane agent status accessors, snapshot copy, repaint on agent change |
| `crates/nexus-ui/src/workspace.rs` | modified | ring indicator, tooltip agent row, agent title, horizontal gap, app-owned drag, tests |
| `crates/nexus-ui/src/lib.rs` | modified | removed `mod native_window;` |
| `crates/nexus-ui/src/native_window.rs` | deleted | obsolete `NSWindow.isMovable` toggle bridge |
| `crates/nexus-app/src/main.rs` | modified | `app_owns_titlebar_drag: true` on main window |
| `docs/adr/0102-coding-agent-state-uses-osc-7501-and-cli-report.md` | new | agent state/tab marker decision |
| `docs/adr/0103-macos-titlebar-drag-is-app-owned.md` | new | macOS app-owned drag decision |
| `docs/working/nexus-terminal-iteration-178-working.md` | new | recon, hypotheses, plan, implementation log |
| `CHANGELOG.md` | modified | Iteration 178 section |
| `docs/iteration_reports/nexus-terminal-iteration-178-report.md` | new | this report |

## Key decisions

- Agent state uses `OSC 7501` and `nexus agent report` through the same snapshot field — ADR-0102:
  `docs/adr/0102-coding-agent-state-uses-osc-7501-and-cli-report.md`.
- Agent marker is a ring around the existing command dot, not a second dot or a replacement; the
  active agent title replaces the tab primary name; the horizontal gutter opens only for a visible
  marker.
- macOS titlebar drag is app-owned (`app_owns_titlebar_drag` plus explicit `start_window_move()` on
  blank header regions in both horizontal and vertical tab layouts), removing the
  `NSWindow.isMovable` toggle and the manual pointer-tracking drag — ADR-0103:
  `docs/adr/0103-macos-titlebar-drag-is-app-owned.md`.
- Only 5 agents are managed (OpenCode, Claude Code, Codex, Gemini CLI, Pi); Aider is excluded and
  Pi has skill only.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `./scripts/cargo-nexus.sh check -p nexus-ui -p nexus-app` | passed | main and settings window options and UI compile |
| `./scripts/cargo-nexus.sh test -p nexus-terminal --lib -- osc_7501 prompt_start_clears_transient_agent_state apply_agent_status` | passed | 5 tests, 0 failures |
| `./scripts/cargo-nexus.sh test -p nexus-ui --lib -- agent_title_overrides agent_status_ring` | passed | 2 tests, 0 failures |
| `./scripts/cargo-nexus.sh test -p nexus-cli` | passed | 18 unit tests | 
| `./scripts/cargo-nexus.sh test -p nexus-cli --test cli_daemon agent_report` | passed | 1 end-to-end report/inspect test |
| temp-HOME `nexus skill setup/status/remove/show`, `__internal skill`, `session-start` | passed | generated files/hooks inspected; no real user configs touched |
| `node --input-type=module --check < crates/nexus-cli/assets/nexus-opencode.js` | passed | plugin syntax |
| `./scripts/check.sh` | passed | exit 0; 1125 passing tests, clippy `-D warnings`, fmt, static validation, i18n, shell syntax |
| `NEXUS_VISUAL_TEST_SKIP_BUILD=1 ./scripts/visual-test.sh --out /tmp/it178-visual ...` | failed (exit 3) | build passed but harness found no on-screen window; horizontal captures identical before/after the OSC command |
| `python3 scripts/visual_test.py --out /tmp/it178-vertical --seed-config <user config copy> --wait 5 --quit-after-ms 7000` | passed | exit 0, 12 app captures; `/tmp/it178-vertical/app-captures/app-0009.png` shows the vertical rail, blank traffic-light band and header spacer, no visual change |
| `./scripts/cargo-nexus.sh test -p nexus-ui --lib agent_` | passed | 2 tests after the drag follow-up |
| `./scripts/cargo-nexus.sh check -p nexus-ui -p nexus-app` | passed | after removing `native_window.rs` and adding vertical drag surfaces |
| `./scripts/package-macos.sh` | passed | exit 0, `verify-package` OK (22 checks); rebuilt bundle copied to `/Applications/Nexus Terminal.app`, `codesign --verify --deep --strict` passed |

## Commands

- `./scripts/check.sh` — full workspace gate; passed.
- `./scripts/cargo-nexus.sh test -p nexus-terminal --lib -- osc_7501 prompt_start_clears_transient_agent_state apply_agent_status`
- `./scripts/cargo-nexus.sh test -p nexus-ui --lib -- agent_title_overrides agent_status_ring`
- `./scripts/cargo-nexus.sh test -p nexus-cli` and `./scripts/cargo-nexus.sh test -p nexus-cli --test cli_daemon agent_report`
- `node --input-type=module --check < crates/nexus-cli/assets/nexus-opencode.js`
- Temp-HOME CLI checks: `nexus skill setup --dry-run`, `nexus skill setup`, `nexus skill status --json`, `nexus skill remove`, `nexus __internal skill`, `nexus __internal session-start --agent claude|gemini`.
- `NEXUS_VISUAL_TEST_SKIP_BUILD=1 ./scripts/visual-test.sh --out /tmp/it178-visual ...` — visual harness failed to find the window (exit 3).
- `python3 scripts/visual_test.py --out /tmp/it178-vertical --seed-config <user config copy> --wait 5 --quit-after-ms 7000` — vertical-tab visual capture; passed (exit 0).
- `./scripts/package-macos.sh` — macOS bundle rebuilt and verified; copied to `/Applications/Nexus Terminal.app`.
- `python3 scripts/static-validate.py`, `python3 scripts/i18n_catalog.py --check`, `python3 scripts/validate-current.py` — run inside `scripts/check.sh`; passed.

## Not done and limitations

- Visual confirmation of the agent ring, agent session title, horizontal dot-title gap, tooltip row
  and vertical-rail non-regression.
- Manual drag check with a real mouse of the macOS window header (horizontal top bar and vertical
  rail band/spacer) and the Settings titlebar; synthetic OS mouse events are blocked here by
  missing Accessibility trust, and tab drag / tab-gap double-click after the drag change only
  compile and are covered by existing logic.
- Loading the generated OpenCode plugin inside a real OpenCode session and exercising generated
  hooks in Claude Code/Codex/Gemini. Only file shape, idempotent merge/remove, syntax and isolated
  CLI behavior were checked.
- Aider integration was intentionally not implemented.
- `scripts/validate-iteration-90.py` (historical, not in `scripts/check.sh`) still checks for the
  removed `native_window` symbols; it was not updated.


## Notes for the next iteration

- Verify the tab ring, horizontal gap, agent title and vertical rail on a visible window; the
  visual stand in this environment exited with `no on-screen window found for the process`.
- Test real macOS header dragging in both tab modes: horizontal top bar gap and traffic-light
  inset, vertical rail top band and rail header blank spacer, Settings titlebar; also tab drag and
  double-click on the tab gap after the `app_owns_titlebar_drag` change. The old
  `scripts/validate-iteration-90.py` is a historical validator and still expects the removed
  `native_window` symbols.
- Run the generated OpenCode plugin inside a real OpenCode session and the generated `SessionStart`
  hooks inside Claude Code, Codex and Gemini CLI to confirm their event/hook formats against the
  installed versions. Re-run `nexus skill status` after agent upgrades.
- Aider was excluded on purpose; decide later whether a different integration path is worth adding.
