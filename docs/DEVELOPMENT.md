# Development

## Setup

```bash
./scripts/bootstrap-macos.sh
just check
just test
just dev
```

`just dev` builds a temporary macOS `.app` bundle under `target/dev/` and launches its executable, so the development process uses the repository icon in the Dock. `just run` remains the raw `cargo run` path for debugging bundle-independent startup.

## Quality commands

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
python3 scripts/static-validate.py
```

## Windows bench (local network)

`scripts/windows-check.sh` drives a Windows machine over SSH. The bench is a test target, not a
second source of truth: `main` is edited on macOS and the bench is moved to the requested commit.

The machine-specific values are local, not committed. Copy the example once and fill in your
bench host, user and checkout path; the file is ignored by git:

```bash
cp scripts/dev-env.example.sh scripts/dev-env.local.sh
$EDITOR scripts/dev-env.local.sh
```

Every value can also be exported for a single run (`NEXUS_WIN_HOST`, `NEXUS_WIN_USER`,
`NEXUS_WIN_REPO`, `NEXUS_WIN_BASH`). The host and user are required; there is no shared default
machine in the repository.

```bash
scripts/windows-check.sh --mode corpus        # conformance corpus + unit tests (warm: seconds)
scripts/windows-check.sh --mode app           # build nexus-app with vt-ghostty
scripts/windows-check.sh --mode package       # portable zip + verify-package
scripts/windows-check.sh --mode all --ref win/topic
```
Windows links the published `ghostty-vt.dll` through its import library; the static archive in the
same release is windows-gnu and MSVC rejects it (LNK1143).

### Branching

- `main` is the source of truth and is only edited on macOS.
- Windows experiments use a short-lived `win/<topic>` branch; rebase it onto `origin/main` before
  merging, then squash-merge. Do not keep a long-lived `platform/windows` branch.
- Windows never pushes to `main`.

### Repository hygiene

Tracked files must not contain a developer's machine names, absolute home directories, bench
addresses or credentials. Put per-machine targets in `scripts/dev-env.local.sh` (ignored) or in
environment variables. Docs, reports and tests use neutral placeholders (`$HOME/...`,
`203.0.113.10`, `windows-bench`, `/Users/example`).

### Future guardrails

While the repository is a temporary working copy these stay off. Once it is a normal public
repository, enable:
- branch protection on `main` with the `rust` and `vt-ghostty` checks required;
- a pre-push hook on the Windows bench that rejects `git push origin main`.

## Design constraints

- Never write to PTY from GPUI callbacks.
- Preserve FIFO between command submission, terminal replies and raw input.
- Never drop PTY bytes; only UI snapshots may be coalesced.
- Keep native draft state per pane.
- Use generation/cancellation/deadline for every async prompt service.
- Reject control characters in completion candidates and NUL in submitted commands.
- Never call a shell to perform Git, path validation or completion.
- Add a deterministic test before changing a semantic marker transition.
- Never block the interface thread on log I/O; the log writer is the only thread allowed to touch the log file.

## Diagnostic logging

`just dev` shows traces because stderr is attached to a terminal. A packaged `.app` has no
terminal, so before the logging settings existed a hang in a released build was undiagnosable
after the fact. `nexus-logging` closes that gap.

Settings live under **Settings → Debug → Logs**:

| Control | Effect |
| --- | --- |
| Write logs to file | Persist the diagnostic stream to `nexus.log` in the log folder. |
| Verbose debug logging | Raise the level to `debug`, add file/line detail, and turn on the high-frequency session/block/pipeline/frame instrumentation. |
| File log level | `error` / `warn` / `info` / `debug` / `trace` for the first-party pipelines. Ignored while verbose debug logging is on. |
| Mirror to stderr | Keep writing to the console that launched Nexus. Turn it off when a launcher already captures stderr. |

The card also shows the log folder and the active file, plus the rotation budget, bytes written
this run, ring file count and dropped-record count.

### Where the file lives

`AppConfig::log_dir()` — the platform data directory for `dev.nexus.NexusTerminal` plus `logs/`.
On macOS that is `~/Library/Application Support/dev.nexus.NexusTerminal/logs/nexus.log`.
The **Reveal log folder** button opens it in Finder/Explorer/`xdg-open`.

### Rotation

`max_file_bytes` (default 10 MiB) and `max_files` (default 5) bound the ring to ~50 MiB.
`max_files = 1` truncates the active file instead of keeping a numbered copy. A batch is
rotated before it is written, never inside, so a single coalesced batch can overshoot the
budget by at most `LOG_BATCH_MAX_BYTES` (1 MiB) — splitting a batch would tear log lines.

### Why it cannot stall the interface

Three separate properties, each covered by a test in `crates/nexus-logging/src/sink.rs`:

1. **Non-blocking.** Producers call `try_send` on a bounded `flume` channel (8192 records).
   A full queue drops the record and increments a counter instead of blocking the caller.
2. **Single writer.** Exactly one thread (`nexus-log-writer`) ever opens or writes the file,
   so rotation cannot race against a write. There is no lock contention on the write path.
3. **No thundering herd.** The writer coalesces queued records into batches of up to 1 MiB
   before touching the file, so a burst of logging costs one `write` syscall, not thousands.

Records larger than 64 KiB are truncated before they enter the queue, which keeps a runaway
record from evicting the whole queue.

### Reading the file

Every session starts with a header line:

```
=== nexus session start 2026-09-23T14:02:11.482Z pid=41221 version=0.3.0 file=nexus.log ===
```

Turn on verbose debug logging, reproduce the problem, then read the file. The records that
exist specifically to explain a hang:

- `nexus::bootstrap` — every session bootstrap phase transition with
  `previous_phase_dwell_ms`, `total_elapsed_ms`, `attached`, `first_snapshot` and `blocks`.
- `nexus::bootstrap` (warn) — the one-shot watchdog. Fires once after 7 s (60 s when
  `NEXUS_ENV_BOOTSTRAP` is set) if the session is still starting, and names the stalled phase.
  This is a diagnosis aid only: nothing is retried or killed.
- `nexus::blocks` — block lifecycle changes with `output_lines`, `effective_output_lines`,
  `plain_output_cached` and `command_bytes`.
- `nexus::frames` (warn) — a workspace topology poll that blocked the interface thread for
  more than 25 ms, with the poll count and worst case.

## Release

The GitHub release workflow is manual. It builds an ad-hoc signed `.app` archive. Production signing/notarization must be supplied by the release operator and is not automated by repository secrets in this source package.
