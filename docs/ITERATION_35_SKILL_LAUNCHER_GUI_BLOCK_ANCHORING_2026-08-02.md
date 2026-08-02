# Iteration 35 — `/skill` launcher, host mini-GUI and bottom-anchored blocks

Date: 2026-08-02

## Scope

This iteration changes the launcher contract from an implicit slash-command list to one explicit namespace:

```text
/skill <name> [arguments...]
```

Typing `/skill` alone does not open a picker. Typing the following space opens the installed-package picker. The picker remains attached to the native composer, filters from the text after `/skill `, and closes on Escape.

## Picker behavior

Each row exposes:

- package display name;
- package kind (`Mini-app` or `AI skill`);
- concise description and version;
- positional argument bounds derived from `[[args]]`;
- validation state;
- a host `GUI` action for executable mini-apps.

Enter or a row click only inserts `/skill <trigger> ` into the composer. It does not execute the selected package. The user can edit arguments and submit the resulting command normally.

## Manifest argument schema

Mini-apps may describe positional arguments:

```toml
[[args]]
name = "inputs"
type = "path" # string | path | file | directory | integer | boolean
description = "Files or directories to process."
required = false
multiple = true
```

Rules:

- a variadic argument must be the last positional argument;
- required arguments cannot follow optional arguments;
- defaults are validated using the declared type;
- a package with no `[[args]]` keeps the legacy untyped variadic behavior;
- the runtime exposes the normalized values through Lua's global `arg` table and `host.context.arguments()`.

## Host-rendered mini-GUI

The package may customize the common launch form without creating GPUI widgets:

```toml
[ui]
enabled = true
title = "Media Batch Converter"
accepts_files = true
accepts_directories = true
allow_multiple = true
```

The host owns the surface, identity, drag-and-drop, native file/folder pickers, path-list scrolling, argument parsing and Run action. Packages without `[ui].enabled = true` still receive the standard host file launcher. The argument binder preserves manifest order when scalar and path arguments are mixed.

AI-agent packages are listed but do not receive a Luau GUI action; their future activation remains an Agent Runtime responsibility.

## Optional completion blocks

`[skills].emit_completion_block` controls whether a finished mini-app materializes a synthetic completed block in the terminal timeline. The block includes the `/skill` invocation, bounded textual output, warnings, duration and success/failure status. A mini-app that returns no text still produces a compact completion line when this option is enabled.

## Timeline anchoring

The terminal timeline again uses one GPUI scroll owner:

```text
overflow_y_scroll
+ the pane ScrollHandle
+ a shrinking flex spacer before the first block
```

The spacer consumes unused height for short histories and collapses when content overflows, preserving WhatsApp-style bottom anchoring without nesting the scrollbar wrapper around an externally tracked scroll handle.

## Deliberate limits

- The host UI is declarative and schema-driven; packages cannot create arbitrary GPUI elements.
- The generic form does not retain paths or grants after the action.
- Result blocks are opt-in and are not a second source of process state.
- Native compilation and macOS interaction still require validation on the target development machine.
