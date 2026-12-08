# ADR-0050: Layout mutation waits for daemon-owned layout

**Status:** accepted
**Date:** 2026-12-09
**Iteration:** 156A decision, implementation owned by **156C**
**Working document:** `docs/working/nexus-terminal-iteration-156C-working.md`

## Context

Rex's server owns sessions, windows, blocks and their layout. Its CLI can create a session
(`rex new`), open a window (`rex run`) or split a block (`rex split`) while no GUI is connected,
because the server is the only layout authority and the app renders server state. The Rex model is
recorded in `tmp/REX_CLI_RESEARCH.md` (§2, §3, §7).

Nexus 156 moved PTYs, the VT model, projection and the archive into `nexus-daemon`, but deliberately
left layout in the GUI:

- `nexus-domain::SessionRecord`, `nexus-ui`'s `Tab` and `SplitTree`, and
  `SessionTopologyStore` are GUI-owned and persisted by the GUI (`open-sessions.json`).
- The daemon knows panes by stable `pane_key` and presentation `PaneMeta`, but not which tab owns
  which split, which tab is active or how to restore a session.
- 156A now mirrors the existing workspace-session identity into `PaneMeta` (`ls`, `whoami`, `-s`),
  but it does not create or move layout.

`nexus new`, `nexus run` and `nexus split` therefore cannot be implemented as a thin CLI extension.
They require an answer to "who owns layout?" before any command shape is designed.

## Decision

Layout mutation is deferred out of 156A and assigned to **156C** (not 157/158). The daemon remains
the PTY/VT owner; the GUI remains the layout owner for now. 156A only exposes existing layout
through read-only discovery, input, capture and wait, plus the `PaneMeta` session mirror. 156B is
the independent tray iteration. Remote transport stays 157; cleanup stays 158.

The next layout iteration must move layout authority to the daemon rather than bolt commands onto a
GUI-owned tree:

1. Model sessions, tabs, split trees and active focus in a daemon-owned, serializable layout state
   (the domain can host the tree; the GUI becomes a renderer/adapter).
2. Persist that state with the daemon (or a store the daemon owns), so a CLI-created session
   survives closing the app and a daemon restart.
3. Let the GUI adopt daemon changes while open and re-render on layout events; keep exactly one
   writer to the layout state.
4. Only then add `nexus new|run|split` with `--cwd`, `--env`, `--split`, `--ratio`,
   `--focus=false`, `--keep-open` and `--wait` semantics matching Rex where they make sense.

Until that lands, the CLI must not create hidden or GUI-invisible panes and must not write a second
layout snapshot.

## Alternatives

- **CLI sends layout requests to a connected GUI client (Rex's `-C` client actions).** Rejected as
  the primary model: it fails the "CLI works with the GUI closed" contract, loses persistence when
  no client is connected, and needs request/response correlation and focus policy for every action.
- **Daemon creates append-only headless panes now, GUI adopts them later.** Rejected: two layout
  stores would disagree (order, focus, close, restore), and a pane the GUI never adopts is invisible
  work that the user cannot manage.
- **Implement only `nexus new` and defer split.** Rejected for 156A: `new` alone still requires the
  daemon layout model and restore path; a half model would fix the schema before the tree design is
  settled.

## Consequences

- Easier: 156A stays a thin, low-risk client and the delivered 156 daemon lifecycle is not reopened.
- Harder: the next iteration is a real migration of `SplitTree`/`SessionTopologyStore` ownership,
  not a command addition; expect GUI persistence and restore tests to change.
- Must be verified later: exactly one layout writer; CLI-created sessions visible in an open GUI;
  CLI-created sessions restored after both GUI and daemon restart; no duplicate or orphan panes.
- Temporary limitation: `nexus ls` is accurate now, but `nexus new|run|split` do not exist. The
  CHANGELOG, working document and iteration report say so explicitly.
