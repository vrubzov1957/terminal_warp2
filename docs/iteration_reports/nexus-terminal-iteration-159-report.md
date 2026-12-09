# Iteration 159 report: interface polish, localization and interaction parity

**Project:** Nexus Terminal · **Date:** 2026-12-09 · **Working document:**
`docs/working/nexus-terminal-iteration-159-working.md`

## Status

**PARTIAL**

All requested interface, localization, block-boundary, floating-pane, shortcut and notification
work is implemented and verified on macOS, Windows and WSL Linux. The Windows ConPTY prompt
regression is fixed and the Windows integration/clippy/fmt gates are green. Three items remain:
floating-pane persistence (deferred to 160-F), the Ghostty arm of the one-line matrix (needs the
prebuilt `libghostty-vt`), and a wider Russian catalog (28 of 68 ids; the runtime is complete and
the audit is clean). Iteration 160 received a full architecture document for the layered
keymap/Lua layer; no ADR for it is written until that code exists.

## What was done

1. **Tab activity signals (E1)** — `PaneView::tab_activity()` projects the block lifecycle into
   `Idle/Running/SucceededRecently/FailedRecently`; horizontal and vertical tabs draw a 6 px left
   dot (accent/success/danger). Unread survives repaint and is acknowledged only by activating the
   tab. ADR-0062.
2. **Config-driven shortcuts (E2)** — `ShortcutSpec` + `SHORTCUTS` in `nexus-ui/src/actions.rs`
   replace the compile-time list. Settings → Keyboard shortcuts groups actions, records a chord,
   validates conflicts/reserved chords, persists `AppConfig.shortcuts`, resets one/all, filters and
   copies the table as Lua. Live rebuild snapshots and restores non-owned GPUI bindings. ADR-0056.
3. **Type scale and cursor tokens (E3/E6)** — `TextScale` drives tabs, pane header, settings and
   tooltips; `window.set_rem_size` follows `ui_font_size`, so component tooltips are no longer
   larger than tab labels. `Palette::terminal_cursor()`/`terminal_cursor_text()` drive Block, Beam
   and Underline cursor shapes; settings persist `cursor_style`. The composer caret stays the
   upstream beam by design. ADR-0063.
4. **Incremental localization (E4/E5)** — new `nexus-i18n` crate: English ids, embedded partial
   catalogs, `tr`/`tr_args`, `Language::{En, Ru}`, `AppConfig.language`, Settings language row and
   live switching. `scripts/i18n_catalog.py` audits dead keys/duplicates/empty values/placeholder
   mismatch; `scripts/i18n_task.py` is the translator export/import round trip; static validation
   checks the JSON. First tranche covers the palette, settings, menus and idle composer hint.
   ADR-0059.
5. **Block separators and one-line bodies (E14/E15/E16/E18)** — the trusted `OSC 133;A` row is
   recorded by the byte scanner and used as the hard freeze boundary on both VT engines. The clamp
   is unconditional, so an empty-output one-line command freezes with no body instead of keeping
   the prompt. ConPTY's marker-before-rows order is handled twice: the C anchor is floored at the
   submit row, and the deferred settle path prefers the prompt under the cursor and raises the start
   back to the output boundary. A 20-repeat matrix covers `pwd`/`whoami`/`hostname`/`true` on
   alacritty; a five-round Windows integration test covers `Write-Output`. ADR-0060.
6. **Floating panes (E9)** — the pane-header button presents the leaf as a draggable/resizable card
   while the leaf stays in `SplitTree`; the renderer skips it and its divider, and split/duplicate/
   maximize/SSH dock it first. Pure clamp helpers are unit-tested. Persistence is deferred. ADR-0057.
7. **Themed menus and close dialogs (E10/E11)** — every menu uses one `surface_raised`/`border`/
   `rounded_lg`/`shadow_lg`/`occlude` recipe; the last hardcoded scrim (OSC 52 prompt) now uses the
   theme background at 0.55 with `rounded_xl`. Both close confirmations share
   `cancel_close_confirmation`/`confirm_close_confirmation` and the root key handler is a modal
   trap (Esc cancels, Enter confirms, everything else is swallowed).
