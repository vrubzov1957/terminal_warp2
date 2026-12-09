# Nexus Terminal — Iteration 160 working document: shortcut architecture and the optional Lua config layer

> **Document status: PLANNED — no product code in this revision.**
> Started: 2026-12-09 · Last updated: 2026-12-09
> Predecessor: `docs/working/nexus-terminal-iteration-159-working.md` (E2 registry, E9 floating
> pane, E26 notification bridge).
> Roadmap: `docs/working/nexus-terminal-roadmap-152-158.md` (the file name is historical; the
> roadmap now covers 152–160).
> External research: installed Rex app (`~/.config/rex/init.lua`, resolved keymap cache,
> `ShortcutPanel`/`KeymapStore` strings), Rex/Ghostty documentation, and
> `tmp/LUA_CONFIG_LAYER_RECOMMENDATIONS.md`.

This document is the design record for finishing user-configurable shortcuts and then adding an
optional Lua config layer. It is written so a one- or two-person team can execute it in small,
independently reviewable stages. Nothing here is implemented yet.

---

## 1. Why this exists

Iteration 159 ships a Rust keymap registry:

- `SHORTCUTS` in `crates/nexus-ui/src/actions.rs` is the single list of rebindable actions.
- `AppConfig.shortcuts: BTreeMap<String, String>` stores `action id -> canonical chord`.
- `apply_shortcut_overrides` rebuilds only the owned bindings at runtime.
- Settings → Keyboard shortcuts records, validates conflicts, resets and persists.

That is enough for the 159 acceptance criteria, but it has three deliberate limits:

1. actions with several context aliases (history, quick open) are not rebindable yet;
2. there is no way to express key sequences (`ctrl+b>n`), modes, or a user action in a config file;
3. the config is TOML only; Rex and WezTerm users expect an `init.lua`.

The goal of 160 is to remove those limits **without** turning the config into an unmaintainable
second application. The proven split is:

> **TOML — data written by the GUI. Lua — behaviour written by the user.**
> Defaults < `config.toml` < `init.lua` < shortcuts recorded in Settings.

Rex is the reference for the keymap model (layers, provenance, sequences, recording, diagnostics).
Ghostty is the reference for restraint: a strict, validated config that never runs in the hot path.
GPUI already provides multi-keystroke matching and `clear_key_bindings`, so no custom resolver is
needed.

---

## 2. What Rex actually does (research notes)

These notes come from the installed app and its files, not from memory:

- `~/.config/rex/init.lua` is user-owned and never rewritten by the GUI. The installed file uses
  `rex.bind("cmd+k", "com.superlogical.terminal.clear")` and `rex.bind("shift+cmd+k", "session.switch")`.
- Rex resolves several layers into one list of `{action, keys, source}` entries. The cached
  resolved keymap in `~/Library/Caches/<bundle>/Keymap/...json` records `source` as `default`,
  `init.lua:4`, or a recorded layer. This is exactly the provenance model Settings should show.
- Rex has a `ShortcutPanel` with: grouped rows, a filter, "Record Shortcut", conflict messages
  ("Another action is bound to this key first", "Another app already uses this shortcut"),
  per-shortcut and global reset, and "Copy Shortcuts as Lua".
- Sequences (`ctrl+b>v`) are internal-only in Rex; global shortcuts must be a single chord.
- Modes are named binding sets; the default mode applies when no mode is active.
- `rex.unbind(key[, action])` removes a binding, including a built-in default.
- Ghostty uses `keybind = ...` config lines, validates them strictly, and has no scripting layer.
  Its value for Nexus is the validation and the "config is not in the hot path" rule, not a format.

Conclusion: do not invent a third model. Use GPUI's keymap, a small pure layer resolver, and a
sandboxed Lua front end that produces the same data the Rust registry already consumes.

---

## 3. Target architecture

