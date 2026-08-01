# Iteration 1 — UI and SSH hardening

Date: 2026-07-29

This iteration is scoped to the release gates of the terminal foundation, native ergonomics and the currently implemented SSH Manager. It does not begin the later Infra-as-Files or Project Workspace stages.

## Implemented

- The terminal content row, active pane and native timeline now explicitly occupy the full remaining window height.
- The block list is the growing/scrolling region. The native composer is a non-shrinking bottom region with a stable minimum height.
- The application loads `AppConfig` once at composition time and applies the resolved terminal monospace family and size to the global `gpui-component` mono theme before creating inputs.
- History, completion and file results remain native typed overlays, but are rendered as a compact sheet attached to the composer rather than a centered modal. Enter inserts the selected history command into the draft and does not execute it.
- Classic managed SSH sessions enter direct terminal capture immediately. They do not wait for remote Nexus shell integration before showing the remote login banner and prompt.
- The askpass broker now owns a stoppable worker. Dropping the connection broker cancels a pending prompt wait, wakes the Unix listener, joins the worker and lets the private temporary socket directory be removed.

## Deliberate behavior

`Ctrl+C` in an active local or SSH terminal remains terminal interrupt (`ETX`, byte `0x03`). It interrupts the current foreground process; it is not an SSH disconnect shortcut. Managed SSH sessions expose explicit **Disconnect** actions so a remote shell is not terminated accidentally while a command is being interrupted.

## Validation boundary

The source archive includes dependency-free validation for TOML, plist, local dependency paths, shell syntax, balanced Rust delimiters and required assets. Rust build, formatting, Clippy, tests and macOS GPUI/OpenSSH runtime validation remain mandatory release gates and require a Rust 1.97.1 toolchain on macOS.
