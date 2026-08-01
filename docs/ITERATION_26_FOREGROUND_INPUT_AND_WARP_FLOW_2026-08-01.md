# Iteration 26 — foreground PTY input and Warp-style block lifecycle

## User-visible contract

Nexus now has two explicit presentations for a non-fullscreen foreground command. They differ only in layout; both use the same PTY input owner.

### Pinned command bar

The CWD and Git badges remain visible. The editor is disabled and displays the running-state message and elapsed time. Every terminal keystroke is routed to the foreground process, including printable input, arrows, navigation keys, function keys, `Ctrl+C`, `Ctrl+Z`, `Ctrl+\`, `Ctrl+D`, Tab and Escape. Clipboard paste is bounded and uses bracketed-paste framing when the terminal mode requests it.

### Warp-style blocks

On submit, the complete footer disappears: CWD, Git badges and input field are not rendered. The newly submitted block occupies the same initial bottom budget as the one-row footer it replaces, so preceding blocks do not jump downward. Output extends the running block upward. When the command finishes, the completed block remains in the timeline and the normal footer returns below it.

This is not a timer-driven switch and does not open a classic/full-terminal surface after one second.

## Input ownership

The command lifecycle, not footer visibility, determines keyboard routing. A dedicated GPUI `FocusHandle` is tracked by the pane root while a local active block is `Submitted`, `Running` or `RunningUnconfirmed`. The pane excludes timeline-selection key contexts during that interval and converts keystrokes with the terminal encoder before writing bytes to the existing bounded session writer.

Foreground ownership is evaluated before the `NativePrompt` focus branch. This covers the short interval after Enter where a block already exists but OSC shell integration has not yet projected `InlinePassthrough`.

Platform shortcuts remain application-owned. `Cmd+V` is a scoped foreground-paste action. `Ctrl+C` uses the session interrupt path so the block lifecycle and PTY byte delivery stay synchronized.

## Alternate-screen invariant

`AlternateScreenCapture` remains authoritative. When the terminal core reports alternate screen, block-first input ownership is disabled, the existing `TerminalView` is rendered, and focus moves to that terminal entity. The selected running-command presentation cannot override Vim, Neovim, tmux, htop or another fullscreen terminal program.

## Geometry invariant

The single-row footer occupies 92 px (`56 px` chrome plus a minimum `36 px` editor). The Warp running block has an 80 px minimum plus the existing 12 px block top gap, preserving the same initial vertical budget. It may grow naturally with output.

## Manual acceptance checklist

1. In Pinned mode run `ping 8.8.8.8`, type arbitrary keys, then stop with `Ctrl+C`.
2. Verify `Ctrl+Z`, `fg`, `Ctrl+D`, arrows, Tab, Escape and F-keys in representative interactive line programs.
3. Paste multiline text into a foreground program with and without bracketed-paste mode.
4. In Warp mode confirm the entire footer disappears immediately and the running block takes its place without a downward jump.
5. Stop or finish the command and confirm the completed block remains above the restored footer.
6. Launch Vim/Neovim and verify full-screen rendering, insert/normal modes, arrows, Escape, control keys and resize.
7. Repeat after clicking inside running output; keyboard focus must remain with the foreground process.
