# Working document: iteration 156B — menu-bar control for background sessions

> **Document status: PLANNED — not started (deferred from 156 with the user's approval).**
> Written 2026-12-09 while closing 156A. Predecessors: 156 (local daemon) and 156A (CLI); decision
> context in `docs/adr/0048-local-daemon-owns-ptys.md`. This is the **tray** worklog.
> Numbering: 156B stays the tray; 156C is the separate layout-ownership migration. The tray does
> not depend on 156C and can land before or after it.

## 1. Objective

Give the resident macOS app a menu-bar control surface for the background daemon, so status and
recovery do not require opening a terminal window or the command palette.

User-visible contract:

1. A menu-bar icon is present while a local daemon is running/connected, including when the last
   window is closed.
2. Opening the menu shows the same facts as **Background Sessions: Status**: PID, endpoint,
   protocol, panes, clients and idle timeout, or the recorded-but-unreachable state.
3. Actions mirror the palette: **Start**, **Reconnect**, **Restart (Ends Sessions)** and
   **Stop (Ends Sessions)**. Destructive actions keep the existing confirmation semantics.
4. **Open Nexus Terminal** brings back the existing window instead of creating a duplicate.
5. Quit entries match the app menu: **Quit Nexus Terminal** and **Quit & Kill Background Sessions**.
6. The tray never owns a PTY, session or layout; it is a thin command surface over
   `nexus-client`.

## 2. Current state (verified in code)

The 156 daemon and its in-app controls already exist; only the native menu-bar shell is missing.

| Concern | Current behaviour | Code |
|---|---|---|
| App survives window close | Packaged macOS builds stay resident, Dock click reopens the window | `crates/nexus-app/src/main.rs`: `keeps_running_without_windows`, `on_window_closed`, `on_reopen` |
| Reopen path | `open_main_window` restores the session set; a second window is not the model | `crates/nexus-app/src/main.rs`: `open_main_window` |
| Background controls | Palette actions only, visible only when a window exists | `crates/nexus-ui/src/actions.rs` (`BackgroundSessions*`), `crates/nexus-ui/src/workspace.rs` |
| Client control API | Global start/stop/restart/reconnect/status already implemented | `crates/nexus-client/src/lib.rs`: `global`, `start_global`, `stop_global`, `restart_global`, `reconnect_global`, `DaemonClient::status` |
| App menu | GPUI native menu, no status item | `crates/nexus-app/src/main.rs`: `configure_native_application` |
| Native dependencies | `objc2` and `objc2-app-kit` are available, but only `NSApplication`, `NSEvent`, `NSResponder`, `NSWindow` features are enabled; no `NSStatusBar`/`NSStatusItem` feature | `Cargo.toml`, `crates/nexus-ui/Cargo.toml` |
| Tray library | No `tray-icon`, `muda` or equivalent dependency | workspace manifests |
| Daemon lifetime | A connected GUI client keeps the daemon alive; the daemon idle-exits only after the last client and no live panes | 156 daemon/ADR 0048 |

What is already done, and therefore not 156B work:

- the resident (window-closed) macOS lifecycle;
- the client API for every tray action;
- the palette command labels and two-step destructive confirmations;
- the status text and endpoint/record fallback.

## 3. Decisions proposed for 156B

| ID | Decision | Status |
|---|---|---|
| B-D1 | Implement a native macOS `NSStatusItem` through `objc2-app-kit`; do not add a cross-platform tray crate in this iteration. | proposed |
| B-D2 | The tray lives in `nexus-app` (process/app level), not `nexus-ui`; it calls `nexus-client` and GPUI app actions, never session internals. | proposed |
| B-D3 | Show the item while a daemon is connected or a daemon record is reachable. In pure in-process mode with no daemon record, hide it. | proposed |
| B-D4 | Build the menu from the same command model as the palette. Do not duplicate labels/confirmation logic in AppKit. | proposed |
| B-D5 | Refresh status on `menuWillOpen` and after each action; no permanent polling timer. Destructive actions keep the existing two-step confirmation. | proposed |
| B-D6 | **Open Nexus Terminal** uses the existing reopen path (`open_main_window`/`on_reopen`), not a second window model. | proposed |
| B-D7 | The tray is a transient observer: never hold a second long-lived client just to show status, so it cannot by itself keep an otherwise idle daemon alive. | proposed |
| B-D8 | Use a monochrome template image for the menu bar; set an accessibility label and menu item titles. | proposed |
| B-D9 | Linux/Windows tray integration is deferred to a platform follow-up; 156B is macOS-first, matching the packaging focus. | deferred |
| B-D10 | Background-completion notifications from the tray are out of scope; 156B is status and control only. | deferred |

## 4. Staged plan and status

| Stage | Work | Status | Gate / evidence |
|---|---|---|---|
| B0 | Spike: create/retain `NSStatusItem`, attach an `NSMenu`, dispatch one item back into GPUI on the main thread. Confirm the correct objc2 feature set and callback/thread model. | **planned** | A throwaway windowless build toggles a log line from the menu; no production code merged until this passes. |
| B1 | Add `TrayController` in `nexus-app`: install on app start, retain the status item/menu, show/hide on daemon state, remove on quit. | **planned** | Icon appears with a live daemon and disappears after Stop; no leak across window close/reopen. |
| B2 | Status model: reuse/refactor the palette's status summary so the tray and palette print the same PID/endpoint/protocol/panes/clients/idle facts. | **planned** | Unit test over reachable, recorded-but-unreachable and no-record states. |
| B3 | Open/focus action: reopen the existing window, activate the app, do not spawn a duplicate window. | **planned** | Manual: close window → tray → Open; exactly one window, same panes. |
| B4 | Start and Reconnect actions using `nexus_client::start_global`/`reconnect_global`; switch new panes to the daemon. | **planned** | Manual: inproc → Start → new pane is daemon-backed; reconnect after a killed socket recovers. |
| B5 | Restart and Stop actions with the existing destructive semantics (second invocation/two-step confirmation), then refresh the icon/menu. | **planned** | Manual: cancel leaves sessions; confirm ends them and hides the icon. |
| B6 | Error and accessibility pass: unreachable-record item, disabled states, menu validation, VoiceOver labels, keyboard access. | **planned** | Accessibility inspector labels are meaningful; no dead menu item. |
| B7 | Tests: unit-test the tray state machine/menu model; add a macOS manual checklist; extend the visual harness only if it can see the status item. | **planned** | State-machine tests pass; manual checklist recorded in the report. |
| B8 | Packaging/docs: no new entitlement expected; confirm signing and launchd ownership unchanged; update CHANGELOG/ADR/report. | **planned** | `package-macos.sh` output signs and launches; tray works from `/Applications`. |
| B9 | Linux/Windows tray | **deferred** | Platform follow-up; needs a separate decision for AppIndicator/NotifyIcon and their event loops. |
| B10 | Background-completion notifications | **deferred** | Not required for control; needs notification policy and permission UX. |

## 5. Acceptance checklist

- [ ] Icon appears while the daemon is running/connected; it is absent in pure in-process mode.
- [ ] Closing the window keeps the app resident and the icon usable; Open restores the same panes.
- [ ] Status matches `nexus status --json`/the palette (PID, endpoint, protocol, panes, clients,
      idle timeout).
- [ ] Start and Reconnect work from a windowless app without creating a second daemon.
- [ ] Restart and Stop require the same confirmation as the palette and end sessions only on confirm.
- [ ] Start after Stop shows the icon again; an unreachable record is visible and recoverable.
- [ ] Tray actions never attach a pane, resize a pane or steal focus.
- [ ] Quit and Quit & Kill keep the existing lifecycle semantics.
- [ ] VoiceOver announces the icon and every item; the icon uses a template image.
- [ ] No new tray dependency, no protocol change, no session/layout ownership in the tray.

## 6. Risks and open questions

| Risk / question | Handling |
|---|---|
| AppKit target/action callbacks do not run on GPUI's main-thread executor | Resolve in B0 before building the controller; use the existing GPUI dispatch/action path, not direct entity mutation. |
| Retaining `NSStatusItem`/`NSMenu`/target in Rust | Keep one owning struct in `nexus-app`; test window close/reopen and app quit for leaks/crashes. |
| Two control surfaces drift (palette vs tray) | Build both from one command/status model; a shared test table asserts labels and confirmations. |
| Restart/Stop confirmation is awkward in a menu | Use the palette's two-step semantics (second invocation within the window) or a native alert; decide in B0/B5. |
| Tray icon keeps the daemon alive | Tray must use transient status probes and the existing global client only; verify idle-exit behaviour with the window closed. |
| Daemon started by CLI or absent | Show a recorded-but-unreachable state with Start/Reconnect; hide when there is no daemon and the app is inproc. |
| GPUI/macOS upgrades | Pin objc2-app-kit features; revalidate the generated NSStatusItem API on upgrade. |
| CI has no menu bar | Unit-test the model; record a manual macOS checklist and screenshots in the report. |
| Future 156C layout events / 157 remote endpoints | Tray stays local daemon control; do not add per-window layout or multi-server menus here. |

## 7. Reconciliation before implementation

Later iterations (especially 156C layout and 157 remote) can move the code below. Re-check these
anchors and update the plan before writing code:

1. `crates/nexus-app/src/main.rs`: `keeps_running_without_windows`, `on_reopen`, `on_window_closed`,
   `open_main_window`, `configure_native_application`, `quit_nexus`, `quit_and_kill_background`.
   If 156C changes window/layout restoration, Open must call the new path.
2. `crates/nexus-client/src/lib.rs`: `global`, `start_global`, `stop_global`, `restart_global`,
   `reconnect_global`, `DaemonClient::status`. If 156C/157 adds endpoint/session selection, decide
   whether the tray stays local-only.
3. `crates/nexus-ui/src/actions.rs` and `workspace.rs`: `BackgroundSessions*` actions and their
   confirmation logic. Reuse the command model; do not copy labels or semicolon rules.
4. `Cargo.toml`/`crates/nexus-ui/Cargo.toml`: current `objc2-app-kit` 0.3.2 features. Add only the
   NSStatusBar/NSStatusItem/NSMenu features the spike proves necessary.
5. `crates/nexus-app/src/cli_path.rs`: PATH publication starts at app startup; tray installation
   should follow the same short-lived, failure-tolerant pattern.
6. Daemon lifecycle: verify the connected-client count and idle timeout in 156's daemon after a
   windowless app period; the tray must not create an always-on client.
7. Packaging: `scripts/package-macos.sh` signs nested binaries and the server app. A tray has no
   separate binary, but verify the app still launches and signs after the change.

If any of these moved, record the new anchor in this document before starting B1; do not rely on
line numbers from this plan.

## 8. Dependencies and status summary

- Depends on: 156 (done), 156A (done), `nexus-client` global API (done).
- Independent of: 156C (layout), 157 (remote), 158 (cleanup).
- Status: **planned, not started**. Deferred from 156 with user approval; palette controls are the
  current ship surface.
- Recommended order: 156B can ship before or after 156C. If only one stream exists, 156C is the
  critical path for `new/run/split`; 156B is a bounded UI iteration and can follow it.
- Effort: about 3–5 focused days for macOS, including the B0 spike and manual menu-bar verification.
