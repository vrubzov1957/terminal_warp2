# Iteration 160 report: layered keymap and optional Lua config

**Project:** Nexus Terminal · **Date:** 2026-12-12 · **Working document:**
`docs/working/nexus-terminal-iteration-160-working.md` · **ADR:**
`docs/adr/0075-layered-keymap-and-lua-config.md`

## Status

**PARTIAL**

The keymap half of iteration 160 is implemented: a pure layered resolver, a Rex-style Settings
table, an optional Luau `init.lua` keymap layer, provenance, live reload and file/line diagnostics.
The stage is partial because two parts of the original plan are deliberately deferred: a dynamic
`RunCommand` for arbitrary palette commands and `nexus.config` data overrides / `nexus.command`.
The default product still does not link `mlua`; the Lua layer is opt-in with the `lua-config`
feature. A supporting visual pass brought the whole Settings surface into the Rex layout language
(sidebar, search field, typography, group headers, row height) and removed the redundant
"Save settings file" footer; isolated self-captures of General, Terminal, Appearance, Themes and
Keyboard shortcuts confirm it. The host-level window finder still fails intermittently, but the
app's own frame capture worked for every screen.

## What was done

1. **Rex-style shortcut settings** — **done**. Settings → Keyboard shortcuts is a grouped table:
   action name on the left, one wide keycap on the right, a filter that also matches chords, reset
   for recorded rows, a source label (`settings`, `init.lua:12`), and loader/resolver diagnostics
   above the groups. Evidence: `crates/nexus-ui/src/workspace.rs`, the layout reference
   `tmp/rex_settings/6.png`, and the keymap runtime tests.
2. **Pure layered keymap** — **done**. `crates/nexus-keymap` owns chords, sequences, layers,
   provenance and diagnostics with `Default < Lua < Recorded` precedence. `unbind` removes a default
   in all contexts, a later layer replaces the same context/sequence, and a sequence that is also a
   complete binding is rejected with a hint. Evidence: 10 tests in `crates/nexus-keymap/src/lib.rs`.
3. **Optional Lua keymap layer** — **done**. `crates/nexus-config` evaluates the user's `init.lua`
   next to `config.toml` with the Luau sandbox, 32 MiB memory, 2M instructions and 500 ms wall time.
   API: `nexus.bind`, `nexus.unbind`, `nexus.platform`, `nexus.version`; `nexus.unbind` accepts an
   optional action. Evidence: 9 tests in `crates/nexus-config/src/lib.rs`, including syntax error
   line, hostile globals and the instruction budget.
4. **Runtime and install path** — **done**. `crates/nexus-ui/src/keymap.rs` resolves the three
   layers, validates GPUI parseability and contexts, installs the resolved bindings while retaining
   every non-owned component binding, and exposes provenance to Settings. Evidence: runtime tests
   for recorded-over-Lua, Lua unbind, unknown id, invalid context and diagnostic labels.
5. **Live reload and Settings write rules** — **done**. Recording writes `config.toml` only; Lua is
   read-only. Reset falls back to Lua or the default. "Reload init.lua" re-evaluates the file; a
   fatal error keeps the previous valid layer. "Copy as Lua" emits recorded overrides as
   `nexus.bind(...)` lines. Evidence: `reload_lua_keymap`, `commit_shortcut`, `reset_shortcut`,
   `copy_shortcuts_as_lua`.
6. **Feature boundary** — **done**. `nexus-config` is behind `nexus-ui/lua-config` and
   `nexus-app/lua-config`; the default package has no `mlua` dependency. Evidence: Cargo manifests;
   `docs/CONFIG_LUA.md` documents the build flag.
7. **Not implemented: arbitrary palette commands** — **not done**. A dynamic `RunCommand` and binding
   of palette ids outside `SHORTCUTS` are deferred to 160-B follow-up. Lua accepts only the
   rebindable action ids shown in Settings.
8. **Not implemented: data overrides and commands** — **not done**. `nexus.config`, `nexus.command`,
   `nexus.action`, modes, project-local Lua and event hooks are deferred to 160-E; they need a
   two-writer config contract and an off-thread command model.
