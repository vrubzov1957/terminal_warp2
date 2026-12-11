# Lua keymap configuration

The Lua layer is optional and off by default. It currently configures **key bindings only**; data
overrides and commands are a later stage.

## Enable it

Build or run the app with the `lua-config` feature:

```bash
cargo run -p nexus-app --features lua-config
```

For a macOS package:

```bash
NEXUS_BUNDLE_EXTRA_FEATURES=lua-config ./scripts/package-macos.sh
```

The default build has no `mlua` dependency and never reads Lua.

## Where the file lives

`init.lua` sits next to `config.toml` in the platform config directory. The exact path is shown in
Settings → Keyboard shortcuts when the feature is enabled. `NEXUS_CONFIG_DIR` overrides the
directory for tests and isolated profiles.

Only this user-owned file is executed. A project-local `<repo>/.nexus/init.lua` is never read or
executed automatically.

The app never rewrites `init.lua`. Settings records chords into `config.toml`; `init.lua` is
read-only to the GUI.

## Precedence

```text
built-in defaults  <  init.lua  <  Settings recordings
```

`unbind` removes the built-in default as well. A recorded Settings chord overrides a Lua chord for
the same action. Reset removes the recorded chord and falls back to Lua or the default.

## API

```lua
-- Bind an action. The action id is the stable id shown in Settings.
nexus.bind("cmd+k", "session-switcher")

-- Bind a context explicitly.
nexus.bind("ctrl+r", "command-palette", { context = "NexusWorkspace" })

-- A two-step sequence, Rex style.
nexus.bind("ctrl+b>n", "next-tab")

-- Remove a default from every context, or from one action only.
nexus.unbind("cmd-k")
nexus.unbind("cmd-k", "session-switcher")
```

Modifier spelling accepts both `ctrl+alt+shift+cmd+k` (Rex) and `ctrl-alt-cmd-shift-k` (GPUI).
Common aliases such as `esc`, `return` and `pgup` are normalized. Unknown key names, unknown
actions, unknown contexts and prefix ambiguities are diagnostics, not crashes.

`nexus.platform` is the current OS (`macos`, `linux`, `windows`) and `nexus.version` is the app
version, so a shared dotfile can branch:

```lua
if nexus.platform == "macos" then
  nexus.bind("cmd+shift+space", "command-palette")
end
```

## Reload and diagnostics

Settings → Keyboard shortcuts shows the number of Lua bindings and any `init.lua:line` diagnostic.
**Reload init.lua** re-evaluates the file and applies the result. If the new file has a syntax or
budget error, the previous valid bindings stay active and the error is shown.

## Sandbox and budgets

The loader uses the existing Luau runtime with a config-sized profile:

- 32 MiB memory limit;
- 2,000,000-instruction budget and a 500 ms wall-time budget;
- `os`, `io`, `package`, `debug`, `load*`, `loadfile`, `dofile`, `require`, `collectgarbage` and
  `print` are unavailable;
- no PTY, filesystem, network, Keychain, SQLite or GPUI access.

Lua is evaluated once at startup or on an explicit reload. It never runs per keystroke, per frame or
in the terminal hot path.

## Current limits

- `nexus.config` data overrides are not implemented in this stage.
- `nexus.command` / `nexus.action` and Lua event hooks are not implemented.
- `nexus.bind(..., { args = ... })` is reported as unsupported and ignored.
- Settings records a single chord; multi-step sequences are authored in `init.lua`.
- Lua can bind only the actions listed in Settings. Binding an arbitrary palette command through a
  dynamic `RunCommand` is a follow-up.
