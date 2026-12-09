# ADR 0058 — macOS notification clicks route back to the finished pane

- **Status:** accepted (iteration 159)
- **Date:** 2026-12-09
- **Related:** `crates/nexus-ui/src/desktop_notifications.rs`,
  `crates/nexus-ui/src/workspace.rs`, `crates/nexus-app/src/main.rs`

## Context

Completion notifications were delivered with `/usr/bin/osascript display notification`. macOS
attributes such a notification to Script Editor, so clicking it opened Script Editor instead of
Nexus. The notification also carried no identity, so the app could not know which tab or pane had
finished. GPUI 0.3.9 already exposes `App::show_system_notification`,
`App::on_system_notification_response` and a macOS backend built on `UNUserNotificationCenter`.

## Decision

1. **macOS delivery goes through GPUI, not `osascript`.** The completion path calls
   `cx.show_system_notification(SystemNotification { tag, title, body, actions: [] })`. The
   notification is then attributed to the Nexus bundle, and GPUI's delegate receives clicks.
2. **The tag carries the target.**
   `nexus-completion:<session_id>:<pane_key>` identifies the session and the stable pane key. The
   tag is the only cross-process identity needed; no extra registry is written to disk.
3. **The response handler activates the app, the window and the tab.**
   `nexus_ui::focus_notification_target(tag, cx)` activates the app, activates the first window,
   finds the session/tab/pane by tag and focuses that pane. The handler is registered once in
   `nexus-app` so it can reopen a window when the app is resident with none.
4. **Workspace discovery is thread-local.** GPUI delivers responses on the foreground executor;
   the most recently created `WorkspaceView` is stored as a `WeakEntity` in a thread-local, which
   keeps the notification path free of a global mutex and of stale strong references.
5. **Other platforms keep their existing notifier.** Windows uses a silent PowerShell toast; Linux
   and FreeBSD use `notify-send`. Only the macOS branch changed.

## Consequences

- A click lands on the terminal that finished, including when the window is minimized.
- Dev builds started with `cargo run` cannot register with `UNUserNotificationCenter` (no bundle
  identifier); GPUI logs this and shows nothing. The click path must be verified from a bundled
  `.app`.
- Authorization denial does not surface a callback from GPUI's API. The in-app unread dot and the
  notifications panel remain the fallback; no separate permission UI is added in 159.
- The tag format is a stable contract: changing it requires updating both the producer and the
  focus parser together.

## Alternatives considered

- **Keep `osascript` and add a click handler.** Rejected: Script Editor owns the notification; the
  app never receives the click.
- **Use a global notification registry keyed by an opaque id.** Rejected for 159: the tag already
  carries stable ids, and a registry adds persistence and cleanup for no user-visible gain.
