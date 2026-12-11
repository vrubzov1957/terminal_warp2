# Nexus Terminal — Iteration 160 working document: shortcut architecture and the optional Lua config layer

> **Document status: PARTIAL — keymap stages A–D implemented after iteration 164; stage E is a
> follow-up.**
> Started: 2026-12-09 · Last updated: 2026-12-12
> Predecessor: `docs/working/nexus-terminal-iteration-159-working.md` (E2 registry, E9 floating
> pane, E26 notification bridge).
> Roadmap: `docs/working/nexus-terminal-roadmap-152-158.md` (the file name is historical; the
> roadmap now covers 152–160).
> External research: installed Rex app (`~/.config/rex/init.lua`, resolved keymap cache,
> `ShortcutPanel`/`KeymapStore` strings), Rex/Ghostty documentation, and
> `tmp/LUA_CONFIG_LAYER_RECOMMENDATIONS.md`.

This document is the design record for finishing user-configurable shortcuts and then adding an
optional Lua config layer. It is written so a one- or two-person team can execute it in small,
independently reviewable stages. Stages A–D and the Settings surface are implemented in this
revision; stage E remains a follow-up.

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

1. `SHORTCUTS` stays the action-id/default-chord registry, but installation now goes through the
   resolved map in `nexus-ui/src/keymap.rs`: every effective binding (default, Lua, recorded) is
   rebound, and non-owned component bindings are retained by the 159 snapshot/restore algorithm.
2. A dynamic `RunCommand` for palette commands outside `SHORTCUTS` is **not in this stage**. Lua
   accepts only the stable ids shown in Settings; arbitrary palette ids remain a follow-up.
3. Rebuild the keymap with the same safe algorithm 159 uses: snapshot all bindings, drop only the
   ones owned by the resolved keymap, clear, restore the rest, add the new set. This preserves
   gpui-component defaults and avoids `Unbind`/`NoAction` residue.
4. Multi-keystroke sequences use GPUI's native `"ctrl-b n"` spelling. The resolver already rejects a
   sequence that is both a complete binding and a prefix; the GPUI prefix-leak/timeout tests are
   still to add.
5. Modes are implemented as an extra GPUI key context (for example `NexusMode:resize`) rather than
   a second dispatcher. Lua contexts are accepted as a string on `nexus.bind`; no mode API yet.

---

## 6. Lua API (minimum useful surface)

Only user-owned `init.lua` next to `config.toml` is executed in v1. A project-local
`<repo>/.nexus/init.lua` is **not** executed automatically: cloning a repository must never run
code.

Implemented v1 surface:

```lua
-- keymap
nexus.bind("cmd+k", "session-switcher")
nexus.bind("ctrl+r", "command-palette", { context = "NexusWorkspace" })
nexus.bind("ctrl+b>n", "next-tab")                 -- sequence
nexus.unbind("cmd-k")                              -- removes the default in every context
nexus.unbind("cmd-k", "session-switcher")          -- narrow to one action
```

Not implemented in this stage (see 160-E): `nexus.config` data overrides, `nexus.mode`,
`nexus.command`, `nexus.action`, event hooks, local `require`, and per-bind `args`. `args` is
reported as an unsupported warning instead of being silently dropped.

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

Reference: Rex Settings → Shortcuts (`tmp/rex_settings/6.png`, 2026-12-12). The useful shape is a
**grouped table**, not a card per action: one bold group header, one rounded container, then rows
with the action name on the left and one wide keycap on the right. A bound row shows the chord
(`⇧⌘N`); an unbound or global row shows a neutral "Record Shortcut" keycap. The filter sits above the
groups, accepts action names and chord text ("cmd+k"), and a short subtitle explains that Settings
entries override the config file.

Nexus keeps that shape and adds only what the Rex screenshot cannot show:

- the keycap is the record control; a custom row also has a small low-contrast reset control;
- the row source is a tiny label (`default`, `settings`, `init.lua:12`) so Lua-owned bindings are
  distinguishable without a second screen;
