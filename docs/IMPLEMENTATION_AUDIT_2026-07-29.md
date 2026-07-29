# Nexus Terminal — implementation audit and corrective pass

**Date:** 2026-07-29
**Baseline:** `archive_v1.zip`
**Scope:** remaining base block-terminal requirements, ergonomics integration, SSH Manager/Smart Transfer reliability, and the UI defects visible in `current-2.png` against the Warp reference.

## 1. Findings in the supplied baseline

The baseline already contained most of the intended architecture: bounded PTY workers, a semantic projection layer, a native editor, per-pane ergonomics services, a system-OpenSSH broker, SFTP transfers, forwarding, and GPUI UI surfaces. The main defects were integration and presentation defects rather than the absence of whole subsystems.

The corrective pass identified these concrete gaps:

- the SSH Manager occupied the left side although the requested product layout places it on the right;
- semantic blocks were rendered as full-width separators rather than card-like timeline units;
- startup output was visually unstructured and could be mistaken for missing output;
- terminal/block/composer text still contained hard-coded `SF Mono` sites instead of consistently following the configured monospace family;
- capture mode relied only on a programmatic focus transition, with no click-to-refocus recovery path for remote/interactive sessions;
- failed SSH rows exposed only `failed`, while the actual OpenSSH diagnostic was hidden in a settings notice;
- the OpenSSH master stderr pipe was not drained until after connection, which could deadlock a verbose failed handshake;
- the OpenSSH executable probe only tried `/usr/bin/ssh` unless explicitly configured;
- the terminal channel did not explicitly enforce fast failure through the already-authenticated master;
- command submission validation was duplicated in the session layer and did not attach conservative syntax warnings to blocks;
- the submit-confirmation watchdog was hard-coded to 350 ms instead of being configurable and aligned with the base specification;
- projection worker panic isolation did not expose a pane-specific crash event, and the release profile used `panic = "abort"`, making recovery impossible;
- block desynchronization and signal metadata were not fully materialized.

## 2. Implemented corrections

### 2.1. Warp-like block/composer layout

- Moved the SSH Manager to the right side and changed its separator to a left border.
- Converted timeline blocks to rounded bordered cards with a distinct selected tint.
- Preserved the `⋮` block menu in the upper-right corner of every block.
- Wrapped shell startup output in a dedicated `Shell startup` card.
- Kept the native composer pinned to the bottom only in `NativePrompt`.
- Applied the configured terminal font family to block commands, output, composer decorations, picker entries, and terminal-pane root styling.

### 2.2. Interactive and SSH input routing

- Added an explicit `NexusTerminalCapture` focus scope.
- Clicking the terminal capture surface now restores focus to `TerminalView` and clears the unread marker.
- Mode transitions still route focus automatically, while the click path provides recovery if macOS/GPUI focus was lost.
- Classic SSH remains terminal-owned; native `Ctrl+R`/`Ctrl+T` overlays are not activated in passthrough/TUI modes.

### 2.3. Command submit pipeline

- Added `PreparedCommand` as the sole normalized value admitted to the PTY submit path.
- Added NUL rejection, the 1 MiB limit, CRLF/bare-CR normalization, empty-command rejection, and trailing-newline normalization.
- Added non-blocking warnings for obvious unclosed quotes, unbalanced braces/parentheses, and a trailing backslash.
- Attached warnings to `BlockRecord::diagnostics` without pretending to be a full shell parser.
- Added configurable `blocks.submit_confirmation_timeout_ms` with a 2,000 ms default and bounded validation.

### 2.4. Block metadata and failure isolation

- Added persisted block diagnostics and explicit desynchronization state.
- Derived POSIX-style signal metadata from exit codes above 128.
- Marked the active block as desynchronized when the OSC lifecycle becomes inconsistent.
- Switched the release profile from `panic = "abort"` to `panic = "unwind"`, wrapped the semantic projection worker in `catch_unwind`, and surfaced a pane-local `PaneCrashed` event instead of allowing an unreported worker death. The SSH service worker uses the same isolation policy.
- Preserved bounded PTY queues and added an explicit click-to-refocus path instead of masking focus bugs with unbounded buffering.

### 2.5. SSH reliability and diagnostics

- The terminal client now explicitly uses the existing ControlMaster socket with `ControlMaster=no`, `BatchMode=yes`, and forced TTY allocation. This prevents a hidden second authentication prompt and fails fast if the master is stale.
- OpenSSH discovery now tries the configured path, then `/usr/bin/ssh`, then `ssh` from `PATH`.
- Master stderr is drained immediately into a bounded 64 KiB diagnostic buffer, eliminating pipe backpressure during failed/noisy handshakes.
- Connection failures emit a typed `ConnectionStatus::Failed` event with the real OpenSSH diagnostic; a closed service reply also resolves to a visible failure instead of leaving the host stuck in `connecting`.
- The SSH Manager stores and displays a compact per-host error detail below the address instead of only showing `failed`.
- Managed-host creation now exposes and validates the SSH port instead of silently forcing port 22. Manual non-default ports propagate to terminal, SFTP, forwarding, and control-socket checks; imported aliases continue to defer port resolution to `ssh_config`.
- Successful/offline transitions clear stale error details. Master shutdown is idempotent and reaps the OpenSSH child.

## 3. Deliberate boundaries retained

The pass does not blur later roadmap stages into the current product:

- no Infra-as-Files, multi-host runbooks, or Project Workspace Tabs;
- no custom SSH cryptography or trust bypass;
- no parsing of remote `ls` output; SFTP remains the structured transport;
- no claim that a disconnected remote process can be restored;
- Enhanced Remote remains gated by verified Nexus remote integration;
- no AI or cloud synchronization.

## 4. Validation status

Completed in the preparation environment:

- full source/archive inspection;
- TOML and plist parsing;
- local path dependency checks;
- Bash syntax checks;
- Rust delimiter/string/comment lexical scan;
- unfinished-macro and merge-marker checks;
- source manifest regeneration;
- ZIP integrity verification.

Not available in the preparation environment:

- `cargo check`, tests, Clippy, or rustfmt;
- GPUI/macOS launch;
- real PTY, OpenSSH, Keychain, SFTP, IME, TUI, resize, mouse, and performance tests.

Run the mandatory macOS gate from `docs/VALIDATION_REPORT.md` before treating the archive as release-ready.
