# Iteration 24 — Git Review scrolling, PTY-safe command handoff and stable startup

## Scope

This iteration addresses three regressions observed during dogfooding:

1. The virtualized Git Review rendered efficiently but no longer accepted wheel/trackpad scrolling.
2. Keeping the native command bar visible during a running command prevented terminal control input from reaching the PTY.
3. A provisional classic-fallback transition approximately six seconds after tab creation could temporarily replace the whole pane with an empty terminal surface.

## Decisions

### Git Review owns its virtual scroll state

`gpui::uniform_list` remains the only owner of the diff viewport's vertical scroll state through a stable `UniformListScrollHandle`. The list itself is no longer styled with `overflow_hidden`; clipping remains on the fixed-height parent detail pane. This preserves lazy visible-row rendering and restores native wheel/trackpad event routing.

### Hybrid command surface

The native command bar is retained only for a one-second short-command grace period. During that period it is read-only and exposes exact control actions. If the command is still running after the grace period, Nexus opens and focuses the existing `TerminalView`; from that point all printable keys, escape sequences, application cursor modes and terminal control keys use the normal terminal encoder and PTY writer.

The General setting `terminal.keep_command_bar_for_short_commands` controls this behavior. When disabled, local commands enter terminal capture immediately.

### Control characters during the grace period

The locked bar handles the three process-control sequences that must remain available before automatic terminal handoff:

- `Ctrl+C` → ETX / interrupt request;
- `Ctrl+Z` → SUB / terminal suspend character;
- `Ctrl+\` → FS / terminal quit character.

No attempt is made to duplicate the entire terminal input encoder in the native composer. Interactive and long-running commands always transition to the authoritative terminal surface.

### Startup fallback is explicit, not a transient full-pane switch

Until a verified native prompt exists, the composer is non-editable and shows `Terminal is loading…`. If the shell integration timeout expires, the pane enters `ClassicFallbackReady`: the stable timeline/composer chrome remains visible and the user receives an explicit `Open terminal` action. A late native prompt can still transition directly to the normal editor without flashing an empty capture surface.

## Manual acceptance

1. Open a repository containing the generated `+2000 / -400` stress fixture, open Git Review and scroll from first to last hunk using a mouse wheel and trackpad.
2. Run a short command such as `pwd`; confirm the command bar remains geometrically stable.
3. Run `ping 8.8.8.8`; after one second confirm terminal capture opens and `Ctrl+C` ends the process.
4. During the first second of `sleep 10`, press `Ctrl+C`; confirm the process is interrupted without opening a second input owner.
5. Disable “Keep command bar for short commands”; confirm a command enters terminal capture immediately.
6. Open a new tab and attempt to type before PTY attachment; confirm no editable input is present and the label reads `Terminal is loading…`.
7. Test with shell integration delayed or disabled; confirm no automatic blank-pane flash occurs and `Open terminal` enters classic mode explicitly.
