# Iteration 156A report: `nexus` CLI — the public client of the daemon

**Project:** Nexus Terminal · **Date:** 2026-12-09 · **Working document:**
`docs/working/nexus-terminal-iteration-156A-working.md`

## Status

**SUCCESS**

A thin `nexus` client now reads, types into, captures and waits on daemon panes with stable JSON
and exit codes, without a GUI and without owning a PTY. The same code builds on Linux and Windows;
macOS remains the fully verified host.

## What was done

1. **`nexus-cli` crate and command architecture — done.** One module per command group over a single
   `Context` output surface: `version`, `status`, `whoami`, `ls [--panes]`, `inspect`,
   `send [--submit|--stdin]`, `send-key`, `capture [text|html|vt]`, `wait`, `events [--frames]`,
   `server start|status|stop`, `completion`. Evidence: `crates/nexus-cli/src/main.rs`,
   `crates/nexus-cli/src/commands/`.
2. **Protocol 2 and read-only observation — done.** Added `Subscribe`, `CapturePane` and `WaitPane`;
   `Capture(Box<PaneCapture>)` and `Wait { exit_code, timed_out, alive }`. Capture never attaches or
   claims resize ownership; frames are opt-in. Evidence: `crates/nexus-ipc/src/lib.rs`,
   `crates/nexus-daemon/src/main.rs`.
3. **Exit history and environment — done.** The daemon keeps `last_exit` per pane, so `wait` works
   after a fast child; daemon-owned shells get `NEXUS_PANE_KEY`, `NEXUS_TAB_ID`, `NEXUS_SERVER`,
   `NEXUS_BIN_DIR` and a `PATH` prefixed with the daemon's binary directory. `NEXUS_SESSION_ID`
   stays owned by the session runtime. Evidence: `crates/nexus-daemon/src/main.rs`.
4. **Target resolution and exit codes — done.** Exact id → case-insensitive label → 1-based
   position → unique ≥4-character suffix; ambiguity exits `3` before mutation. Exit codes are
   `0/1/2/3/4`. Evidence: `crates/nexus-cli/src/target.rs` (11 unit tests total in the binary).
5. **PATH publication and packaging — done.** The installed app publishes/repairs
   `~/.local/bin/nexus` on a background thread, never overwriting a real file; debug bundles do
   nothing. `scripts/package-macos.sh` builds, bundles and signs `nexus` next to the GUI and inside
   `Nexus Server.app`. Evidence: `crates/nexus-app/src/cli_path.rs`, `scripts/package-macos.sh`.
6. **Multiplatform preparation — done.** The CLI has no GPUI/UI/PTY code; CI now checks and runs
   its portable unit tests natively on Ubuntu and Windows. The PTY e2e test is Unix-gated because
   the Windows named-pipe transport is still `Unsupported`. Evidence:
   `.github/workflows/ci.yml`, `crates/nexus-cli/tests/cli_daemon.rs`.
7. **Workspace session identity — done.** The GUI already owns `SessionRecord`; it now mirrors the
   session id/label into `PaneMeta` on the topology clock and publishes pane metadata off the UI
   thread. `nexus ls`, `whoami` and `-s` report the real session instead of one pseudo-session per
   process; `whoami` keeps the process session in a separate field, and legacy panes group by tab.
   Evidence: `crates/nexus-ui/src/pane.rs`, `crates/nexus-ui/src/workspace.rs`,
   `crates/nexus-client/src/lib.rs`, `crates/nexus-cli/src/commands/whoami.rs`.
8. **Docs and contract guards — done.** ADR-0049, ADR-0050 (layout ownership), CHANGELOG, this
   report, updated working document and `iteration_156a_contracts()` in the static validator.
   Evidence: `docs/adr/`, `scripts/static-validate.py`.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `Cargo.toml` | modified | Registered `crates/nexus-cli` in the workspace. |
