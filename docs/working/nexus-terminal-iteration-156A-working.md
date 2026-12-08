# Working document: iteration 156A — `nexus` CLI: the public client of the daemon

> **Document status: DONE (2026-12-09). CLI, protocol extension, PATH publish and packaging are
> implemented and verified.**
> Depends on 156 (`nexus-ipc`, `nexus-daemon`, stable pane keys, `server.status`/
> `session.list`-style messages) and reuses the same protocol. The daemon and GUI must be stable
> before the CLI becomes a public contract.
>
> **Why a separate iteration.** 156 already contains the riskiest change in the arc: moving PTY
> and VT ownership out of the GUI. A CLI is a second public surface with its own compatibility,
> exit-code, JSON and target-resolution rules. Shipping both in one commit would make a daemon
> regression and a CLI contract regression indistinguishable. 156A is therefore a thin-client
> iteration on a frozen 156 protocol, not a second daemon implementation.

## 1. Objective

Ship a `nexus` binary that is a thin client of `nexus-daemon`, matching the useful part of the Rex
CLI contract in `tmp/REX_CLI_RESEARCH.md`:

- an agent can discover where it is, list sessions/panes, open work, send input, capture the
  screen, wait for completion and follow events without a GUI;
- the same actions are available to scripts through stable `--json` and exit codes;
- the GUI and the CLI share one server state, so a command typed by an agent appears in the app and
  vice versa;
- a CLI connection must never own a PTY or a second VT model.

The CLI is not a second terminal and does not parse escape sequences. It calls the daemon's
`PaneCommand`/frame API.

## 2. Contract to keep (even in the MVP)

Copied from `tmp/REX_CLI_RESEARCH.md` with Nexus names:

1. **IDs are immutable; labels are not.** `--json` always prints full IDs.
2. **Target resolution** (`-s`, `-t`/`--tab`, `-p`/`--pane`): full ID → label
   (case-insensitive) → 1-based position → unique ID suffix (minimum 4 chars). An ambiguous target
   changes nothing and exits `3`.
3. **Exit codes:** `0` success, `1` command error, `2` bad command line, `3` target not
   found/ambiguous, `4` daemon unavailable, `130` interrupted.
4. **`--json`** is stable NDJSON for `events`, one JSON object for the rest; diagnostics go to
   stderr. In a pipe, JSON is one line.
5. **Context** is exported into every daemon-owned shell: `NEXUS_PANE_KEY`, `NEXUS_SESSION_ID`,
   `NEXUS_TAB_ID`, `NEXUS_SERVER`, `NEXUS_BIN_DIR`.
6. **`nexus wait`** returns the child's exit code and never changes focus; it is a dedicated
   subcommand instead of a `--wait` flag so the exit-code contract has one implementation.
7. **`send --submit`** writes text plus Enter as one ordered operation; `send` alone writes exactly
   the given bytes.
8. **`capture`** supports `text`, `html` and `vt`; scrollback is fetched from the daemon, never
   re-parsed by the CLI.
9. **`events --json`** is NDJSON and flushes after each event; frame traffic is opt-in with
   `--frames`.
10. **Typed commands only in 156A.** A generic `api` escape hatch and `nexus skill` are deferred
    until they have their own schema/versioning decision.

## 3. MVP commands (156A)

```text
nexus whoami [--json]
nexus ls [--panes] [--json]
nexus inspect SESSION|PANE [--json]
nexus send [-s SESSION] [-t TAB] [-p PANE] [--submit|--stdin] [TEXT]
nexus send-key KEY...
nexus capture [-s SESSION] [-t TAB] [-p PANE] [--format text|html|vt] [--trim]
nexus wait [TARGET] [--for DURATION] [--json]
nexus events [--session SESSION] [--frames] [--json]
nexus status [--json]
nexus server start|status|stop [--json]
nexus version [--json]
nexus completion bash|zsh|fish|powershell
```

Deferred to a follow-up once the daemon owns layout:

```text
nexus new [LABEL] [-- COMMAND...]
nexus run [--split DIR] [-- COMMAND...]
nexus split [-- COMMAND...]
nexus session rename|move|kill
nexus tab new|focus|move|rename|close
nexus pane focus|zoom|move|swap|rename|close
nexus do / nexus api list|describe|call
nexus skill setup|status|remove|show
nexus hosts / -S ssh:// / nexus cp / nexus forward
```