8. **Git badge and live refresh (E12/E13)** — clean shows the branch, dirty shows file/add/delete
   counts, no repository hides the chip, detached shows the short hash; both states open Git
   Review. A 2 s per-pane poll reads `.git/HEAD`/ref/`gitdir:` and invalidates the 1.5 s cache; no
   process spawn and no watcher. ADR-0061.
9. **Composer selectors (E27/E28)** — Tab completion now shares the compact single-line geometry of
   Cmd+T quick open and Cmd+R history: one 28 px row per candidate, no header/footer/two-sided
   badges, theme background, terminal mono family and the composer text size for rows and the
   filter placeholder. Non-selected rows get a pointer hover. Added from the review after the first
   visual pass showed the old loaded card.
10. **macOS notification focus (E26)** — completion notifications go through GPUI's
    `UNUserNotificationCenter` bridge with tag `nexus-completion:<session>:<pane>`. A click
    activates the app/window and focuses the finished pane, or reopens a window. ADR-0058.
11. **Icon candidates (E29, low priority)** — `tools/icons/generate_icon_variants.py` converts
    OKLCH stops to sRGB and emits five bright candidates (Aurora, Solar Flare, Electric, Lagoon
    Glass, Orchid) plus 1024/512/256 PNGs and `assets/icons/candidates/preview.png`. The shipping
    `NexusTerminal.icns` is untouched; selection is deferred.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-i18n/` | new | Runtime, `ru.json` catalog, config language. |
| `crates/nexus-ui/src/actions.rs` | modified | Keymap registry, validation, live rebuild, tests. |
| `crates/nexus-ui/src/workspace.rs` | modified | Tabs/activity, floating panes, settings, dialogs, notification focus, selector layout. |
| `crates/nexus-ui/src/pane.rs` | modified | Block freeze/render, git badge/watch, composer placeholder, cursor overlay, selector hover. |
| `crates/nexus-ui/src/theme.rs` | modified | `TextScale`, cursor and danger tokens. |
| `crates/nexus-session/src/session.rs` | modified | Trusted A/C scanner and deferred completion settle. |
| `crates/nexus-session/src/terminal_surface.rs` | modified | Prompt anchor, floor, empty range, pad/settle tests. |
| `crates/nexus-session/src/ghostty_surface.rs` | modified | Prompt clamp and cursor override. |
| `crates/nexus-session/tests/windows_powershell_integration.rs` | modified | One-line ×5, five-line, no-integration tests. |
| `crates/nexus-domain/src/config.rs` | modified | `shortcuts`, `language`, `cursor_style`. |
| `scripts/cargo-nexus.sh` | modified | Clippy receives the generated config after the subcommand. |
| `scripts/visual_test.py` | modified | `--input-startup-ms` for slow shells. |
| `tools/icons/generate_icon_variants.py` | new | OKLCH→SVG/PNG candidate generator. |
| `assets/icons/candidates/` | new | Five candidates + contact sheet; shipping icon untouched. |
| `docs/adr/0056..0063` | new | Implemented decisions only. |
| `docs/working/nexus-terminal-iteration-160-working.md` | new | Layered keymap/Lua architecture. |

## Key decisions

ADR-0056 keymap registry, ADR-0057 floating panes as presentation, ADR-0058 macOS notification
routing, ADR-0059 localization runtime, ADR-0060 prompt-anchored block boundaries, ADR-0061 git
signature polling, ADR-0062 tab activity projection, ADR-0063 type scale and cursor tokens. The
Lua layer is planned in the 160 worklog and has no ADR until it is implemented.

## Verification

### macOS

| Command | Result |
|---|---|
| `scripts/cargo-nexus.sh test --workspace` | 80 suites, 0 failed |
| `scripts/cargo-nexus.sh test -p nexus-session --lib` | 78 passed |
| `scripts/cargo-nexus.sh test -p nexus-ui --lib` | 274 passed |
| `scripts/cargo-nexus.sh fmt --all -- --check` | passed |
| `python3 scripts/static-validate.py` | passed |
| `python3 scripts/i18n_catalog.py --check --report` | 28/68 (41.2 %), no dead keys |
| Visual harness | compact mono Tab selector, Cmd+T parity, hover path |

### Windows (native MSVC, real ConPTY)

| Command | Result |
|---|---|
| `windows_powershell_integration` | 5/5 passed, including one-line ×5 and five-line |
| `clippy -p nexus-session -p nexus-i18n -p nexus-output-store --all-targets -- -D warnings` | passed |
| `fmt --all -- --check` | passed |

### WSL Linux

Same commit (`e652c42`), Ubuntu WSL2, shallow clone on ext4, Rust 1.99.1:

| Command | Result |
|---|---|
| `check -p nexus-session -p nexus-i18n -p nexus-output-store` | passed |
| `test -p nexus-session --lib` | 78 passed, 0 failed |
| `check -p nexus-ui -p nexus-app` | passed |

## Not done and limitations

- **E9 persistence** — the floating rect is UI-local; the daemon-owned layout schema waits for
  160-F (fractions + `#[serde(default)]`).