9. **Settings-wide Rex visual alignment** — **done (supporting)**. Shared Settings chrome now uses a
   220 pt sidebar, a 560 pt content column, a compact search field with a magnifier icon, semibold
   sentence-case group headers and 40 pt rows. The duplicate "Save settings file" control was
   removed because saves and application are already automatic. Evidence:
   `tmp/visual-160-settings7/app-captures/app-0061.png` (Keyboard shortcuts, no footer button),
   `tmp/visual-160-terminal2/app-captures/app-0067.png`,
   `tmp/visual-160-appearance2/app-captures/app-0067.png`,
   `tmp/visual-160-themes3/app-captures/app-0068.png`.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-keymap/Cargo.toml`, `crates/nexus-keymap/src/lib.rs` | new | Pure chord/sequence/layer resolver, provenance, diagnostics and tests. |
| `crates/nexus-config/Cargo.toml`, `crates/nexus-config/src/lib.rs` | new | Optional Luau keymap loader with sandbox, budgets and `file:line` diagnostics. |
| `crates/nexus-ui/src/keymap.rs` | new | Process-wide runtime, GPUI installer, GPUI validity checks, reload and provenance. |
| `crates/nexus-ui/src/actions.rs` | modified | Spec factory accepts a layer context; live validation checks the resolved map; removed the old override-only installer. |
| `crates/nexus-ui/src/workspace.rs` | modified | Rex-style grouped shortcut table, keycap recording, source labels, diagnostics, reload and recorded-only Copy as Lua; Settings-wide Rex layout pass and removal of the redundant "Save settings file" footer. |
| `crates/nexus-ui/src/theme.rs` | modified | Settings section title scale reduced to 1.5 for the Rex typography. |
| `crates/nexus-ui/src/lib.rs` | modified | Registered the keymap module. |
| `crates/nexus-ui/Cargo.toml` | modified | Added `nexus-keymap`; optional `nexus-config` and `lua-config` feature. |
| `crates/nexus-app/Cargo.toml` | modified | Forwarded the optional `lua-config` feature. |
| `Cargo.toml`, `Cargo.lock` | modified | Added the two workspace crates and the new dependency edges. |
| `docs/adr/0075-layered-keymap-and-lua-config.md` | new | Decision record for the layered keymap and optional Lua boundary. |
| `docs/CONFIG_LUA.md` | new | User guide: enable, file location, API, precedence, reload, sandbox, limits. |
| `README.md` | modified | Short Russian section pointing at Settings and the optional `init.lua` guide. |
| `docs/working/nexus-terminal-iteration-160-working.md` | modified | Implementation status, decisions, code map, hypotheses, verification and step log. |
| `CHANGELOG.md` | modified | User-visible iteration-160 entry. |

## Key decisions

- **The resolver is pure and separate from GPUI and Lua.** `crates/nexus-keymap` has no UI, `mlua`,
  TOML or hot-path dependency; the UI registry remains the action factory. ADR-0075.
- **Layers are `Default < Lua < Recorded`.** Lua is a behaviour layer, not a replacement for
  `config.toml`; Settings writes TOML only and never edits `init.lua`. ADR-0075.
- **Lua is opt-in and never in the hot path.** The loader runs once at startup or on explicit
  reload, under a small Luau sandbox with memory/instruction/wall budgets. The default build has no
  `mlua`. ADR-0075.
- **Only the user config file is executed.** A project-local `init.lua` is never read
  automatically. ADR-0075.
- **The first stage stops at the keymap.** Dynamic `RunCommand`, data overrides, commands, modes and
  events are follow-ups with a different trust/execution model. ADR-0075.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `cargo test -p nexus-keymap` | passed | 10 tests, 0 failures. |
| `cargo test -p nexus-config` | passed | 9 tests, 0 failures. |
| `cargo test -p nexus-ui --lib --features lua-config` | passed | 299 tests, 0 failures. |
| `cargo clippy -p nexus-keymap -p nexus-config -p nexus-ui --all-targets --features nexus-ui/lua-config` | passed | No warnings. |
| `cargo tree -p nexus-app -e normal \| grep -c mlua` | passed | 0 for the default build; 2 with `--features lua-config`, so the default binary still has no Lua runtime. |
| `cargo metadata --locked --config 'resolver.lockfile-path="Cargo.lock"'` | passed | Root lockfile is consistent with the new workspace members. |
| `./scripts/check.sh` | passed | `CHECK_EXIT=0`; 303 nexus-ui tests with all features, 10 keymap, 9 config; log `tmp/check-iter160-d.log`. |
| `./scripts/package-macos.sh` | passed | `PACKAGE_EXIT=0`; 19 package checks; archive `dist/Nexus-Terminal-macos-unsigned.zip`; log `tmp/package-iter160-c.log`. |
| `cargo fmt --all --check`, `cargo metadata --locked`, `git diff --check` | passed | Clean tree checks after the final visual edits. |
| `scripts/static-validate.py` | passed | `Static validation passed: 187645 files`. |
| `scripts/visual-test.sh` | passed | Isolated self-captures for General, Terminal, Appearance, Themes and Keyboard shortcuts; Keyboard shortcuts exited 0 and shows the removed footer. Host-level window finding still flakes with exit 3, but the app capture path is intact. |

**Pre-existing errors** (existed before the iteration):

- Window-only `screencapture` / ScreenCaptureKit fails with `SCStreamErrorDomain -3801` and the
  visual-test window finder exits with code 3 while the installed app runs. Recorded in iteration
  163/164; not introduced here.

**Fixed errors and their regression tests**:

- None of the pre-existing errors were fixed. The new behavior is pinned by new tests rather than a
  previously red test.

## Commands

```bash
# pure resolver
cargo test -p nexus-keymap