```
                 ┌──────────────────────────────────────────────┐
                 │ nexus-keymap (pure Rust, no GPUI, no mlua)   │
                 │  KeyChord, KeySequence, Binding, Mode,       │
                 │  Layer, ResolvedBinding, Diagnostic          │
                 └───────────────┬──────────────────────────────┘
                                 │ resolved bindings + diagnostics
        ┌────────────────────────┴─────────────────────────┐
        │                                                  │
┌───────▼─────────┐                              ┌─────────▼──────────┐
│ nexus-config    │                              │ nexus-ui/actions   │
│ TOML + Lua eval │                              │ GPUI KeyBinding +  │
│ (mlua/Luau)     │                              │ RunCommand action  │
└───────┬─────────┘                              └─────────┬──────────┘
        │                                                  │
        └───────────────► resolved keymap ◄────────────────┘
                         (rebuilt on change)
```

Rules:

1. `nexus-keymap` is pure data. It knows chords, sequences, modes, layers, conflicts and
   provenance. It does not know GPUI, mlua, TOML or the UI.
2. `nexus-config` owns file loading. It depends on `nexus-domain` and `mlua`, never on `nexus-ui`.
3. `nexus-ui` compiles a `ResolvedKeymap` into GPUI `KeyBinding`s and dispatches through one
   generic action. No UI code parses Lua.
4. Lua is evaluated once at startup or on an explicit reload. It never runs per keystroke, per
   frame, or in the PTY path.
5. The GUI writes TOML only. `init.lua` is read-only to the app.

---

## 4. Keymap model

```rust
pub struct KeyChord { pub modifiers: Modifiers, pub key: String }
pub struct KeySequence(pub Vec<KeyChord>);

pub enum Layer { Default, Config, Lua, Recorded }

pub struct Binding {
    pub action: String,          // stable id, e.g. "workspace.new-tab"
    pub sequence: KeySequence,
    pub context: Option<String>, // GPUI context, e.g. "NexusWorkspace"
    pub mode: Option<String>,
    pub args: Option<serde_json::Value>,
    pub layer: Layer,
    pub source: String,          // "default", "init.lua:12", "settings"
}

pub struct ResolvedBinding {
    pub action: String,
    pub sequence: KeySequence,
    pub context: Option<String>,
    pub source: String,
}

pub struct Diagnostic {
    pub severity: Severity,      // Error | Warning
    pub source: String,          // file and line when known
    pub message: String,
    pub hint: Option<String>,
}
```

Resolution:

- Higher layers replace a binding with the same `(sequence, context, mode)`.
- `unbind` removes the matching default as well.
- A sequence that is a prefix of another stays a prefix; GPUI handles the timeout.
- A chord that is both a complete binding and a prefix is an error (Rex's `prefix>prefix` lesson:
  make it explicit, do not guess).
- Conflicts are reported per `(sequence, context, mode)`; the first layer wins and the diagnostic
  names both actions.

Stable action ids are the same strings used by the command palette (`COMMANDS`). The 159 table is
the seed; 160 adds the remaining actions and their aliases.

---

## 5. GPUI integration

1. Replace the per-action `SHORTCUTS` table with a `ResolvedKeymap` produced by the resolver.
2. Add one dynamic action:
   ```rust
   pub struct RunCommand { pub id: SharedString, pub args: Option<serde_json::Value> }
   ```
   `RunCommand` dispatches through the existing `dispatch_named_action` path, so every palette
   command and every user action uses one binding type.
3. Rebuild the keymap with the same safe algorithm 159 uses: snapshot all bindings, drop only the
   ones owned by the resolved keymap, clear, restore the rest, add the new set. This preserves
   gpui-component defaults and avoids `Unbind`/`NoAction` residue.
