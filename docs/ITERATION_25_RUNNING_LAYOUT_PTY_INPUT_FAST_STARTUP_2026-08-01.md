# Iteration 25 — Running-command layouts, PTY input routing and fast startup

Date: 2026-08-01

## Scope

This iteration replaces the one-second automatic terminal-surface handoff with two explicit, persisted presentation modes.

- **Pinned command bar** keeps CWD/Git chrome and a locked status field visible while the command output remains in its semantic block. Keyboard events are encoded through the same terminal input encoder used by the terminal surface. The status gains a low-frequency elapsed-seconds label after the first second.
- **Warp-style blocks** removes only the editor surface after submission. CWD/Git chrome remains stable, the running block occupies the released space, and the editor returns only when the shell reaches the next verified native prompt.

A real alternate-screen transition still opens the authoritative terminal capture surface. Presentation settings never override terminal protocol state.

## Startup correction

The UI no longer owns a second six-second fallback timer. Bootstrap state is derived directly from the session snapshot and the configured one-second shell-integration timeout.

The first-prompt shell symbol catalog is now scheduled in a disowned subshell. OSC 133 lifecycle and OSC 7 CWD markers remain on the synchronous prompt path, while aliases/functions/builtins/environment metadata arrives asynchronously. This removes the expensive catalog enumeration from shell readiness without deleting the completion contract.

## Compatibility

Iteration 24 configuration is migrated automatically:

- `keep_command_bar_for_short_commands = true` becomes `persistent_composer`;
- `keep_command_bar_for_short_commands = false` becomes `warp_like`.

The legacy field is accepted for migration but is not written back.

## Manual acceptance on macOS

1. Select each running-command layout in Settings → General.
2. Run `sleep 5`, `ping 8.8.8.8`, a program reading ordinary text, arrow keys and control keys.
3. Confirm `Ctrl+C`, `Ctrl+Z`, `Ctrl+\`, arrows, function keys and ordinary UTF-8 input reach the foreground process.
4. Confirm no timed switch to terminal capture occurs.
5. Confirm a genuine alternate-screen program still opens terminal capture.
6. Open ten local tabs and measure time from tab creation to an editable native prompt.
7. Test zsh/Bash with and without Oh My Zsh/Starship/Powerlevel10k and confirm no transient “shell unavailable” state.