- **Ghostty matrix** — the feature-gated one-line test needs a host with the prebuilt
  `libghostty-vt`; macOS currently runs the alacritty arm.
- **Localization coverage** — 28/68 ids. The runtime and audit are complete; the remaining chrome
  is a mechanical follow-up.
- **Notification click** — must be verified from a bundled `.app`; `cargo run` cannot register with
  `UNUserNotificationCenter`.
- **Harness-only checks** — tab dot capture, 20-run Windows scroll-button click, frame-budget hover,
  and the split block-menu screenshot remain manual/harness items.
- **Icon selection** — thirteen candidates are deliverables for review, not the shipping icon.

## Notes for the next iteration

160 should start with the layered keymap (`defaults < TOML < Lua < recorded`), then the Lua
loader/sandbox, then floating-pane persistence in the daemon layout schema. The 160 worklog already
contains the layer order, stage breakdown, test plan and risks. Do not write the Lua ADR before the
loader exists.


## Follow-up after checkpoint 5

The hosts manager is now a row-first responsive grid (1 column below 900 pt, 2 from 900 pt, 3 from
1400 pt) with unit-tested width math. Platform squares became vivid Oklab gradient tiles with
bundled white Simple Icons SVGs; no icon-pack dependency was added. Classic SSH panes show a
static grey `Classic` badge instead of a dead Blocks toggle, and the SSH closed state is a
bottom-right alert rather than a centered yellow modal.

The Windows SSH fallback was fixed at the root: the Bash probe is now POSIX-guarded with
`unset NEXUS_WINDOWS &&`, so cmd/PowerShell short-circuits before `bash` and the pane opens the
default remote shell. This was confirmed live from macOS against the Windows bench machine. Enhanced Linux
exit codes and Ctrl+C were confirmed on a local Ubuntu container and on a real Linux host (`false`
→ red `exit 1`; `sleep 30` + Ctrl+C → orange `interrupted`). The zsh OSC 7 `#` escaping bug has a
contract test. The icon generator now produces thirteen candidates and a new review sheet; the mascots are
smooth and use a top-opaque/bottom-translucent glyph gradient.

macOS after the follow-up: fmt, clippy and i18n audits pass; `nexus-ui` 277 tests and `nexus-ssh`
tests pass; the icon check reports 53 files. On Windows at `ce07c2c`, full workspace clippy
`--all-targets -- -D warnings` passed and the five ConPTY integration tests passed 5/5, including
the one-line matrix that guards the duplicated prompt row. The only remaining GUI checks need an
interactive Windows session; SSH lands in session 0.
