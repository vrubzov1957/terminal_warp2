# ADR-0089: Windows ConPTY needs behavioural signals for interrupts and fullscreen capture

**Status:** accepted
**Date:** 2026-12-14
**Iteration:** 172
**Working document:** `docs/working/nexus-terminal-iteration-172-working.md`

## Context

Two Windows reports had the same root shape: the byte stream Nexus reads is not the byte stream the
program wrote, because `ConPTY` renders an application's console buffer and re-emits the visible
rows. macOS uses a kernel PTY and keeps the application's VT stream intact, so both defects were
Windows-only even though the parsing and rendering code is shared.

1. **Ctrl+C and the Interrupt button did not stop a native console program.** `ping -t` keeps
   reading console `INPUT_RECORD`s; writing `0x03` to the ConPTY input pipe does not turn into a
   console control event for it. Fullscreen TUIs read VT input and do treat one ETX byte as an
   interrupt, which is why they appeared to work.
2. **A fullscreen TUI did not enter capture mode.** A raw capture of `opencode` spawned through
   `pywinpty` (WinPTY) contains `ESC[?1049h`, but the bytes Nexus receives from its own ConPTY do
   not. ConPTY consumes the switch and repaints the alternate buffer as `ESC[?25l`, cursor-home and
   per-row erases. The projection therefore never saw `?1049` and kept `InlinePassthrough`, leaving
   the timeline block chrome and scrollbar around the TUI.

The user also reported that the OpenSSH capability probe raised "ssh is not on PATH" although
`ssh` worked in the shell. The GUI process can inherit a PATH snapshot from before OpenSSH was
installed or updated; the shell resolves it from its own environment. That is the same class of
host-environment assumption, so it is covered here as well.

## Decision

1. **Interrupt is a separate native-console path.** `SessionHandle::interrupt()` stays the
   one-ETX-byte path for every VT-input reader. On Windows, a local-shell block that is not in
   alternate-screen capture uses `SessionHandle::interrupt_native()`: send the core interrupt
   request, attach to the child console and raise `CTRL_C_EVENT`. If the console call fails, the
   ETX byte is the fallback, so nothing regresses. Fullscreen capture (native or synthetic) always
   uses ETX.
2. **Fullscreen detection falls back to the repaint signature.** When `ConPTY` rewrites the stream
   (Windows), a hidden cursor plus absolute cursor addressing (or a full-screen erase) while a
   block is running identifies a screen takeover. The projection enters a *synthetic*
   `AlternateScreenCapture` and sets the alternate-screen mode flag for capture geometry. A prompt
   marker ends it; there is no `?1049l` to wait for. The native `?1049` path remains authoritative
   on every platform and the fallback is opt-in per engine.
3. **The fallback is gated by protocol state.** It only counts after the trusted `C` marker (or an
   unconfirmed running transition caused by real output), so PSReadLine prompt redraws before a
   command executes cannot be mistaken for a TUI.
4. **OpenSSH discovery probes explicit Windows locations.** Inbox
   `%SystemRoot%\System32\OpenSSH\ssh.exe`, stand-alone `%ProgramFiles%\OpenSSH*`, and the Git
   `usr/bin/ssh.exe` are tried when the configured executable is absent. The capability report now
   matches what a shell in the same session can run even when the GUI PATH is stale.

## Alternatives

- **Always use `GenerateConsoleCtrlEvent` on Windows.** Rejected: a TUI reading VT input expects the
  ETX byte, and a console control event would be a second, different interrupt. The mode decides.
- **Enable `PSEUDOCONSOLE_PASSTHROUGH_MODE` for every Windows PTY.** Rejected: it changes the
  contract for every native console program and portable-pty does not expose it; it is all-or-
  nothing per pseudoconsole, not per command.
- **Curate a list of fullscreen commands.** Rejected: versions, aliases and new TUIs make the list
  wrong immediately. The byte pattern describes the behaviour instead.
- **Classify the whole session as fullscreen on cursor hide alone.** Rejected: progress frames hide
  the cursor too. Absolute addressing or a full-screen erase is the second signal.
- **Trust only `PATH` for OpenSSH.** Rejected: the reported failure is exactly a stale GUI PATH.
- **Treat the synthetic capture as a real alternate screen forever.** Rejected: ConPTY never sends
  `?1049l`; the prompt marker is the only reliable exit.

## Consequences

- macOS keeps the exact previous interrupt and capture behaviour; the fallback is disabled there.
- `ping -t` stops from both Ctrl+C and the Interrupt button on Windows; a fullscreen TUI still gets
  one ETX.
- `opencode`, `htop`, `vim` and similar programs render in the capture surface on Windows with no
  timeline scrollbar; the pane header stays as the stable chrome.
- A false positive is possible for a command that hides the cursor and addresses the screen without
  owning the display. It is bounded to the running block and ends at the prompt; the block history
  is not destroyed because a synthetic capture does not run the real full-screen erase path.