Reason: `new`/`run`/`split` mutate layout, and 156 keeps layout in the GUI. 156A can create a
daemon-owned pane only if the GUI is prepared to adopt it; that adoption is safer after the CLI
contract exists. 156A lists, targets, types and captures what the GUI or daemon already owns.
Moving layout authority is a separate migration, specified in ADR-0050 and owned by
`nexus-terminal-iteration-156C-working.md`; a CLI-to-GUI action bridge was rejected because it
would fail with the GUI closed and lose persistence.

## 4. Architecture

```text
nexus (CLI binary)                     nexus-daemon
  clap parsing (no GPUI)                 same nexus-ipc protocol
  target resolver                        PaneMeta mirror
  JSON/exit-code layer                   PTY + VT + archive
  nexus-client connection
```

- `nexus` is a new `[[bin]]` in a small `nexus-cli` crate (or `crates/nexus-daemon/src/bin/nexus.rs`
  if the dependency graph stays simple). It depends on `nexus-ipc` and `nexus-client`, never on
  `nexus-ui` or GPUI.
- `nexus-client` gains the synchronous request API used by both the GUI and the CLI.
- No shell injection: `send` writes bytes, `send --submit` writes `text + \r`, `send-key` maps a
  small named-key table to escape sequences.
- `whoami` reads `NEXUS_PANE_KEY`/`NEXUS_SERVER`; if absent, it reports the default local server
  and no pane, rather than guessing.

### 4.1 Target resolver

```rust
enum Target {
    Session(SessionSelector),
    Tab(SessionSelector, TabSelector),
    Pane(PaneSelector),
}
```

The daemon returns `PaneInfo` with key/IDs/labels; the resolver runs client-side so ambiguity is
reported before any mutation. A label match that returns two panes is exit `3`.

### 4.2 JSON schemas (stable subset)

```json
{"sessions":[{"session_id":"…","label":"…","panes":2,"alive_panes":2}]}
{"pane_key":"…","process_session_id":"…","process_pane_id":"…","label":"shell","cwd":"…"}
{"events":[{"type":"pane_frame","pane_key":"…","revision":42}]}
```

Full IDs are never shortened in JSON. Human tables may shorten them.

## 5. Phases

### Phase 0 — Freeze 156

- Confirm the final `Request`/`Response` names and target metadata.
- Add `nexus-client::request_sync` if the GUI path does not already expose it.
- Add `NEXUS_PANE_KEY`/`NEXUS_SERVER`/`NEXUS_BIN_DIR` to daemon-owned shells.

### Phase 1 — Read-only CLI

- `version`, `status`, `whoami`, `ls`, `inspect`, `capture`, `events`.
- JSON and exit codes; no mutations.

### Phase 2 — Input

- `send`, `send --submit`, `send-key`, `wait`.
- Verify ordered input while a TUI is running; no focus steal.
- Measure echo RTT from the CLI and record it.

### Phase 3 — Packaging and portability

- Bundle `nexus` next to `nexus-daemon`; add `NEXUS_BIN_DIR` to `PATH` in daemon shells.
- Shell completions and a man-page-style `--help`.
- Publish `~/.local/bin/nexus` from the installed macOS app; add native Linux/Windows CI checks for
  the thin client.

`nexus skill` and the `nexus __internal skill` guide stay with the agent-integration follow-up (see
`tmp/REX_AGENT_INTEGRATION.md`); they need a separate contract from the binary core.

## 6. Acceptance checklist

- [x] `nexus version --json` and `nexus status --json` work with no GUI running — the CLI talks to
      the daemon endpoint; `crates/nexus-cli/tests/cli_daemon.rs` runs a headless daemon.
- [x] `nexus ls --json` returns full immutable IDs and labels; `--panes` lists pane keys.
- [x] `nexus ls`/`-s` group by the GUI's workspace session id/label, mirrored into `PaneMeta`; the
      e2e test asserts one session (`sess-e2e`/`E2E`) for the pane and `ls --panes` reports it.