- loader and resolver diagnostics sit above the groups, in the same visual weight as the subtitle;
- "Copy as Lua" stays in the header row, and a "Reload init.lua" control sits next to it when the
  Lua feature is compiled in.

A supporting pass aligned the entire Settings surface, not only Keyboard shortcuts, with the Rex
references in `tmp/rex_settings/1-9.png`: a 220 pt coloured-icon sidebar, a compact search field with
a magnifier, a 560 pt content column, semibold sentence-case group headers, 40 pt rows and the same
keycap geometry. The sidebar's redundant "Save settings file" footer was removed; settings already
save and apply automatically, so the control only invited doubt. Evidence:
`tmp/visual-160-settings7/app-captures/app-0061.png` (Keyboard shortcuts),
`tmp/visual-160-terminal2/app-captures/app-0067.png` (Terminal),
`tmp/visual-160-appearance2/app-captures/app-0067.png` (Appearance) and
`tmp/visual-160-themes3/app-captures/app-0068.png` (Themes).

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

### 160-A — Keymap crate and resolver (no Lua) — **done**

- New `crates/nexus-keymap` with `KeyChord`, `KeySequence`, `Binding`, `Layer`, `ResolvedBinding`,
  `Diagnostic`, and `resolve(defaults, layers, known_actions) -> Resolution`.
- The 159 `SHORTCUTS` table remains in `nexus-ui/src/actions.rs` as the GPUI action factory; the
  resolver receives its ids and default chords as the `Default` layer. This keeps one action
  registry instead of a second copy.
- Unit tests: layer precedence, unbind (across contexts when the unbind has no context), sequence
  prefixes, same-layer conflicts, unknown actions, malformed chords, Rex/GPUI spelling.
- Acceptance met: the resolved defaults reproduce the 159 table; `nexus-keymap` has 10 tests.

### 160-B — Dynamic action and full GPUI binding table — **partial**

- The installer rebuilds every rebindable binding from the resolved map and keeps non-owned GPUI
  component bindings, using the 159 snapshot/restore algorithm.
