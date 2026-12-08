# ADR-0049: `nexus` is a thin client of the local daemon

**Status:** accepted
**Date:** 2026-12-08
**Iteration:** 156A

## Context

Iteration 156 moved PTYs, the VT model, projection and the archive into `nexus-daemon`, and the GUI
became a rendering client. Agents and scripts still had no way to discover sessions, type into a
pane, capture its screen or wait for completion without driving the GUI. Rex solves this with a
public CLI that speaks the same server protocol as its app; the useful part of that contract is
recorded in `tmp/REX_CLI_RESEARCH.md`.

The CLI must not become a second terminal implementation: a second VT model or a second PTY would
disagree with the GUI and the archive, and every new command would need to be implemented twice.

## Decision

Ship `crates/nexus-cli` as the `nexus` binary. It depends on `nexus-ipc` and `nexus-client` only —
never on `nexus-ui`, GPUI or `nexus-session`'s process/PTY layer. All state comes from the daemon:

- `status`, `ls`, `inspect`, `whoami` read `ServerStatus`, `ListSessions`, `ListPanes` and the
  environment context.
- `send` writes `ClientMessage::Input` (exact bytes) or `PaneCommand::Submit` (`--submit`, one
  semantic command with a block id). `send-key` maps a small explicit key table to bytes.
- `capture` uses a new read-only `CapturePane` request. It returns the current viewport, the active
  block and the projection snapshot without attaching the client, claiming resize ownership or
  changing focus.
- `wait` uses `WaitPane`; the daemon tracks the last child exit code, so waiting after the process
  already ended still returns it.
- `events` uses a read-only `Subscribe` request. Lifecycle events are streamed as NDJSON and
  flushed per line; viewport frames are opt-in with `--frames` so a watcher cannot accidentally
  receive the whole terminal stream.
- `server start|status|stop` and `completion` cover the operator surface.

Protocol version is now 2. Target resolution is client-side and pure: exact immutable id → label
(case-insensitive) → 1-based position → unique id suffix of at least four characters. Ambiguity is
exit 3 before any mutation. Exit codes are 0 success, 1 command error, 2 bad command line, 3
target not found/ambiguous, 4 daemon unavailable.

The packaged macOS app ships `nexus` next to the GUI and next to the daemon inside
`Nexus Server.app`. Inside daemon-owned shells the daemon prepends its own directory to `PATH` and
exports `NEXUS_PANE_KEY`, `NEXUS_TAB_ID`, `NEXUS_SERVER` and `NEXUS_BIN_DIR`. On startup the
installed app publishes or repairs `~/.local/bin/nexus` on a short-lived background thread; a real
file at that path is never overwritten. Debug and unpacked bundles do not touch the user's PATH.

## Alternatives

- **A second daemon or in-process PTY in the CLI.** Rejected: it would fork terminal semantics,
  duplicate scrollback and make GUI/CLI state diverge.
- **Attach the CLI with `AttachPane` for capture.** Rejected: attaching claims resize ownership and
  would make the GUI's geometry requests stale after `nexus capture`.
- **JSON-RPC over a second socket.** Rejected: one versioned protocol keeps the GUI, CLI and future
  SSH bridge on the same contract.
- **Auto-install into `/usr/local/bin`.** Rejected: it needs sudo and would surprise users; the
  per-user `~/.local/bin` link matches Rex.

## Consequences

- Easier: a new command is parsing + one `run` function over an existing client method; scripts and
  agents get stable ids, JSON and exit codes without a GUI.
- Harder: protocol changes must keep the CLI and GUI in lockstep; `PROTOCOL_VERSION` is bumped when
  an older peer cannot decode a request.
- Portability: the CLI is checked and unit-tested natively on Linux and Windows in CI. The macOS
  app and packaging remain the first verified host; `~/.local/bin` publication and the Windows
  daemon transport are separate follow-ups.
- Deferred: layout mutation (`new`/`run`/`split`), rename/kill, remote servers, and `api` remain
  out of 156A because the daemon still keeps layout in the GUI. The layout-ownership migration is
  specified in ADR-0050 and owned by 156C; it is not a thin command addition.
- The GUI mirrors its existing workspace session into `PaneMeta` on the topology clock, so `ls`,
  `whoami` and `-s` report the real session while the GUI keeps layout authority. Legacy panes
  without that metadata fall back to tab grouping, never to one group per process session.