- [x] A pane created by the daemon is visible to the CLI and GUI through the same `ListPanes`;
      the e2e test spawns the pane in the daemon and observes it from the CLI.
- [x] `nexus send --submit` writes one semantic `PaneCommand::Submit` block and returns before the
      program exits; plain `send` writes exact bytes.
- [x] `nexus capture --format text|html|vt` returns the viewport, active block and snapshot from
      the daemon; HTML/ANSI is rendered from `StyledLine`, not by re-parsing VT.
- [x] `nexus wait` returns the child exit code, including `2` (verified after the CLI exit-code
      contract was finalised; the exit-7 test was renamed to avoid confusing the two contracts).
- [x] `nexus events --json` is compact NDJSON flushed per line; `--frames` is opt-in.
- [x] Ambiguous target → exit `3` before any mutation; resolver unit tests cover exact id,
      label, position and ≥4-character suffix.
- [x] No daemon → exit `4` with an actionable endpoint message.
- [x] `whoami` inside a Nexus shell reports pane/tab/endpoint context; the process session id is
      left to the session runtime.
- [x] CLI never links GPUI and never opens a PTY (`nexus-cli` depends only on `nexus-ipc`,
      `nexus-client`, `nexus-domain`, `nexus-process`; `nexus-session` is a dev-dependency only).
- [x] Packaging, ADR, CHANGELOG, report and tests updated.

## 7. Implementation record

- **Protocol 2.** `Subscribe`, `CapturePane` and `WaitPane` requests; `Capture(Box<PaneCapture>)`
  and `Wait { exit_code, timed_out, alive }` responses. `PROTOCOL_VERSION` was bumped because a
  protocol-1 daemon cannot decode these requests.
- **Read-only observation.** `Subscribe` never attaches and only streams frames/snapshots when
  `frames=true`; `CapturePane` does not claim resize ownership or change focus.
- **Exit history.** The daemon records `last_exit` per pane, so `nexus wait` still returns a code
  when the child finished before the CLI connected.
- **Environment.** Daemon-owned shells get `NEXUS_PANE_KEY`, `NEXUS_TAB_ID`, `NEXUS_SERVER` and
  `NEXUS_BIN_DIR`, and the daemon prepends its own binary directory to `PATH`, so `nexus` resolves
  before the `~/.local/bin` link is installed. `NEXUS_SESSION_ID` remains owned by
  `SessionProfile::bind_runtime`; overwriting it with a workspace id would break shell integration.
- **PATH publication.** `crates/nexus-app/src/cli_path.rs` runs on a short-lived thread at GUI
  startup. It only acts for an app bundle under `Applications`, only replaces a symlink, and never
  overwrites a real file or touches the PATH from a debug/unpacked build.
- **Packaging.** `scripts/package-macos.sh` builds `nexus`, copies it next to the GUI and inside
  `Nexus Server.app`, and signs both copies with the same identity.
- **Session identity is mirrored, not re-owned.** The GUI already has `SessionRecord` ids/labels;
  it now publishes them into `PaneMeta` on the topology clock. `nexus ls`, `whoami` and `-s` use the
  real workspace session. Publication is advisory and off the UI thread; the GUI keeps layout
  authority. Legacy panes with empty metadata group by tab, never by per-pane process session.
- **Portable by construction.** `nexus-cli` has no GPUI, no `nexus-ui` and no PTY ownership; the
  daemon transport is the only platform-specific layer. CI now checks and unit-tests the CLI
  natively on `ubuntu-latest` and `windows-latest`, so a Linux/Windows-only break is caught even
  though the product is verified on macOS first. The PTY/daemon e2e test is Unix-gated because the
  Windows named-pipe transport is still `Unsupported`.

## 8. Evidence