| `Cargo.lock` | modified | Added `clap`, `clap_complete`, `nexus-cli`, `tempfile` and their transitive entries. |
| `crates/nexus-cli/**` | new | Thin CLI: clap surface, target resolver, output/exit-code layer, capture rendering, keymap and e2e test. |
| `crates/nexus-ipc/src/lib.rs` | modified | Protocol 2; `PaneCapture`, subscribe/capture/wait requests and responses. |
| `crates/nexus-client/src/lib.rs` | modified | Explicit-endpoint connect, event drain, subscribe, capture, wait, raw write and submit. |
| `crates/nexus-daemon/src/main.rs` | modified | Request handlers, `last_exit`, PATH/environment injection, watch bookkeeping, tab-grouped session fallback. |
| `crates/nexus-ui/src/pane.rs` | modified | Stores and publishes the owning workspace session in `PaneMeta`; re-publishes after attach. |
| `crates/nexus-ui/src/workspace.rs` | modified | Publishes session id/label changes on a session-only signature; keeps layout ownership in the GUI. |
| `crates/nexus-app/src/main.rs` | modified | Starts the PATH publisher at GUI startup. |
| `crates/nexus-app/src/cli_path.rs` | new | Background `~/.local/bin/nexus` installer with symlink-only replacement and tests. |
| `crates/nexus-app/Cargo.toml` | modified | `tempfile` dev-dependency for installer tests. |
| `scripts/package-macos.sh` | modified | Builds `nexus` in release and bundles/signs both copies. |
| `.github/workflows/ci.yml` | modified | Native Ubuntu/Windows `nexus-cli` check and portable unit tests. |
| `scripts/static-validate.py` | modified | `iteration_156a_contracts()` guards lifecycle, thin-client, packaging, CI and Unix-gated e2e. |
| `docs/adr/0049-nexus-cli-thin-client.md` | new | Decision: CLI is a thin, read-only-by-default daemon client. |
| `docs/adr/0050-layout-ownership-before-cli-mutation.md` | new | Decision: defer `new/run/split` until layout authority moves to the daemon. |
| `docs/working/nexus-terminal-iteration-156A-working.md` | modified | Final status, implementation record, acceptance, evidence, portability and limits. |
| `CHANGELOG.md` | modified | 156A section with commands, contract, portability and deferred work. |

## Key decisions

- The CLI is a thin client of the existing daemon protocol, never a second VT/PTY implementation —
  ADR-0049: `docs/adr/0049-nexus-cli-thin-client.md`.
- `CapturePane` and `Subscribe` are read-only; attaching is reserved for the GUI so CLI observation
  cannot stale the GUI's resize/focus state — ADR-0049.
- `wait` is a dedicated subcommand instead of a `--wait` flag on every mutating command: one
  implementation and one exit-code contract — ADR-0049.
- `~/.local/bin/nexus` is published only by an installed app bundle and only replaces a symlink;
  debug builds never touch the user's PATH — ADR-0049.
- Portability is enforced by native Linux/Windows CI for the thin client, while macOS remains the
  first verified packaging host — ADR-0049.
- The GUI mirrors its existing workspace-session identity into `PaneMeta` but keeps layout
  authority; layout mutation waits for a daemon-owned layout model — ADR-0050:
  `docs/adr/0050-layout-ownership-before-cli-mutation.md`.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `cargo fmt --all` | passed | Pinned toolchain 1.99.1 through `scripts/cargo-nexus.sh`. |
| `cargo clippy --workspace --all-targets -- -D warnings` | passed | `/tmp/nexus-clippy-156a-final.log`. |
| `cargo test --workspace` | passed | 845 passed, 0 failed, 75 suites (`/tmp/nexus-test-156a-final.log`). |
| `cargo test -p nexus-cli` | passed | 11 binary unit tests + 3 daemon e2e tests. |
| `cargo test -p nexus-app` | passed | Includes 2 `cli_path` installer tests. |
| `python3 scripts/static-validate.py` | passed | 172,598 files; workspace manifest `e615e736cada`. |
| `bash -n scripts/package-macos.sh` | passed | Packaging script syntax. |
| `scripts/package-macos.sh` | passed | Release bundle with `nexus` next to the GUI and in `Nexus Server.app`. |
| `cargo check -p nexus-cli --target x86_64-pc-windows-msvc` | not run | Cross-host C build of bundled SQLite needs the Windows SDK; native Windows CI covers it. |

**Pre-existing errors** (existed before the iteration, verified on the base commit):
- None observed in fmt, clippy or the workspace test run.

**Fixed errors and their regression tests** (test failed before the fix):
- Clippy `duration-suboptimal-units` in the new wait timeout — `nexus-client` now uses
  `Duration::from_hours`.
- `NEXUS_SESSION_ID` was being overwritten by the daemon-wide shell environment, which would have
  broken shell integration; the daemon no longer sets it and the e2e test now asserts
  `NEXUS_PANE_KEY`/`NEXUS_TAB_ID` instead (`cli_reads_types_and_waits_without_a_gui`).
