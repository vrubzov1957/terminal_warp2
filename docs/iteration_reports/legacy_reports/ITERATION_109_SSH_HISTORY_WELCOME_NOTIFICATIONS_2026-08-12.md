# Iteration 109 — SSH host history, remote welcome preservation and desktop completion notifications

Date: 2026-08-12

## Scope and source roles

This iteration starts from the explicitly supplied `archive_v108.zip`, which is the authoritative repository snapshot. `ch_roadmap_1-11.md` is used as the product/architecture guide: local and remote context must not be mixed accidentally, terminal blocks remain a projection of the real PTY/session, and optional ergonomics must degrade safely. `warp_v1_big.zip` is reference material only; its source is not merged into Nexus. The useful architectural pattern taken from that reference is separation between a terminal/block completion event and a platform notification dispatcher.

The iteration addresses three related daily-driver defects without replacing the terminal/session architecture:

1. Up/Down history in an SSH pane must be scoped to that saved host and shared by every tab for the same host.
2. SSH connection/login greeting bytes consumed before the interactive terminal must remain visible as a separate remote welcome card.
3. A structured command that finishes while its GPUI window is not active should trigger a system desktop notification, with sound where the platform backend supports it.

## SSH host-scoped history

### Root cause

The persistence layer already has the correct identity: SSH commands are recorded under `session_template_id = ssh:<host-id>` with `remote_context = true`. The remote prefetch path also already queries this exact template.

The regression was constructor ordering. A fresh managed pane began with `ProjectionSnapshot::empty`, whose default identity is local shell. `prefetch_shell_history()` runs before the asynchronous PTY/session worker attaches its first real snapshot, so a newly-created SSH pane could enter the local shell-history branch during this window.

A second gap affected two SSH tabs that were already open: each tab prefetched persistent history only once. A command typed in tab A was persisted correctly, but tab B's Up/Down list did not have a live same-host source until it was reopened/refetched.

### Correction

- Fresh managed panes seed `pane_kind` from the already-known `SessionCommand` before any history prefetch or PTY attach.
- SSH pane identity also seeds `cwd_is_remote`; `ProjectionEngine::set_pane_kind` keeps that invariant authoritative before OSC 7 later refines an exact remote CWD.
- Cold/open/reopen history continues to use SQLite and remote `.bash_history`/`.zsh_history` import filtered by `ssh:<host-id>`.
- Up/Down for SSH additionally reads the bounded in-memory Nexus hot cache filtered by the same exact session-template ID and `remote_context = true`. That makes a command recorded in one tab visible to sibling tabs without a database poll or UI-thread I/O.
- Local Up/Down behavior is not widened. Other SSH host IDs and local commands are excluded by the same template/remote filters.
- `Ctrl+R` keeps the existing persistent search path, now with correct remote identity already available from pane construction.

The stable host UUID is the scope key. Host label, hostname text, CWD and command content are not used to infer identity.

## Remote welcome preservation

### Root causes

Nexus intentionally uses a shared system-OpenSSH ControlMaster. Two pre-terminal paths can therefore receive remote greeting data before the final interactive PTY channel:

- the initial `ssh -M -N` ControlMaster handshake has piped `stderr`; connection-level SSH Banner text can arrive there and was previously retained only for error diagnostics;
- Enhanced Remote runs a bounded Bash capability probe before opening the interactive launcher. Successful probe `stderr` was discarded, and the old probe parser required stdout to begin exactly with `NEXUS_BASH:`, so greeting/MOTD bytes before that marker could both disappear and make capability detection brittle.

The ordinary interactive PTY may still emit additional MOTD/login output. That path was already projected as startup output and remains unchanged.

### Correction

- Successful ControlMaster greeting bytes are captured once, bounded to 32 KiB, without logging their contents.
- The known local OpenSSH `Warning: Permanently added ...` line is excluded so local trust diagnostics are not mislabeled as server welcome text.
- Enhanced Bash probing now finds its exact `NEXUS_BASH:` marker after optional leading stdout, validates the version as before, and preserves bounded pre-marker stdout plus successful probe stderr as startup output.
- ControlMaster and probe greeting bytes are combined with a hard upper bound and carried in `SshTerminalSpec` → `SessionCommand`.
- The projection worker feeds this pre-session output into the existing terminal projection before the first PTY byte and before any command block exists.
- Nexus reuses the existing SSH startup presentation (`Remote server welcome`) rather than creating a second terminal grid or attaching the greeting to the first command's output.