| Check | Result | Where |
|---|---|---|
| CLI unit tests (`target`, `capture`, `keymap`) | 11 passed | `cargo test -p nexus-cli` |
| CLI + daemon e2e (read, send, capture, wait, events, exit 4, whoami/PATH) | 3 passed | `crates/nexus-cli/tests/cli_daemon.rs` |
| PATH installer unit tests | 2 passed | `crates/nexus-app/src/cli_path.rs` |
| Workspace tests | 845 passed, 0 failed, 75 suites | `/tmp/nexus-test-156a-final.log` |
| `cargo clippy --workspace --all-targets -- -D warnings` | passed | `/tmp/nexus-clippy-156a-final.log` |
| `cargo fmt --all` | clean | project toolchain 1.99.1 |
| `python3 scripts/static-validate.py` | passed (172,598 files) | `iteration_156a_contracts()` |
| `scripts/package-macos.sh` | passed | Release bundle and zip in `dist/`. |
| Live installed app | passed | `~/.local/bin/nexus` created in 2 s; CLI `status`/`ls`/`inspect`/`send`/`capture` against protocol-2 GUI daemon. |
| Live session identity | passed | `nexus ls` → `Main`/`00000000-…-0001`; `ls --panes` carries the same `session_id`; `inspect` and `capture -s` select that session; in-pane `whoami` reports it plus the separate process session. |
| Live shell PATH | passed | `command -v nexus` → `/Users/user/.local/bin/nexus`; `nexus version` → `nexus 0.3.0`, protocol 2. |

## 9. Deviations and limitations

- **`--wait` became the `wait` subcommand.** Keeping it as a flag on every mutating command would
  duplicate the same code in `send`/`send-key`; a dedicated command has one implementation and a
  clearer exit-code contract. ADR-0049.
- **No `api` escape hatch and no `nexus skill`.** The typed commands are the contract now; an
  untyped JSON-RPC surface needs its own schema/versioning decision. `nexus skill` belongs to the
  agent-integration follow-up.
- **Layout mutation (`new`, `run`, `split`, kill/rename) is deferred.** The GUI still owns
  `SplitTree` and `SessionTopologyStore`, so a daemon-created pane would need a second layout owner
  or GUI adoption/persistence rules. Moving that authority is a separate migration, planned in
  ADR-0050 and 156C (`nexus-terminal-iteration-156C-working.md`); a connected-GUI action bridge
  would break the "CLI works with the GUI closed" contract.
- **`-s` only falls back for legacy panes.** Current GUI panes publish `workspace_session_id` and
  `workspace_session_label`, so `-s`/`ls` select the real session. Panes attached by an older
  client group by tab id until they are recreated or their metadata is updated.
- **Windows named-pipe transport remains `Unsupported`.** CLI code is portable, but the daemon
  transport is compile-gated; Linux/Windows lifecycle was verified structurally only.
- **`wait --for` timeout exits `1`.** It is a command error rather than a child code; a distinct
  timeout code is a possible follow-up.

## 10. Multiplatform readiness

The target is a portable product with macOS as the first fully verified host.

| Layer | macOS | Linux | Windows | Notes |
|---|---|---|---|---|
| `nexus-cli` source | verified | CI `check` + unit tests | CI `check` + unit tests | no GPUI, no PTY, no `cfg` behaviour in command code |
| Target resolver / capture / keymap | verified | portable | portable | pure Rust, no OS calls |
| Daemon transport | verified | Unix socket (structural) | **Unsupported** named pipe | `nexus-ipc::platform` compile gate |
| Environment (`PATH`, `NEXUS_*`) | verified | portable `std::env` | portable `std::env` | `join_paths` uses the host separator |
| `~/.local/bin/nexus` publish | verified | deferred | deferred | installed `.app` only; Linux/Windows installers are a packaging follow-up |
| Packaging | `scripts/package-macos.sh` (macOS only) | not yet | not yet | script fails fast on a non-Darwin host |

Nothing in the CLI assumes `/` in a path or a POSIX shell except the Unix-gated e2e fixture
(`/bin/sh`). Windows command parsing, completion (`powershell`) and JSON output are already
exercised by the portable unit tests.

## 11. Risks

| Risk | Handling |
|---|---|
| CLI becomes a second implementation of target semantics | resolver lives in `nexus-client`, shared with GUI palette later |
| JSON schema drift | versioned protocol; fixtures in `nexus-ipc` tests |
| `send` vs composer semantics | `send` is raw bytes; `--submit` is the only text+Enter path |
| Agent loops on timeout | exit codes and `--for`; document "check state, do not blindly retry" |
| Layout mutation without the GUI | deferred; daemon-owned layout is a separate decision |
| Secrets in argv/env | never log; `whoami` prints only IDs and endpoint |
