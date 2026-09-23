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