This preserves the one-authoritative-terminal/projection model: the welcome card is startup transcript data, not a synthetic command and not a second PTY.

## Desktop completion notifications

### Reference architecture and Nexus boundary

The supplied Warp source keeps block-completion detection separate from platform desktop-notification delivery. Nexus now follows the same boundary while using its own GPUI/session model.

The terminal pane detects only a semantic lifecycle edge for the same block (`Submitted/Running/RunningUnconfirmed` → terminal state). At that point it checks `Window::is_window_active()`. No notification is emitted when that window is the operating-system-focused window.

A process-wide `DesktopNotificationService` owns a bounded queue and a dedicated worker thread. The GPUI thread only performs `try_send`; platform process/notification work cannot block terminal paint, PTY reading or the native composer.

### Platform delivery

- macOS: Notification Center request through the built-in `/usr/bin/osascript` `display notification` command, with the default notification sound requested. User-derived strings are escaped as AppleScript string data; terminal command text is not included at all.
- Linux/FreeBSD: `notify-send` with app name/urgency and a freedesktop sound-name hint. Delivery and audible sound remain subject to the desktop notification daemon.
- Windows: built-in PowerShell/Windows Runtime toast bridge with a static script and title/body passed as process arguments; Windows default toast audio is left enabled.
- Other platforms: an explicit unsupported error is logged by the worker rather than affecting terminal execution.

The notification queue is bounded. If it is full or the worker/backend is unavailable, Nexus drops only the notification and logs the delivery problem; command/session state is unaffected.

### Privacy and trigger semantics

Notification text deliberately does not copy the command line or output because system notifications may be visible on a lock screen. It reports only success, non-zero exit code, cancellation, interruption or failure-to-start.

This feature intentionally requires structured Nexus block lifecycle. Classic SSH fallback does not provide trustworthy semantic remote command boundaries, and Nexus does not reintroduce prompt regex/process-name heuristics merely to manufacture desktop completion events.

## Preserved invariants

- No new Rust dependency was added.
- Local and SSH histories do not share a remote template or infer scope from command/CWD text.
- No SQLite/SFTP/shell-history work was added to the keypress path; same-host live sharing uses the existing bounded hot cache.
- Server welcome bytes remain bounded and flow through the existing startup projection.
- System notification dispatch is outside the GPUI UI thread and backpressured by a bounded queue.
- Notification payloads omit command/output text.
- Existing background-tab unread badges remain independent from desktop notifications: a background tab in an active window can still show its in-app badge without causing a system toast.
- Terminal compatibility, PTY ownership, fullscreen geometry and iteration-59/69 virtualization/repaint contracts are unchanged.

## Validation contract

Dependency-free checks:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-109.py
```

Mandatory native gates on the target development host:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
```

## Manual target acceptance

### SSH history

1. Open local tab L, SSH host A in tabs A1 and A2, and different SSH host B in tab B1.
2. Run unique commands in all four contexts.
3. In A1 and A2, Up/Down must contain A commands from both A tabs and must not show L/B commands.
4. In B1, Up/Down must contain B history only; in L, local behavior must remain unchanged.
5. Close all A tabs, reopen host A and verify previously-entered A commands are still available.
6. Restart Nexus and repeat host A/B separation to validate persistent SQLite scope.

### Remote welcome

1. Connect to an OpenSSH server configured with a connection Banner and/or normal Ubuntu MOTD/login greeting.
2. In Enhanced Remote, confirm the greeting appears once in the separate `Remote server welcome` card before the first command block.
3. Confirm the greeting is not attached to command #1 output and does not appear in command history.
4. Repeat with Classic Remote; startup projection remains populated even though classic terminal rendering owns the terminal surface.
5. Repeat with a host using `AcceptNew`; local `Permanently added ...` client diagnostics must not be presented as server welcome content.

### Desktop notifications

1. Run a command that stays active long enough to switch to another application/window. When it completes, macOS should show a Notification Center toast with sound.
2. Run a non-zero command while Nexus is unfocused and verify the exit-code failure notification.
3. Keep the Nexus window focused and complete the same commands: no system completion notification should appear.
4. Switch only to another tab while the same Nexus window remains focused: preserve the in-app unread badge behavior but do not emit a desktop toast solely because the tab is inactive.
5. On Linux verify `notify-send`/notification-daemon delivery; on Windows verify the PowerShell/WinRT toast path.
6. Confirm notifications contain no raw command/output text.
