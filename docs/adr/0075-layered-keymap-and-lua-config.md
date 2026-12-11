# ADR-0075: One layered keymap and an optional Luau keymap layer

**Status:** accepted
**Date:** 2026-12-12
**Iteration:** 160

## Context

Iteration 159 shipped `SHORTCUTS` in `crates/nexus-ui/src/actions.rs` and
`AppConfig.shortcuts`: Settings can record one chord per action and rebuild only the bindings this
module owns. That solved TOML-only rebinding, but three limits remained:

1. actions with several context aliases are not rebindable;
2. there is no sequence (`ctrl+b>n`), mode or user-layer model;
3. power users expect an `init.lua`, as in Rex, WezTerm and Neovim.

Rex is the local reference. Its resolved keymap cache (`~/Library/Caches/com.superlogical.rex/Keymap/`)
is a list of `{action, keys, source}` entries where `source` is `default`, `init.lua:4` or a recorded
layer. Rex also has sequences, modes, an `unbind` that removes a default, a grouped Settings table,
and diagnostics. Our `mlua` (Luau) runtime already exists as an opt-in dependency for skills.

The project cannot turn the config into a second application or an interpreter in the input/render
path. A one- or two-person team has to be able to add a layer or a diagnostic without rewriting the
keymap, and the shipped binary must stay free of `mlua` unless the user builds the feature.

## Decision

1. **A pure keymap crate is the single resolution model.** `crates/nexus-keymap` owns `KeyChord`,
   `KeySequence`, `Binding`, `Layer`, `ResolvedBinding`, `Diagnostic` and `resolve`. It has no
   dependency on GPUI, `mlua`, TOML or the UI. Precedence is `Default < Lua < Recorded`; a later
   binding with the same context and sequence replaces the earlier one, and `unbind` removes the
   matching default. Resolution returns both the effective bindings and diagnostics, so Settings
   and the installer read the same truth.
2. **The UI registry stays the action factory.** `SHORTCUTS` in `nexus-ui/src/actions.rs` remains
   the stable action-id/default-chord table and the only place that constructs GPUI actions. The
   new `nexus-ui/src/keymap.rs` turns defaults + Lua + recorded bindings into a `Resolution`,
   installs the resolved map, and keeps non-owned component bindings with the 159
   snapshot/restore algorithm. There is no second action registry.
3. **Lua is an optional keymap layer, not a config replacement.** `crates/nexus-config` evaluates the
   user's `init.lua` next to `config.toml` once at startup or on an explicit reload. It exposes only
   `nexus.bind`, `nexus.unbind`, `nexus.platform` and `nexus.version`; the result is ordinary
   `nexus_keymap::Binding` values. The GUI writes TOML only and never rewrites `init.lua`.
4. **The loader is a sandboxed, bounded, trusted-user profile.** Luau with `os`, `io`, `package`,
   `debug`, `load*`, `dofile`, `require`, `collectgarbage` and `print` removed; 32 MiB memory, a
   2,000,000-instruction budget and a 500 ms wall budget. Only the user config directory is read;
   the project-local `<repo>/.nexus/init.lua` is never executed automatically.
5. **Lua never runs in the hot path.** Evaluation happens at startup or reload, not per keystroke,
   per frame or in the PTY path. A fatal reload error keeps the previous valid Lua layer and reports
   the diagnostic; a bad entry costs only that entry.
6. **Settings and Lua have different write rules.** Recording a chord writes the `Recorded` layer to
   `config.toml`; it never edits `init.lua`. Recorded wins over Lua, Lua wins over a default. Reset
   removes the recorded entry and falls back to Lua or the default. `unbind` removes a default in
   every context unless the user names an action.
7. **The first stage stops at the keymap.** A dynamic `RunCommand`, arbitrary palette ids,
   `nexus.config` data overrides, `nexus.command`, modes, project-local execution and event hooks
   are follow-ups. They need a two-writer config story and an off-thread execution model that this
   change deliberately does not invent.

## Alternatives

- **Keep the compile-time table and add a second resolver for Lua.** Rejected: two resolution paths
  would disagree about contexts, sequences and provenance.
- **Make Lua the only config format.** Rejected: the GUI would have to write Lua, two writers would
  fight over comments and formatting, and every Settings change would become a code edit.
- **Reuse the `nexus-skills` runtime directly.** Rejected: skills have an untrusted-package model
  with manifests, permissions and content hashes. A user-owned `init.lua` is a different trust
  profile; only the sandbox/budget ideas are shared.
- **Execute project-local Lua.** Rejected: cloning a repository must never run code.
- **Add `RunCommand` and a custom action registry now.** Rejected for this iteration: it expands the
  GPUI surface and the action-id contract before the layered keymap has settled. The resolver is
  ready for it later.

## Consequences

- Easier: one pure function answers precedence, conflicts, provenance and unbind; Settings and the
  installer cannot drift. The default build still has no `mlua` dependency.
- Easier: a sequence or context is data in a small crate, and a diagnostic is a value rather than a
  UI-specific string.
- Harder or more costly: the app must keep two representations in step — the GPUI action factory and
  the `nexus_keymap::Binding` layer. The installer must validate GPUI parseability before binding.
- Must be maintained: the `nexus-keymap` precedence/unbind/prefix tests, the `nexus-config` sandbox
  and line-diagnostic tests, and the `nexus-ui` runtime tests for recorded-over-Lua and invalid
  context/key filtering. Any new context must be added to the Settings/runtime allowlist.
- Known limit: the keycap recorder writes a single chord; multi-step sequences are authored in
  `init.lua`. The GPUI prefix/timeout integration tests are still missing.

## Update — iteration 165: `nexus.action` and the palette

Rex defines custom actions in `init.lua` with `rex.action { name, title, run, description?,
category?, keywords? }`; its AppleScript dictionary says the performable list includes "every
titled action that takes no arguments, including those your init.lua defines". The command palette
and the Lua config are therefore the same feature, not two systems. This iteration adds the minimal
version of that relation:

- `nexus-config` gains `nexus.action` (metadata plus a `run` function), `nexus.invoke(id)` and
  `run_action(path, name)`. Startup keeps only `LuaAction` metadata; the definition table lives in
  the Lua registry (the sandbox freezes globals), and `run_action` evaluates the file again in a
  fresh bounded VM and calls `run(ctx, args)`. No Lua state is held by the UI, and an edited action
  takes effect on the next run.
- `nexus-ui` turns each action into a palette row (`PaletteEntry::Custom`) after the built-in
  `COMMANDS`; filtering covers title, category, description and keywords. On Enter the action runs
  and the ids it queued with `nexus.invoke` are dispatched through `dispatch_named_action`, capped
  at 16 per run. A returned string becomes a success toast; an error becomes an error toast.
- The palette is local GPUI with a fixed 40 pt row, full-width accent selection and a 460 pt panel.
  Its key ownership is the workspace root capture (Esc/↑/↓/Enter); there is deliberately no blanket
  `on_key_down(stop_propagation)` on the overlay because that skips GPUI's second
  `dispatch_keystroke` text phase and silently swallows typed characters.

Still a follow-up, unchanged from the original decision: binding a custom action to a chord (the
keymap allowlist rejects unknown ids), `args` on actions (reported as a diagnostic and ignored), and
running Lua off the UI thread for long actions. These need the action-id and execution contracts
that this iteration did not invent.
