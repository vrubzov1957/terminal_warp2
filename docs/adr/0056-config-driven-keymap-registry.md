# ADR 0056 — Config-driven keymap registry with a selective rebuild

- **Status:** accepted (iteration 159)
- **Date:** 2026-12-09
- **Related:** `crates/nexus-ui/src/actions.rs`, `crates/nexus-domain/src/config.rs`,
  `docs/working/nexus-terminal-iteration-159-working.md`,
  `docs/working/nexus-terminal-iteration-160-working.md`

## Context

Before iteration 159 every shortcut was a compile-time `KeyBinding` in one large `init` array.
Settings could only display a static list; users could not change a chord, conflicts were invisible,
and there was no place to persist a choice. Rex solves this with layered keymaps
(`default < init.lua < recorded`) and a resolved `{action, keys, source}` list; Ghostty solves it
with a strictly validated config file. Nexus needs the same user control without importing a second
resolver or a scripting runtime into the hot path.

GPUI already parses chords, matches multi-keystroke sequences and resolves contexts. It has no
per-action removal API, only `key_bindings()` (read), `clear_key_bindings()` and `bind_keys()`.

## Decision

1. **One Rust registry is the source of truth for rebindable shortcuts.**
   `ShortcutSpec { id, label, group, context, default_chord, action_name, make }` and the
   `SHORTCUTS` table live in `nexus-ui/src/actions.rs`. The stable `id` is the same string the
   command palette uses.
2. **The user layer is data, not code.** `AppConfig.shortcuts: BTreeMap<String, String>` maps
   `action id -> canonical chord` (`ctrl-alt-cmd-shift-key`). It is read before the first window
   and written by the Settings recorder.
3. **Live changes rebuild only the owned bindings.**
   `apply_shortcut_overrides` snapshots the live keymap, drops bindings whose action name is in
   `SHORTCUTS`, clears the keymap, restores every other binding (including gpui-component
   defaults), then adds one binding per spec using the effective chord. No `Unbind`/`NoAction`
   residue and no component re-registration.
4. **Validation happens before persistence.** A chord must parse, carry a non-modifier key, use at
   least one of Ctrl/Alt/Cmd (function keys exempt), avoid macOS-reserved chords, and not collide
   with another action in the same context. Chords are compared by parsed key and modifiers, not
   by modifier spelling order.
5. **The registry is the compile target for a future Lua layer.** A Lua loader (iteration 160) will
   produce the same `action id -> chord` map; it will not introduce a parallel keymap model.

## Consequences

- Recording a shortcut applies immediately and survives restart; the old chord of a rebound action
  is removed because its default binding was dropped in the rebuild.
- Actions with several context aliases (history, quick open) are intentionally not in the table
  yet; a rebind would remove an alias used inside an overlay. Iteration 160 makes aliases part of
  the spec.
- The snapshot/restore step must stay lossless. A test that counts retained non-owned bindings is
  required when 160 extends the table.
- The config file remains human-editable TOML; no Lua is needed for basic rebinding.

## Alternatives considered

- **Keep compile-time bindings and add a second dispatcher.** Rejected: two resolution paths would
  disagree about contexts and sequences.
- **Use `Unbind` to remove old defaults.** Rejected: an unbind marker permanently disables that
  chord for the action, so a live reset cannot restore it without a full rebuild anyway.
- **Clear and re-run `gpui_component::init`.** Rejected: action registration is process-wide and
  panics on duplicates.
