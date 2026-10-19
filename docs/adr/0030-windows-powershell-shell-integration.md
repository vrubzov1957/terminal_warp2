# ADR 0030 — Windows PowerShell gets shell integration from a generated bootstrap

**Status:** Accepted for iteration 138
**Date:** 2026-10-18

## Context

Stage A (iteration 137, ADR 0028) launched every Windows local shell as *Classic*: PowerShell and
`cmd.exe` were spawned with no prompt hook, no OSC 633 markers, and `integration=ClassicOnly` was
recorded in the resolver's own diagnostics. The engine's bootstrap state machine is marker-driven, so
every Windows tab settled into `SessionBootstrapPhase::ClassicFallbackReady` — a state the interface
announced with the chip "Warming up terminal" and the composer placeholder "Warming up terminal…".

Three real user-visible defects followed directly from that, all reported from the packaged build:

1. **No blocks.** Blocks are produced from the paired marker protocol (`633;Nexus;…;event=X`
   immediately followed by the `133;X` it authorises, see `nexus-terminal`'s
   `handle_osc_633`/`handle_osc_133`). Without a shell emitting them, every pane is a raw terminal:
   no block boundaries, no exit codes, no per-command duration, no cwd updates.
2. **A permanently "classic" pane.** The composer is only the input surface while the session is in
   `InteractionMode::NativePrompt`; the classic fallback owns the keyboard instead. On a Windows host
   that is the *permanent* state, so the interface described the terminal as degraded forever while
   the shell underneath was perfectly healthy.
3. **A watchdog that cried wolf.** `ClassicFallbackReady` is a settled phase, not a warm-up, so the
   7-second "the shell may be slow or stuck" banner fired on every healthy Windows tab.

The POSIX shells already solve this: `crates/nexus-session/src/bootstrap.rs` generates a temporary
directory, points `ZDOTDIR`/`--rcfile` at a wrapper that sources the integration script, and the shell
emits the markers. Windows needs the same shape with a different mechanism, because PowerShell has no
`ZDOTDIR` equivalent and its own line reader (`PSReadLine`) sits between the user and the parser.

## Decisions

1. **A generated bootstrap directory, not the user's profile.** The integration script is written to a
   per-process temporary directory (`nexus-pwsh-*`) and passed to the shell as
   `-NoLogo -NoExit -EncodedCommand <base64>`, where the decoded payload is
   `. '<directory>\nexus-powershell-integration.ps1'`. `-EncodedCommand` is used rather than
   `-Command` so a path containing spaces, quotes or a non-ASCII user name cannot be mis-quoted, and
   `-NoExit` keeps the dot-sourced session interactive. No user file is read, written or backed up:
   the integration exists only inside that one shell process.
2. **The directory is a lease.** It lives under the OS temporary directory, which the platform may
   purge, so each spawn re-validates the cached entry (directory *and* every promised file, non-empty)
   and rebuilds it instead of handing a shell a dead path. This is ADR 0027's rule applied to the
   second bootstrap implementation, and the same `Mutex<Option<Arc<TempDir>>>` shape is used.
3. **`cmd.exe` stays Classic.** It has no prompt hook to attach to, and the classic path is a designed
   terminal, not a failure state. The resolver therefore returns a *policy* (`PowerShellManaged` /
   `ClassicOnly` / `Disabled`), and the launch site — not the resolver — appends the arguments, so the
   resolver's own default argument list stays simple and testable.
4. **The marker pair is emitted whole, always.** `A` prompt start, `B` prompt finished, `C` command
   started, `D;<code>` command finished, each as a private `633;Nexus;session=…;version=2;shell=powershell;event=X;caps=osc133,osc7`
   sequence immediately followed by its public `133;X`. A bare `133;X` stays advisory in the engine,
   which is what keeps a nested or hostile shell from being trusted.
5. **Prompt wrapping happens in the prompt string; command detection happens in the line reader.**
   The prompt markers are returned as part of the prompt text (the same technique VS Code's
   PowerShell integration uses, and the only ordering that puts `B` after the prompt text without
   writing the prompt behind PSReadLine's back). `C` is emitted from an override of
   `PSConsoleHostReadLine`, which is exactly the seam between "the line has been accepted" and "the
   command runs". Without PSReadLine the override is skipped and the pane still gets `A`/`B`/`D`.
6. **`caps` deliberately omits `line-clear`.** The private `ESC [ 99;78 ~` binding the POSIX
   integration installs exists to erase a half-typed shell line before a native submit. In a native
   prompt the composer is the input surface, so PowerShell's line editor never holds text to erase;
   advertising the capability without implementing the binding would make the terminal send a
   sequence nothing answers.
7. **A bootstrap failure degrades, it does not fail the tab.** If the temporary directory cannot be
   created, the session is launched without integration and the pane behaves exactly as it did in
   Stage A. A terminal that refuses to open because a shell *enhancement* was unavailable would be a
   worse product than one that opens without the enhancement.
8. **The integration budget is a floor of five seconds**, matching the POSIX wrapped-shell policy: a
   shell started against a generated bootstrap has profile-plus-integration startup work, so the
   configured timeout alone is not a fair budget.

## Consequences

- Windows panes reach `SessionBootstrapPhase::Ready` with `interaction_mode=NativePrompt` in about a
  second (measured 1105 ms on the host of record, versus 5000 ms into `ClassicFallbackReady`), and every
  command submitted from the composer becomes a block with an exit code
  (`crates/nexus-session/tests/windows_powershell_integration.rs`).
- The "Warming up terminal" copy is now reached only by `cmd.exe` and by an explicitly configured
  shell, which is where it is accurate; the fallback chip reads "Classic terminal".
- The catalog transports (alias/function completion) are not implemented for PowerShell, so the
  composer's completion catalog stays empty on a Windows pane. Nothing degrades: the capability is
  advertised by `caps`, and it simply is not claimed.
- The integration relies on `PSConsoleHostReadLine`, an internal PowerShell host seam. If a future
  PowerShell release removes it, the failure mode is a pane without `C` markers, not a broken
  terminal; the guard already handles a missing PSReadLine the same way.
- A user profile that replaces `prompt` after the integration is dot-sourced would win over the
  wrapper. The integration captures and calls the original prompt, so a customised prompt keeps
  working; only a profile that re-defines `prompt` *later in the same startup* would drop the
  markers, and only for that session.