# optional loader
cargo test -p nexus-config

# UI runtime and settings model
cargo test -p nexus-ui --lib --features lua-config

# lint the new crates and the UI
cargo clippy -p nexus-keymap -p nexus-config -p nexus-ui --all-targets --features nexus-ui/lua-config

# run with the Lua layer enabled
cargo run -p nexus-app --features lua-config

# full gate / package
./scripts/check.sh
./scripts/package-macos.sh
```

**Manual verification:**

1. Start the app with `cargo run -p nexus-app --features lua-config` and open Settings → Keyboard
   shortcuts.
2. Confirm the grouped table, the keycap on the right, and the source label under a row.
3. Click a keycap, press a chord, and confirm the row changes immediately and
   `config.toml` contains the recorded id.
4. Put `init.lua` next to `config.toml` with `nexus.bind("ctrl+b>n", "next-tab")`; press
   **Reload init.lua** and confirm the source label changes to `from init.lua:line`.
5. Add `nexus.unbind("cmd-d")` and reload; confirm Split Right shows `Record Shortcut`/unbound and
   `cmd-d` no longer splits.
6. Introduce a syntax error in `init.lua` and reload; confirm the previous bindings stay active and
   the diagnostic names the line.
7. Remove `init.lua` and reload; confirm defaults and recorded settings return.
8. Start the default build (`cargo run -p nexus-app`) and confirm Settings has no Lua status or
   reload control and the app still installs the recorded shortcuts.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Dynamic `RunCommand` for arbitrary palette commands | It needs a process-wide dynamic GPUI action and action-id validation beyond the rebindable table; deferred to keep this iteration's surface small. | `crates/nexus-ui/src/keymap.rs` accepts only `SHORTCUTS` ids. |
| `nexus.config` data overrides | It needs a two-writer contract (GUI writes TOML, Lua overrides in memory) and validation of the merged config; deferred to 160-E. | `docs/CONFIG_LUA.md`, current API list. |
| `nexus.command`, `nexus.action`, modes, event hooks | They need an off-thread execution model and a separate trust profile; not part of the keymap stage. | ADR-0075. |
| Multi-step sequence recording in Settings | The keycap recorder writes one chord; sequences are authored in `init.lua`. Keeps the modal simple for v1. | `commit_shortcut` and `validate_shortcut`. |
| GPUI prefix/timeout integration tests | The resolver rejects prefix ambiguity, but the three PTY prefix-leak tests are still 160-B work. | `docs/working/nexus-terminal-iteration-160-working.md` §8. |
| Host-level window recording | The ScreenCaptureKit window finder still fails intermittently (`SCStreamErrorDomain -3801`); app self-capture works and was used for the visual pass. | `tmp/visual-160-settings7/`, `tmp/visual-160-terminal2/`, `tmp/visual-160-appearance2/`, `tmp/visual-160-themes3/`; pre-existing capture limitation. |

## Notes for the next iteration

- Add `RunCommand` next if arbitrary palette bindings matter: register one dynamic action, route it
  through `dispatch_named_action`, and let Lua accept palette ids after the same known-id check.
- If data overrides are next, settle the base/effective config split first so saving from Settings
  never copies Lua-overridden values into `config.toml`.
- Add the GPUI prefix/timeout tests before advertising sequences broadly; a PTY user must not lose
  `ctrl-b` because a prefix did not resolve.
- Consider a small `nexus config check` for CI and dotfile users; `nexus-config` already returns
  structured diagnostics.
- Keep the context allowlist in `nexus-ui/src/keymap.rs` in step with any new GPUI context.