4. Multi-keystroke sequences use GPUI's native `"ctrl-b n"` spelling. Tests must prove:
   - `ctrl+b` does not leak to the PTY while it is a pending prefix;
   - `ctrl+b ctrl+b` sends `ctrl+b` to the terminal (Rex's `prefix>prefix`);
   - a pending prefix is cleared by timeout or Escape.
5. Modes are implemented as an extra GPUI key context (for example `NexusMode:resize`) rather than
   a second dispatcher.

---

## 6. Lua API (minimum useful surface)

Only user-owned `~/.config/nexus/init.lua` is executed in v1. A project-local
`<repo>/.nexus/init.lua` is **not** executed automatically: cloning a repository must never run
code.

```lua
-- keymap
nexus.bind("cmd+k", "workspace.command-palette")
nexus.bind("ctrl+r", "history.open", { context = "NexusPrompt" })
nexus.bind("ctrl+b>n", "workspace.next-tab")       -- sequence
nexus.bind("cmd+d", "pane.split", { args = { direction = "right" } })
nexus.unbind("cmd+k")                              -- removes default too

-- modes (optional in v1)
nexus.mode("resize", {
  { "h", "pane.focus-left" },
  { "l", "pane.focus-right" },
})

-- data overrides (read-only view of the TOML config)
local config = nexus.config
config.terminal.font_size = 13.5
return config
```

Normalization:

- Accept Rex spelling `ctrl+alt+shift+cmd+k`; convert to GPUI `ctrl-alt-shift-cmd-k`.
- `>` becomes a sequence separator (`ctrl+b>n` -> `"ctrl-b n"`).
- Reject unknown keys, unknown action ids, bare modifier chords and macOS-reserved chords with a
  diagnostic that names the file and line.

Security and budgets (reuse `nexus-skills` runtime patterns):

- Luau sandbox, memory limit, instruction budget and wall-clock budget.
- Remove `io`, `os`, `package`, `debug`, `load*`, `dofile`, raw `require`; allow local modules only
  from `~/.config/nexus/lua/`.
- `init.lua` is trusted user code, but still cannot reach PTYs, the daemon, SQLite, Keychain, SSH
  or GPUI directly.
- Cache the resolved keymap by a hash of `init.lua` plus included modules; do not re-evaluate when
  unchanged.

---

## 7. Settings UX

- The Keyboard shortcuts page shows the resolved binding, its source (`Default`, `config.toml`,
  `init.lua:12`, `Recorded`) and a lock marker when `init.lua` owns the binding.
- Recording a chord writes the recorded layer only; it does not edit `init.lua`.
- Reset removes the recorded entry and falls back to the next layer.
- "Copy as Lua" emits the recorded entries as `nexus.bind(...)` lines (already present in 159).
- Diagnostics appear above the list: errors block the keymap load, warnings do not.
- A `nexus config check` CLI command returns non-zero on errors and prints warnings.

---

## 8. Stages

Each stage is independently shippable and testable.

### 160-A — Keymap crate and resolver (no Lua)

- Create `nexus-keymap` with `KeyChord`, `KeySequence`, `Binding`, `Layer`, `ResolvedBinding`,
  `Diagnostic`, and `resolve(layers) -> (Vec<ResolvedBinding>, Vec<Diagnostic>)`.
- Move the 159 `SHORTCUTS` data into the crate as `DEFAULT_BINDINGS`, including actions with
  multiple aliases.
- Unit tests: layer precedence, unbind, sequence prefixes, conflicts, unknown actions, malformed
  chords, platform-reserved chords.
- Acceptance: the resolver reproduces the 159 keymap byte-for-byte and the existing tests pass.

### 160-B — Dynamic action and full GPUI binding table

- Add `RunCommand` and route it through `dispatch_named_action`.
- Generate every rebindable binding from the resolved keymap.
- Add multi-keystroke tests (prefix leak, `prefix>prefix`, timeout).
- Acceptance: rebinding any listed action, including history and quick open, works live; no
  component binding is lost.

### 160-C — Persistence and provenance

- Store recorded bindings with `layer = Recorded` and a source string.
- Settings shows the source and lock marker.
- Add `AppConfig.shortcut_sources` only if it can be derived; prefer deriving from the layers.
- Acceptance: restart keeps recorded bindings; a `config.toml` binding overrides a default; a
  recorded binding overrides both; reset falls back correctly.

### 160-D — Lua loader (keymap only)

- New `nexus-config` module with a Luau sandbox and the `nexus.bind` / `nexus.unbind` API.
- Load `~/.config/nexus/init.lua` after TOML, before recorded bindings.
- Diagnostics carry file and line; `nexus config check` prints them.
- Hash-based cache; no VM when the file is absent.
- Acceptance: the Rex-style `init.lua` from the research notes works; a syntax error blocks only
  the Lua layer and reports the line; deleting the file restores defaults.

### 160-E — Lua data overrides and actions (optional)

- `nexus.config` returns a deep copy of `AppConfig`; the returned table is validated by the same
  `AppConfig::validated()` path.
- `nexus.action{ name, title, run = function(ctx) ... end }` with a strict `ctx` API (exec,
  read file, prompt) and the same budgets as skills.
- No project-local execution in this stage either.
- Acceptance: a user action appears in the palette, runs out of process, and cannot block the UI.

### 160-F — Floating-pane persistence (carry-over from 159 E9)

- Bump the layout schema once, with `#[serde(default)]`:
  ```toml
  [tabs.floating.<pane-key>]
  x = 0.42
  y = 0.18
  width = 0.68
  height = 0.62
  ```
  Fractions, not pixels, so the card survives a window resize and a different DPI.
- The daemon remains the single layout writer; the client sends the floating map with the normal
  layout update, and restore clamps it to the tab body.
- Acceptance: float, drag, resize, quit, relaunch -> the same card; a corrupt/missing entry docks
  the pane instead of hiding it.

---

## 9. Testing strategy

- Pure resolver tests in `nexus-keymap` (no GPUI, no files).
- Loader tests with temp directories and fixture `init.lua` files (valid, syntax error, unknown
  action, conflict, unbind, sequence, module require).
- GPUI integration tests for dispatch and prefix handling.
- A visual harness scenario that records a shortcut, restarts the app, and asserts the chord is
  still shown and still dispatches.
- Windows and Linux/WSL runs for the loader and the keymap rebuild.

---

## 10. Non-goals and risks

- No plugin marketplace, no remote code, no project-local Lua in v1.
- No second config writer: Lua never writes TOML.
- No custom key resolver: GPUI keeps owning matching and timeouts.
- Risk: action ids drift from palette ids. Mitigation: one registry, one test that every
  `RunCommand` id resolves through `command_for`.
- Risk: a full keymap rebuild drops a component binding. Mitigation: the snapshot/restore
  algorithm from 159 plus a test that counts retained bindings.
- Risk: Lua evaluation blocks startup. Mitigation: instruction/wall budgets, lazy VM, hash cache.
- Risk: sequences break TUI input. Mitigation: the three prefix tests in 160-B, and a documented
  rule that a sequence prefix must not be a bare control character used by the PTY unless the user
  opts in.

---

## 11. ADRs

Implemented decisions already have ADRs (do not rewrite them):

- ADR-0056 — config-driven keymap registry with a selective rebuild.
- ADR-0057 — floating panes are a presentation over the split tree.
- ADR-0058 — macOS notification clicks route back to the finished pane.
- ADR-0059 — localization runtime: English ids with partial catalogs.
- ADR-0060 — block boundaries anchor on the trusted prompt row.
- ADR-0061 — git status refresh by signature polling, not a watcher.
- ADR-0062 — tab activity is a projection of pane block lifecycle.
- ADR-0063 — one type scale and theme cursor tokens for chrome.

**Do not write an ADR for the Lua config layer until 160-D is implemented.** The design in this
document is a plan, not a decision record; a planned ADR would describe code that does not exist.
When 160-D lands, record the final loader contract (layers, sandbox, diagnostics, no project-local
execution) as a new ADR and link it here.

---

## 12. Exit criteria for 160

1. Every palette command can be bound through `RunCommand`, including aliases and sequences.
2. Settings shows resolved bindings with provenance and lock markers.
3. `init.lua` can bind, unbind, define sequences and override data; diagnostics name file and line.
4. The keymap rebuild is live, lossless for component bindings, and covered by tests.
5. Floating panes restore after relaunch.
6. Windows and Linux/WSL checks pass; the 159 report links this document.