- Multi-step sequences are installed through GPUI's native `"ctrl-b n"` spelling, and the resolver
  rejects a sequence that is both a complete binding and a prefix (Rex's prefix lesson). The
  GPUI-level prefix-leak/timeout tests are still missing.
- Remaining: one dynamic `RunCommand` for palette commands outside `SHORTCUTS`, and the three
  prefix tests. Lua currently binds only the actions listed in Settings.
- Acceptance for this slice: rebind any listed action live, including a Lua sequence, without
  losing component bindings.

### 160-C — Persistence and provenance — **done**

- Recorded bindings stay in `AppConfig.shortcuts` with `layer = Recorded` and source `settings`;
  Lua bindings carry `init.lua:line`.
- Settings shows the effective chord, its source and an accent when Lua or Settings owns it;
  Reset removes only the recorded entry and falls back to Lua or the default.
- No `AppConfig.shortcut_sources`: provenance is derived from the resolved layers.
- Acceptance met: restart keeps recorded bindings; a Lua binding is visible and a recorded
  binding overrides it.

### 160-D — Lua loader (keymap only) — **done**

- New `crates/nexus-config` with a Luau sandbox, 32 MiB memory, 2M-instruction and 500 ms budgets,
  and `nexus.bind` / `nexus.unbind` / `nexus.platform` / `nexus.version`.
- It loads the user config directory's `init.lua` (next to `config.toml`) after TOML, before
  recorded bindings. Only the user file is executed; project-local files are never read.
- Diagnostics carry `file:line`; semantic errors cost only the bad entry, and a fatal error keeps
  the previous layer on reload.
- `nexus-config` is behind the `lua-config` cargo feature (off by default).
- Acceptance met: a Rex-style `init.lua` binds and unbinds; a syntax error names the line; deleting
  the file restores defaults; `os`/`io`/`require` are unavailable; an infinite loop hits the budget.

### 160-E — Lua data overrides and actions (optional) — **not done**

- `nexus.config` data overrides and `nexus.command` need a two-writer config story (the GUI writes
  TOML, Lua overrides in memory) and an off-thread execution model. They are deliberately left for a
  follow-up; the keymap layer does not depend on them.
- Acceptance later: a user action appears in the palette, runs off the UI thread, and cannot block
  the UI.

### 160-F — Floating-pane persistence (carry-over from 159 E9) — **done earlier**

- Iteration 159 already persists and restores the floating rectangle; no work remains here.

---

## 9. Testing strategy

- Pure resolver tests in `nexus-keymap` (no GPUI, no files): precedence, unbind, sequences, prefix,
  conflicts, unknown actions, malformed chords, Rex/GPUI spelling.
- Loader tests in `nexus-config` with temp directories: valid bind/unbind/context, syntax error line,
  unsupported args warning, missing/empty file, hostile globals, infinite-loop budget.
- UI runtime tests in `nexus-ui/src/keymap.rs`: defaults reproduce the spec table, recorded over
  Lua, Lua unbind, unknown recorded id, invalid context, diagnostic labels.
- GPUI integration tests for dispatch and prefix handling are still to add (160-B).
- A visual harness scenario that records a shortcut, restarts the app, and asserts the chord is
  still shown and still dispatches remains a follow-up; the window capture path is currently
  unreliable.
- The full workspace gate (`scripts/check.sh`) builds the `lua-config` feature because it runs with
  `--all-features`; the default package does not.

---

## 10. Decisions, non-goals, risks and must-not-break

- Decision: the pure resolver lives in `nexus-keymap`; the optional Luau loader lives in
  `nexus-config`; the UI runtime only converts and installs. ADR-0075.
- Decision: `SHORTCUTS` remains the action factory; defaults are passed to the resolver instead of
  moving a second copy into the crate.
- Decision: Lua has no hot-path presence; one evaluation at startup or explicit reload.
- Decision: the GUI writes TOML only; `init.lua` is read-only to the app, and recorded Settings win.
- Must not break: non-owned GPUI component bindings, the 159 single-chord recorder, the settings
  punctuation chords, split/close/floating key handling, and the default build without `mlua`.
- Risk: action ids drift between the palette and `SHORTCUTS`. Mitigation: the resolver rejects an
  unknown id with a `file:line` diagnostic, and `nexus.bind` accepts only the rebindable ids.
- Risk: a full keymap rebuild drops a component binding. Mitigation: the 159 snapshot/restore
  algorithm is unchanged; a dedicated retained-binding test is still to add.
- Risk: Lua evaluation blocks startup. Mitigation: 32 MiB/2M-instruction/500 ms budgets, a lazy
  feature, and no evaluation when the file is absent.
- Risk: sequences break TUI input. Mitigation: GPUI owns matching/timeouts; the resolver rejects a
  prefix that is also a complete binding; the three prefix tests remain in 160-B.

---

## 11. ADRs

Implemented decisions:

- ADR-0056 — config-driven keymap registry with a selective rebuild.
- ADR-0075 — layered keymap and the optional Luau keymap layer
  (`docs/adr/0075-layered-keymap-and-lua-config.md`). It records the final loader contract
  (defaults < Lua < recorded, sandbox/budgets, no project-local execution) and the boundaries of
  the current stage.
- ADR-0057 — floating panes are a presentation over the split tree.
- ADR-0058 — macOS notification clicks route back to the finished pane.
- ADR-0059 — localization runtime: English ids with partial catalogs.
- ADR-0060 — block boundaries anchor on the trusted prompt row.
- ADR-0061 — git status refresh by signature polling, not a watcher.
- ADR-0062 — tab activity is a projection of pane block lifecycle.
- ADR-0063 — one type scale and theme cursor tokens for chrome.

---

## 12. Exit criteria for 160 — current status

1. Every palette command can be bound through `RunCommand` — **not done** (only the rebindable
   `SHORTCUTS` ids are accepted; arbitrary palette commands remain a follow-up).
2. Settings shows resolved bindings with provenance — **done** (grouped Rex-style table; source
   labels; no separate lock marker yet).
3. `init.lua` can bind, unbind, define sequences; diagnostics name file and line — **done** for the
   keymap layer. Data overrides and commands are not in this stage.
4. The keymap rebuild is live and lossless for component bindings — **done in code**; the GPUI
   prefix/timeout tests remain in 160-B.
5. Floating panes restore after relaunch — **done in iteration 159**.
6. Windows and Linux/WSL checks pass — full workspace gate covers them; see the report verification
   table for the exact commands that ran.

## 13. Implementation record (2026-12-12)

- `crates/nexus-keymap` — pure chord/sequence/layer resolver, provenance and diagnostics.
- `crates/nexus-config` — optional Luau loader (`nexus.bind`, `nexus.unbind`), sandbox and
  budgets, `file:line` diagnostics; feature-gated by `lua-config`.
- `crates/nexus-ui/src/keymap.rs` — process-wide runtime and GPUI installer; keeps component
  bindings, applies sequences, exposes provenance to Settings.
- `crates/nexus-ui/src/workspace.rs` — Rex-style grouped shortcut table, keycap recorder, reset,
  Lua status/diagnostics, reload and Copy as Lua.
- `crates/nexus-ui/src/actions.rs` — spec factory accepts a layer context; validation checks the
  live resolved map, so a recorded chord cannot collide with a Lua sequence.
- Nothing in the input, render or PTY hot path evaluates Lua. The loader runs once at startup or on
  the explicit reload action.

## 14. Initial repository state (2026-12-12)

- Branch `main`, starting commit `e985e2f` (iteration 164 documentation follow-up); working tree
  clean.
- The 160 design document existed since 2026-12-09 but had no product code.
- The branch already contains the 159 config-driven shortcut registry; no other contributor changes
  were in the tree.

## 15. Code map

| File / crate | Responsibility | Change |
|---|---|---|
| `crates/nexus-keymap/src/lib.rs` | Pure chords, sequences, layers, resolve, diagnostics | New crate |
| `crates/nexus-config/src/lib.rs` | Optional Luau loader, sandbox, budgets, `nexus.bind`/`unbind` | New crate |
| `crates/nexus-ui/src/keymap.rs` | Runtime: resolve layers, install GPUI bindings, reload, provenance | New module |
| `crates/nexus-ui/src/actions.rs` | Action registry; spec factory with context; live validation | Modified |
| `crates/nexus-ui/src/workspace.rs` | Grouped shortcut table, recorder, source labels, diagnostics, reload | Modified |
| `Cargo.toml`, crate manifests | Workspace members and `lua-config` feature | Modified |
| `docs/CONFIG_LUA.md`, ADR-0075 | User guide and decision record | New |
| `CHANGELOG.md` | User-visible changes | Modified |

## 16. Hypotheses and checks

| # | Hypothesis | How checked | Result |
|---|---|---|---|
| H1 | 159's single-chord TOML layer is enough for ordinary rebinding but cannot express sequences, layers or provenance. | Read `SHORTCUTS`, `apply_shortcut_overrides`, the Settings rows. | Confirmed; hence the resolver and source labels. |
| H2 | GPUI already matches multi-keystroke sequences; no custom matcher is needed. | GPUI docs/source and existing `KeyBinding::load`; resolver emits `"ctrl-b n"`. | Confirmed; the installer passes the sequence straight to GPUI. |
| H3 | The existing `mlua`/Luau runtime can host a config profile distinct from skills. | Read `nexus-skills/src/runtime.rs`; reused `Lua::new`, memory/interrupt limits, `sandbox(true)`. | Confirmed; `nexus-config` is a separate, smaller trust profile. |
| H4 | Evaluating Lua per keystroke would be unacceptable. | Architecture review; loader is called only from `keymap::init`/`reload`. | Confirmed; no hot-path call. |
| H5 | An arbitrary Lua context can crash GPUI's context parser. | The `KeyContext::parse` experiment stack-overflowed on a malformed string. | Confirmed; the runtime uses a fixed context allowlist and keeps `Keystroke::parse` as a second defense. |

## 17. Open questions

- Should `nexus.config` data overrides land next, or should `RunCommand`/arbitrary palette ids come
  first? The current keymap API is stable enough for either; data overrides need the two-writer
  config contract, `RunCommand` needs a GPUI action registration pass.
- Should the keycap recorder capture multi-step sequences, or is `init.lua` enough? Current choice:
  one chord in Settings, sequences in Lua, to keep the modal simple.
- Should `lua-config` be enabled in the default package? Current choice: off, consistent with the
  existing opt-in `skills` posture. See `docs/CONFIG_LUA.md` for the build flag.
- A `nexus config check` CLI remains a follow-up; `nexus-config` already returns structured
  diagnostics that a CLI can print.

## 18. Verification log

| Date | Command | Result | Notes |
|---|---|---|---|
| 2026-12-12 | `cargo test -p nexus-keymap` | passed | 10 resolver tests |
| 2026-12-12 | `cargo test -p nexus-config` | passed | 9 loader/sandbox tests |
| 2026-12-12 | `cargo test -p nexus-ui --lib` | passed | 299 tests, default features |
| 2026-12-12 | `cargo test -p nexus-ui --lib --features lua-config` | passed | 299 tests with the loader linked |
| 2026-12-12 | `cargo clippy -p nexus-keymap -p nexus-config -p nexus-ui --all-targets --features nexus-ui/lua-config` | passed | no warnings |
| 2026-12-12 | `cargo tree -p nexus-app -e normal \| grep -c mlua` | passed | 0 default, 2 with the feature |
| 2026-12-12 | `./scripts/check.sh` | passed | `CHECK_EXIT=0`, 303 nexus-ui + 10 keymap + 9 config tests; `tmp/check-iter160-d.log` |
| 2026-12-12 | `./scripts/package-macos.sh` | passed | `PACKAGE_EXIT=0`, 19 checks; `tmp/package-iter160-c.log` |
| 2026-12-12 | `cargo fmt --all --check`, `cargo metadata --locked`, `git diff --check` | passed | clean after the final visual edits |
| 2026-12-12 | `scripts/static-validate.py` | passed | 187645 files; workspace manifest `c1878e754050` |
| 2026-12-12 | `scripts/visual-test.sh` Keyboard shortcuts | passed | exit 0; search icon visible, semibold sentence-case group header, footer button gone; `tmp/visual-160-settings7/app-captures/app-0061.png` |
| 2026-12-12 | `scripts/visual-test.sh` Terminal / Appearance / Themes | passed | exit 0 per run; `tmp/visual-160-terminal2/`, `tmp/visual-160-appearance2/`, `tmp/visual-160-themes3/`; host-level window finder still flakes with exit 3 on some runs but self-capture succeeds |

## 19. Step log

- 2026-12-09 — Design document written from the installed Rex app, its resolved keymap cache and
  `tmp/LUA_CONFIG_LAYER_RECOMMENDATIONS.md`.
- 2026-12-12 — Iteration 164 closed; started the 160 implementation on the same tree.
- 2026-12-12 — Added `nexus-keymap` with the layered resolver and tests.
- 2026-12-12 — Added the optional `nexus-config` Luau loader with budgets, safe globals and
  `file:line` diagnostics; added loader tests.
- 2026-12-12 — Added the UI runtime and rewired installation/validation; kept component bindings.
- 2026-12-12 — Rebuilt the Settings shortcut page as a Rex-style grouped table with keycaps,
  source labels, diagnostics, reload and recorded-only Copy as Lua.
- 2026-12-12 — Added ADR-0075, `docs/CONFIG_LUA.md`, CHANGELOG and this implementation record.
- 2026-12-12 — Supporting visual pass: aligned General, Terminal, Appearance, Themes and the shared
  Settings chrome with `tmp/rex_settings/1-9.png`; added the search magnifier, normalized group
  headers and row metrics, and removed the redundant "Save settings file" footer after confirming
  settings already save and apply automatically.