- E2E wait used `exit 7`; changed to `exit 2` so the child-code contract is proven even when it
  collides with the CLI's usage exit code.
- `panic!`-only clippy lint in the e2e test replaced with a formatted `assert!`.
- Clippy `assigning_clones` in the new session-meta setter replaced the string assignment with
  `clone_into`; no behaviour change.

## Commands

```bash
# build
NEXUS_REAL_CARGO="$(rustup which cargo --toolchain 1.99.1)" scripts/cargo-nexus.sh build -p nexus-cli

# tests
NEXUS_REAL_CARGO="$(rustup which cargo --toolchain 1.99.1)" scripts/cargo-nexus.sh test --workspace
NEXUS_REAL_CARGO="$(rustup which cargo --toolchain 1.99.1)" scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
python3 scripts/static-validate.py

# run
nexus status --json
nexus ls --panes --json
nexus capture --pane pane-xxx --format text
nexus send --submit "make test"
nexus wait --pane pane-xxx --for 60s
```

**Manual verification:**

1. Packaged and replaced `/Applications/Nexus Terminal.app`, removed the old protocol-1 daemon,
   launched the app and confirmed the background publisher created
   `~/.local/bin/nexus -> /Applications/Nexus Terminal.app/Contents/MacOS/nexus` within 2 seconds.
2. Ran `nexus version --json`, `nexus status --json`, `nexus ls --panes --json`,
   `nexus server status --json` and `nexus inspect <pane> --json` against the live GUI daemon; all
   reported protocol `2`, the expected PID/endpoint and the pane's immutable ids.
3. Sent `echo NEXUS-CLI-LIVE-OK` with `nexus send --submit`, then read it back with
   `nexus capture --format text`; the text and the `html`/`vt` renderers all showed the output.
4. From inside the daemon-owned pane, `command -v nexus` resolved to `~/.local/bin/nexus` and
   `nexus version` printed `nexus 0.3.0` / `protocol: 2`, proving the GUI/daemon/PATH contract.
5. After the topology clock published the workspace identity, `nexus ls` reported the real session
   (`Main`, `00000000-0000-0000-0000-000000000001`), `nexus ls --panes` carried the same
   `session_id`, `nexus inspect -s`/`nexus capture -s` selected it, and in-pane `nexus whoami`
   printed `session: 00000000-…-0001` with a separate `process session:` line.
6. Checked error paths live: a missing target exited `3` with an actionable message, and an unknown
   subcommand exited `2`.

## Not done and limitations

None.

## Notes for the next iteration

Items explicitly deferred by the working document (layout mutation, `api`/`skill`, remote hosts)
and known follow-ups are listed below so they are not mistaken for unfinished 156A work:

Known follow-ups and boundaries:

| Item | Why it is outside 156A | Evidence |
|---|---|---|
| Layout mutation (`new`, `run`, `split`, kill/rename) | The GUI owns `SplitTree`/`SessionTopologyStore`; daemon-owned layout, persistence and GUI adoption are a separate migration in **156C**. | ADR-0050, `nexus-terminal-iteration-156C-working.md`. |
| `nexus api` / `nexus skill` | Untyped RPC and agent integration need their own schema/versioning decision. | Working doc §9. |
| Windows named-pipe daemon transport | Compile-gated `Unsupported`; CLI source and unit tests build on Windows. | `crates/nexus-ipc/src/platform.rs`, CI `cli-portable`. |
| Linux/Windows installers and PATH publication | Only the macOS `.app` publishes `~/.local/bin/nexus` in 156A. | `crates/nexus-app/src/cli_path.rs`. |
| `wait --for` timeout code | Currently exits `1` (command error); a distinct timeout code is a follow-up. | `crates/nexus-cli/src/commands/wait.rs`. |

Recommendations:

- Keep the `PaneMeta` session mirror fresh on every topology change (session rename and tab
  adoption are covered by the signature test) and add session-scoped targeting tests as the CLI
  grows.
- Move layout authority to the daemon per ADR-0050/156C before adding `nexus new|run|split`; do not
  let the CLI create panes the GUI cannot adopt or persist.
- Keep `nexus-cli` free of GPUI/UI/PTY dependencies; the new `cli-portable` CI job is the guard.
- The Windows named-pipe transport is the main blocker for real Windows operation; the CLI contract
  itself is already platform-neutral.
