# Working document: iteration 156A — `nexus` CLI: the public client of the daemon

> **Document status: PLANNED (2026-12-08). Not started.**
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
6. **`--wait`** returns the child's exit code; `--focus=false` keeps the current focus.
7. **`send --submit`** writes text plus Enter as one ordered operation; `send` alone writes exactly
   the given bytes.
8. **`capture`** supports `text`, `html` and `vt`; scrollback is fetched from the daemon, never
   re-parsed by the CLI.
9. **`events --json`** is NDJSON and flushes after each event.
10. **`api` is the escape hatch** for methods the typed commands do not cover.

## 3. MVP commands (156A)

```text
nexus whoami [--json]
nexus ls [--json]
nexus inspect SESSION|PANE [--json]
nexus send [-s SESSION] [-t TAB] [-p PANE] [--submit] [TEXT]
nexus send-key KEY...
nexus capture [-s SESSION] [-t TAB] [-p PANE] [--format text|html|vt] [--trim]
nexus wait TARGET [--for DURATION] [--json]
nexus events [--session SESSION] [--json]
nexus status [--json]
nexus server status|stop [--json]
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

### Phase 3 — Agent layer and packaging

- `nexus skill` and `nexus __internal skill` guide (separate from the binary core; see
  `tmp/REX_AGENT_INTEGRATION.md`).
- Bundle `nexus` next to `nexus-daemon`; add `NEXUS_BIN_DIR` to `PATH` in daemon shells.
- Shell completions and a man-page-style `--help`.

## 6. Acceptance checklist

- [ ] `nexus version --json` and `nexus status --json` work with no GUI running.
- [ ] `nexus ls --json` returns full immutable IDs and labels.
- [ ] A pane created by the GUI is visible to the CLI and vice versa.
- [ ] `nexus send --submit` types, submits and returns before the program exits.
- [ ] `nexus capture --format text` returns the live screen and scrollback.
- [ ] `nexus wait` returns the child's exit code, including `2`.
- [ ] `nexus events --json` is NDJSON and flushes per event.
- [ ] Ambiguous target → exit `3`, nothing changed.
- [ ] No daemon → exit `4`, actionable message.
- [ ] `whoami` inside a Nexus shell returns the pane/session/tab IDs from the environment.
- [ ] CLI never links GPUI and never opens a PTY.
- [ ] Packaging, ADR, CHANGELOG, report and tests updated.

## 7. Risks

| Risk | Handling |
|---|---|
| CLI becomes a second implementation of target semantics | resolver lives in `nexus-client`, shared with GUI palette later |
| JSON schema drift | versioned protocol; fixtures in `nexus-ipc` tests |
| `send` vs composer semantics | `send` is raw bytes; `--submit` is the only text+Enter path |
| Agent loops on timeout | exit codes and `--for`; document "check state, do not blindly retry" |
| Layout mutation without the GUI | deferred; daemon-owned layout is a separate decision |
| Secrets in argv/env | never log; `whoami` prints only IDs and endpoint |
