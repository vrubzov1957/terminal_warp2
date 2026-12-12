# Iteration 159 report: interface polish, localization and interaction parity

**Project:** Nexus Terminal · **Date:** 2026-12-09 · **Working document:**
`docs/working/nexus-terminal-iteration-159-working.md`

## Status

**COMPLETE, with a documented Windows limitation**

All requested interface, localization, block-boundary, floating-pane, shortcut and notification
work is implemented and verified on macOS, Windows and WSL Linux. The Windows ConPTY prompt
regression is fixed and the Windows integration/clippy/fmt gates are green. Floating panes now
persist across relaunch, the Ghostty arm of the one-line matrix builds and runs, and the Russian
catalog covers 65 of 68 ids (95.6 %) with a clean audit. The macOS notification click was confirmed
on the installed `.app`: it opens Nexus Terminal, the finished tab and a focused composer.

One architectural gap remains outside this iteration: Windows has no named-pipe daemon transport,
so the app falls back to InProc sessions and closing the window ends running commands. The measured
fallback and the implementation plan live in `docs/working/nexus-terminal-iteration-156G-working.md`;
this report does not claim Windows client/server parity. Iteration 160 received a full architecture
document for the layered keymap/Lua layer; no ADR for it is written until that code exists.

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
   maximize/SSH dock it first. The rectangle lives on `Tab.floating` and in the daemon layout
   (`LayoutFloatingPane`, `LayoutCommand::SetFloatingPane`), is stored in tab-body points and is
   clamped on render/restore; a stale `pane_key` restores the tab tiled. `LAYOUT_SCHEMA_VERSION`
   stays 2 because the field is additive. Verified across relaunch on macOS and Windows. ADR-0057.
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
    activates the app/window and focuses the finished pane, or reopens a window. The pane is found
    by `pane_key` (the notification session id is not the workspace session id), the tab switch and
    composer focus are deferred until macOS has activated the app, and a windowless reopen retries
    once a window exists. Verified manually on the installed release. ADR-0058.
11. **Icon candidates (E29, low priority)** — `tools/icons/generate_icon_variants.py` converts
    OKLCH stops to sRGB and emits thirteen bright candidates plus 1024/512/256 PNGs and
    `assets/icons/candidates/preview.png`. The shipping `NexusTerminal.icns` is untouched;
    selection is deferred.
12. **Hosts inventory polish** — one mono family and one 10.5 pt body size for search, names,
    addresses, platform labels, status, counts and toolbar buttons; only the imported-config badge
    is 7.5 pt. The search placeholder is “Filter hosts”. The imported badge uses an `import.svg`
    tray-and-arrow glyph and the label `imported`; the SVG needs an explicit `.text_color(...)`
    because GPUI paints nothing when the text color is `None`. “+ New host” uses the bordered
    toolbar surface with accent text instead of a filled accent background. The editor drawer is a
    compact 372 pt mono panel.
13. **Duplicate-completion repair** — a shared `collapsed_repeated_command` detector rejects
    whole-command repeats in both glued (`sleep 20sleep 20`) and single-space
    (`sleep 20 sleep 20`) shapes. It is applied during history repair/recording and to overlay and
    fallback candidates, so a corrupted row cannot be re-offered. Unit coverage lives in
    `nexus-domain`, `nexus-ergonomics` and `nexus-history`.
14. **Git chip correctness** — the chip is gated on the first prompt (`PaneView::bootstrap_ready`),
    so a directory requested during shell bootstrap cannot flash a false one-file badge. Detached
    HEAD shows the short commit hash instead of the literal `detached`.
15. **SSH correctness** — the Bash probe is POSIX-guarded with `unset NEXUS_WINDOWS &&`, so cmd and
    PowerShell fall back to classic SSH instead of failing. Classic panes show a static grey,
    non-clickable `Classic` badge; the SSH closed state is a bottom-right toast. Ctrl+C is scoped to
    the prompt and marks a running command as `interrupted`. zsh OSC 7 `#` escaping is covered by a
    contract test.
