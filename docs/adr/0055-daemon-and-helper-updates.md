# ADR 0055 — Daemon and remote-helper updates without a manual kill

- **Status:** accepted (iteration 156C)
- **Date:** 2026-12-09
- **Related:** ADR-0048 (local daemon owns PTYs), ADR-0051 (remote SSH transport),
  ADR-0053 (daemon-owned layout), ADR-0054 (protocol 4/color break), 156C working document

## Context

An app update replaces the files in `/Applications/Nexus Terminal.app`, but macOS keeps the
already-running `nexus-daemon` process alive. Before this decision the new app connected with
`PROTOCOL_VERSION = 4`, received `Protocol: protocol 4 is not supported; this daemon speaks 2`,
returned `Unavailable`, and silently fell back to in-process sessions. The old daemon kept the
socket, so the user had to find and quit it by hand. Remote Linux helpers had the same problem:
`nexus server install` could update them, but nothing did so automatically when the installed app
was newer.

Rex solves this with a versioned server bundle, `rex server stop` that "works with a server of any
version", `--if-idle`, and saved sessions restored by the next server. Nexus does not need Rex's
versioned directories, but it needs the same contract: a client must be able to ask any older
daemon to report and exit, and replacement must be automatic when the app starts.

## Decision

1. **Lifecycle control is a stable, version-independent wire channel.**
   `ClientMessage::Control { action }` and `ServerMessage::Control(ControlReply)` are handled
   *before* `Hello` and are not gated by `PROTOCOL_VERSION`. `CONTROL_API_VERSION = 1` covers
   `Status`, `Shutdown` and `ShutdownIfIdle`. Future terminal-protocol bumps must keep these
   variants and their semantics; new reply fields must be optional (`#[serde(default)]`).
2. **Old daemons are retired through the socket, never by PID.** Protocols 1–4 kept the same
   `Hello`, `ServerStatus` and `Shutdown { KillAll }` shapes. A new client reconnects with the old
   protocol number (learned from the rejection text or the daemon record) and sends a normal
   shutdown. A PID from a record is never signalled: it may have been reused by another process.
3. **Every replacement waits for the endpoint to close.** Only then does it spawn this build's
   daemon. If the old listener is still open, the spawn is refused instead of racing a second
   daemon onto the same path.
4. **Staleness is protocol age or product-version age.** An older protocol is always stale. The
   same protocol with an older numeric product version is also stale, so normal app updates run
   the new binary rather than waiting for a protocol break. A newer daemon is never downgraded.
5. **Policy is explicit.**
   - `IdleOnly` (CLI, `nexus server start`, explicit GUI Start): replace only when the old daemon
     has no live pane and no other client. A busy daemon returns `DaemonError::Outdated` with the
     pane/client counts and an actionable restart hint.
   - `ReplaceOutdated` (GUI startup): retire an older daemon even when it owns panes. The app
     restores the daemon-owned layout and archive and reattaches fresh shells; this is the
     automatic update path users see.
6. **Idle exit follows the Rex vocabulary without changing the default.**
   `--idle-timeout N` remains the grace period (15 s from the app, `0` = never for the remote
   systemd unit). `--exit-empty` stops immediately when no pane and no client remain. A live pane
   intentionally keeps the daemon alive, matching the fact that a terminal with a running program
   is not empty.
7. **Remote helper identity is the binary digest, not only semver.**
   The app compares SHA-256 of its bundled Linux helper with the remote
   `~/.local/bin/nexus-daemon`. A local rebuild with the same version string still updates. The
   upload is atomic (`cat > .new`, `chmod`, `mv`) and the user service restarts only when the
   remote daemon reports no live panes and no clients, unless `--force` is given.
8. **Automatic remote updates run in the background.** The app starts one updater thread after
   local startup. It waits 20 s, checks every stored host, retries every five minutes, logs
   outcomes, and never blocks a window. `NEXUS_DISABLE_HELPER_UPDATER=1` opts out. The blocking
   operation is also exposed as `nexus server update [HOST|--all] [--force]`.
9. **No versioned local server directories.** The app bundle is the install medium; the OS
   replaces it. The daemon binary is not copied into the data directory, and old versions are not
   retained. Atomic replacement plus the daemon-record handshake is enough for one local process;
   versioned directories would add cleanup and signing complexity without a rollback feature the
   app actually uses. Remote helpers likewise keep one atomic file; the digest is the version.
10. **GUI and CLI share one local endpoint.** The app auto-replaces at startup; the CLI attaches,
   starts or explicitly restarts the same daemon. Remote hosts remain separate endpoints reached
   over SSH and are never auto-killed by a local lifecycle action.

## Consequences

- A new app can recover from any daemon produced by protocols 1–4 and from future daemons that
  keep control API v1.
- An app update that keeps the same protocol but bumps the version now replaces the old daemon;
  users do not need to quit it manually.
- Replacing a busy daemon ends its panes. The GUI treats this as an update and restores the
  layout; the CLI refuses unless the user runs `nexus server restart` or `--force`.
- Remote helper updates are deferred while the remote daemon is busy. The next five-minute cycle
  updates it when the last pane/client disconnects.
- There is still no live PTY handoff. Shell processes end on replacement; scrollback/layout are
  restored from the archive. This is the same user-visible trade-off as stopping a Rex server.
- A future client that cannot inspect a daemon at all reports a clear "quit it once" error instead
  of guessing or signalling a PID.

## Alternatives rejected

- **`kill(pid, SIGTERM)` from the record.** Fast, but a stale record can point at a reused PID and
  kill an unrelated process. Socket control also lets the daemon flush its archive.
- **Versioned `Nexus Server.app` directories like Rex.** Rex needs them because its server is a
  large app bundle with saved-session schema migrations. Nexus has one binary and an app bundle
  the OS already versions; the extra copy/cleanup and code-signing surface buy nothing today.
- **Always auto-replacing, including the CLI.** A CLI call could kill a user's shells with no GUI
  to restore them. The CLI therefore uses `IdleOnly` and offers an explicit restart.
- **Auto-killing remote daemons on every version mismatch.** Remote sessions may belong to a
  different account or a long-running job. Deferred, idle-only update plus an explicit override is
  the safe default.
- **Bumping `PROTOCOL_VERSION` for lifecycle.** That would recreate the original deadlock: the
  client that needs to stop the daemon cannot speak to it.