16. **Windows client/server gap** — measured, not fixed: `--daemon` records `daemon_active=false`
    and a relaunch starts a new shell, so `ping` does not continue. The 156G worklog contains the
    fallback evidence, the named-pipe design, stages and acceptance scenario.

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
| `crates/nexus-domain/src/history_repair.rs` | modified | Shared whole-command repeat detector + tests. |
| `crates/nexus-ergonomics/src/{lib,next_command}.rs` | modified | Repeated-draft filtering in overlay/fallback candidates + tests. |
| `crates/nexus-history/src/lib.rs` | modified | Collapse repeated commands on record/hot-cache. |
| `crates/nexus-ui/assets/icons/import.svg` | new | Imported-host badge glyph (needs `.text_color`). |
| `crates/nexus-session/tests/shell_integration_zsh.rs` | modified | OSC 7 `#` contract test and clippy fix. |
| `scripts/cargo-nexus.sh` | modified | Clippy receives the generated config after the subcommand. |
| `scripts/visual_test.py` | modified | `--input-startup-ms`, real git ignore seeding, `--seed-ssh-host-folder`, `--daemon`. |
| `tools/icons/generate_icon_variants.py` | new | OKLCH→SVG/PNG candidate generator. |
| `assets/icons/candidates/` | new | Thirteen candidates + contact sheet; shipping icon untouched. |
| `docs/adr/0056..0063` | new | Implemented decisions only. |
| `docs/working/nexus-terminal-iteration-160-working.md` | new | Layered keymap/Lua architecture. |
| `docs/working/nexus-terminal-iteration-156G-working.md` | new | Windows client/server plan and measured fallback. |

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
| `scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty --lib` | 89 passed |
| `scripts/cargo-nexus.sh test -p nexus-ui --lib` | 278 passed |
| `scripts/cargo-nexus.sh test -p nexus-domain -p nexus-ergonomics -p nexus-history` | 101 / 34 / 19 passed |
| `scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` | passed |
| `scripts/cargo-nexus.sh fmt --all -- --check` | passed |
| `python3 scripts/static-validate.py` | 177532 files, passed |
| `python3 scripts/i18n_catalog.py --check --report` | 65/68 (95.6 %), no dead keys |
| `just icons-check` | 18 artifacts match |
| Visual harness | hosts grid/typography, imported badge, compact editor, notification focus, autocomplete, tab dots, Git chip |

### Windows (native MSVC, real ConPTY)

| Command | Result |
|---|---|
| `windows_powershell_integration` at `ee2fbb5` | 5/5 passed, including one-line ×5 and five-line |
| `.exe` build at `ee2fbb5` via Git Bash | finished in 1 m 51 s, EXIT=0 |
| Full workspace `clippy --all-targets -- -D warnings` at `ce07c2c` | passed |
| `fmt --all -- --check` | passed |
| Five GUI runs at `ee2fbb5` (`echo one`, `echo two`, two-line `Write-Output`, five-row loop, `Get-ChildItem`) | clean separators, no duplicate `PS C:\…>` row |
| Scroll-to-current-block after scrolling up | button rendered at `ee2fbb5`; click jump verified at `113202b` (line 36 → 120) |
| Floating-pane restore across relaunch | card restored with `R` badge (verified at `113202b`) |
| Tab activity dots | blue running, green success-unread, red failure-unread, none on the active tab |
| Hosts screen at `ee2fbb5` | mono 10.5 pt, visible imported badge, bordered “New host”, compact drawer |
| `--daemon` client/server probe | expected fallback: `daemon_active=false`, relaunch starts a new shell (156G) |

### WSL Linux

Same commit (`ee2fbb5`), Ubuntu WSL2, shallow clone on ext4, Rust 1.99.1:

| Command | Result |
|---|---|
| `check -p nexus-session -p nexus-i18n -p nexus-output-store` | passed |
| `test -p nexus-session --lib` | 78 passed, 0 failed |
| `check -p nexus-ui -p nexus-app` | passed (39.4 s) |
| `test -p nexus-ui --lib` | 277 passed (one macOS-only test is not compiled) |

## Not done and limitations

- **Windows client/server** — no named-pipe daemon transport. Windows always falls back to InProc;
  closing the window ends running commands. The measured evidence, architecture, stages and
  acceptance scenario are in `docs/working/nexus-terminal-iteration-156G-working.md`. This is the
  one architectural gap, and it is deliberately outside 159.
- **Localization coverage** — 65/68 ids; the three remaining ids are test fixtures that are
  intentionally untranslated. The audit is clean.
- **Harness-only checks** — the synthetic Ctrl+C on an SSH pane was not conclusively captured; the
  header `Interrupt` action path is verified. Notification click is manual (user-confirmed).
- **Icon selection** — thirteen candidates are deliverables for review, not the shipping icon.
- **Public test hosts** — two public Linux hosts changed host keys and are not trusted; verification
  used a local container and one real host instead.

## Notes for the next iteration

156G is the blocking platform item: implement the Windows named-pipe daemon transport so a command
survives closing the window, then re-run the 156G acceptance scenario on the bench. 160 should start
with the layered keymap (`defaults < TOML < Lua < recorded`), then the Lua loader/sandbox. The 160
worklog already contains the layer order, stage breakdown, test plan and risks. Do not write the Lua
ADR before the loader exists.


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

macOS after that follow-up: fmt, clippy and i18n audits pass; `nexus-ui` had 277 tests and
`nexus-ssh` tests pass; the icon check reported 53 files. On Windows at `ce07c2c`, full workspace
clippy `--all-targets -- -D warnings` passed and the five ConPTY integration tests passed 5/5,
including the one-line matrix that guards the duplicated prompt row. The numbers below supersede
these checkpoint values.

## Final verification round

After the hosts/autocomplete changes were committed at `ee2fbb5`:

- macOS: full workspace clippy `--all-targets -- -D warnings` passed; `cargo fmt --all --
  --check` passed; `static-validate.py` passed over 177532 files; `i18n_catalog.py --check
  --report` reports 65/68 (95.6 %) with no dead keys; `just icons-check` reports 18 artifacts.
  `nexus-domain`, `nexus-ergonomics`, `nexus-history` and `nexus-ui` pass 101/34/19/278 tests.
- Hosts screen: `/tmp/nexus-visual-159g-hostsui3/hosts.png` and `editor.png` show the mono
  10.5 pt inventory, the visible `import.svg` + `imported` badge, the bordered accent-text
  “New host” button and the compact 372 pt drawer.
- Autocomplete: a seeded `sleep 20sleep 20` row is not offered for `sleep 20` or `sleep`; a clean
  `sleep 20` row still suggests ` 20`.
- SSH: macOS → Windows classic SSH shows the banner, `C:\Users\example>` and the static grey `Classic`
  badge; macOS → Linux enhanced shows `false` → red `exit 1` and clean multi-line blocks.
- Windows GUI at `ee2fbb5`: five consecutive runs with `echo one`, `echo two`, a two-line
  `Write-Output`, a five-row loop and `Get-ChildItem` keep clean separators with no duplicate
  prompt row (`/tmp/nexus-win-sep159/montage.png`). The hosts screen shows “Filter hosts”, the
  mono 10.5 pt inventory, the visible `import.svg` + `imported` badge and the bordered
  accent-text “New host”; the editor drawer is compact and mono
  (`/tmp/nexus-win-hosts159/{hosts,editor}.png`). The scroll-to-current-block button is rendered
  when scrolled up; its click jump was verified earlier at `113202b`. Floating-pane restore and
  tab activity dots were also verified earlier and are unaffected by this round.
- WSL Ubuntu at `ee2fbb5`: `check -p nexus-session -p nexus-i18n -p nexus-output-store` passed;
  `test -p nexus-session --lib` 78 passed; `check -p nexus-ui -p nexus-app` passed;
  `test -p nexus-ui --lib` 277 passed.
- Windows client/server: `--daemon` still records the InProc fallback (`daemon_active=false`); a
  relaunch starts a new shell. This is the 156G scope, not a 159 regression.
- macOS package: `scripts/package-macos.sh` built `dist/Nexus Terminal.app` and the archive with
  15 verification checks; the bundle was installed to `/Applications/Nexus Terminal.app`, its
  signature verifies (`codesign --verify --deep --strict`), and it launches.
- SVG tinting: all chrome glyphs, including `import.svg`, are white masks tinted programmatically
  through `.text_color(...)`; no icon paints a hardcoded theme color.
