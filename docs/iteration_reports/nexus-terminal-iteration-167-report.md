# Iteration 167 report: Windows completion parity, focusable completion filter and vertical-tab controls

**Project:** Nexus Terminal · **Date:** 2026-12-12 · **Working document:**
`docs/working/nexus-terminal-iteration-167-working.md` · **ADR:** ADR-0080

## Status

**PARTIAL**

Every requested item is implemented and captured on both platforms, the local gate passes and both
packages build. The status is PARTIAL for one narrow reason: the new Windows caption band is proven
to paint the three buttons above the rail, but the buttons themselves could not be *clicked* in the
harness. GPUI resolves `WindowControlArea` from its own last mouse-move hit test, and neither the
harness's synthetic clicks nor injected `mouse_event` input populate it: a control experiment
clicking the known-good horizontal bar's close button through the same injection also did nothing.
The band reuses that exact helper, so the two layouts share the untested path rather than one
being known-broken; minimize, maximize and the fullscreen hide are still unverified by capture.

## What was done

1. **The completion filter takes real focus — done.** The popup's filter row is a focusable field
   with an accent ring while focused, so the caret is visible and typing filters the list live.
   The row also has a click handler that focuses the input and stops propagation, so a click in its
   padding no longer selects the first candidate underneath. Evidence: `tmp/visual-167-mac-cd5`
   (caret in the field, `D` filtered `cd ` to `dist/`, `docs/`, `dev-docs/`, accent ring visible)
   and the retained `nexus::completion` debug line, which reports `focused=true`.
2. **Windows Tab completion matches macOS — done.** The Windows popup uses the same Fig dictionary
   and filesystem provider as macOS, with relative child names and no POSIX quoting; rows use the
   same directory presentation. Evidence: `tmp/visual-167-win-cd4`, and the side-by-side parity
   captures `tmp/visual-167-mac-cd6` (macOS `cd D`) and `tmp/visual-167-win-cdparity2`
   (Windows `cd D` → `Desktop\`, `Dev\`, `Documents\`).
3. **The big two-line card is gone from every list — done.** `Cmd+T`, the internal commands and
   the skills list used to paint a 42/48 pt card with a title, a hint line, per-row badges and an
   absolute path under each entry. All of them now share the compact geometry: 28 pt rows,
   terminal font, the inset filter field, no header, no footer, no badges. The wide-card
   renderer, its `title`/`footer` text and `overlay_badge_colors` are deleted. Evidence: macOS
   `tmp/visual-167-mac-quickopen2` and Windows `tmp/visual-167-win-quickopen` for the picker;
   `tmp/visual-167-mac-commands4` for `/skill` with the `skills` feature on.
4. **A slash stays inert without the skills runtime — done.** `INTERNAL_COMMANDS` holds only
   `/skill` and is compiled only with the opt-in `skills` feature, so the product build opened an
   empty popup on `/`. `open_internal_commands` and `refresh_internal_commands` return immediately
   when the list is empty. Evidence: `tmp/visual-167-mac-slash-noskills` (typing `/s` leaves the
   draft and paints nothing) versus `tmp/visual-167-mac-commands4` (feature on, one compact row).
5. **The file-browser fallback is gone — done.** When a prefix matched nothing, Tab handed the user
   the grey `Files and directories` browser, whose recursive scan listed
   `20221107_xelis_kt\lru_kt\…\Bin-w32\*.dll`-style nested paths for `cd ne` on Windows. That
   was the whole visible difference from macOS. `CompletionBatch::fallback_to_files`,
   `falls_back_to_files` and the `open_files` call in the completion receiver are deleted; the
   compact list now shows a muted `No matches` row in a reserved row height. Evidence:
   `tmp/visual-167-win-cdlist` (`cd ` + `D` in an empty profile → `No matches`, no browser) and
   `tmp/visual-167-win-cdparity2`.
6. **`cd` stays on the first level — done.** A directories-only slot scans depth 1 for both Tab and
   explicit triggers, and a lone directory is not auto-accepted, so `cd ` lists `AppData\` instead
   of entering it. Accepting a row still inserts only the child name after the typed prefix.
   Evidence: `tmp/visual-167-win-cd4` (the draft stays `cd ` with the first-level list open),
   `tmp/visual-167-mac-cd5`, `cd_completion_stays_shallow_even_for_an_explicit_trigger` and
   `directories_only_tab_keeps_a_lone_directory_on_the_first_level`. Decision: ADR-0080.
7. **One overlay per Tab — done.** A single Tab keystroke can reach both the capture handler and the
   input action. A second open request within 50 ms is ignored instead of replacing the overlay and
   starting a duplicate filesystem scan. Evidence: the 50 ms guard around `completion_open_at`;
   the macOS and Windows runs each log one `completion overlay opened` line per Tab.
8. **Windows window controls return in vertical mode — done.** Vertical tabs replace the top bar,
   which used to remove the native caption buttons. A slim 30 pt caption band now sits above the
   rail and content, built from the same `windows_caption_buttons(zoom)` and `WindowControlArea`
   hit-testing as the horizontal bar. It is Windows-only, hidden in fullscreen, and macOS paints
   nothing extra. Evidence: `tmp/visual-167-win-vert` and `tmp/visual-167-win-close2` (band with
   minimize, maximize and close above the rail). The button clicks are not covered — see Status:
   injected input cannot drive GPUI's `WindowControlArea` hit test, and the horizontal bar fails
   the same control experiment (`tmp/visual-167-win-closehoriz2`).
9. **Vertical right-click opens the tab menu — done.** The vertical row now installs the same
   `on_mouse_down(MouseButton::Right, …)` handler as the horizontal pill, so it opens the shared tab
   menu (new tab, close, close others/right, colour) anchored at the pointer. Tab tooltips are
   suppressed while `tab_menu` is open. Evidence: `tmp/visual-167-win-vert/app-0121.png` and the
   menu captures in `tmp/visual-167-win-color8`.
10. **Vertical custom colour is icon-only — done.** The vertical row's `border_color` no longer reads
   `TabColor::tint()`; the selected/inactive border pair is the same as the horizontal strip and the
   colour tints the leading icon through `tab_icon_color`. Evidence:
   `tmp/visual-167-win-color8/app-0190.png` (blue Ocean icon, no coloured outline) and the
   static-validator rule that forbids `let tint = color.tint();`.
11. **Visual harness — done.** `type:\s` types a space, so `type:cd\s` survives the script's line
   trim and reaches the composer with its trailing separator. The harness log keeps
   `nexus::completion=debug` for the open/focus line.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ergonomics/src/lib.rs` | modified | `CompletionBatch::directories_only`; depth-1 scan for directories-only slots; `fallback_to_files` and `falls_back_to_files` removed; tests `cd_completion_stays_shallow_even_for_an_explicit_trigger` and `directories_only_slots_scan_directories_without_a_second_surface` |
| `crates/nexus-ui/src/pane.rs` | modified | Filter-row focus wrapper and accent ring, click-to-focus, 50 ms duplicate-open guard, `single_tab_match_is_acceptable` and its test, `No matches` placeholder with a reserved row, removal of the `open_files` fallback, one compact geometry for every list (wide card, title, footer and badge palette deleted), inert slash without the `skills` feature, retained open/focus debug line |
| `crates/nexus-ui/src/workspace.rs` | modified | `windows_vertical_caption_band`, vertical right-click handler, removal of the vertical border tint, tooltip suppression while the tab menu is open |
| `crates/nexus-app/src/main.rs` | modified | Visual-harness `type:\s` space escape |
| `scripts/visual_test.py` | modified | Keeps the `nexus::completion` debug target in the harness log |
| `scripts/static-validate.py` | modified | Iteration-151 contract requires `windows_vertical_caption_band` and forbids the old vertical border tint |
| `CHANGELOG.md` | modified | Iteration 167 entry |
| `docs/adr/0080-directories-only-completion-first-level.md` | new | First-level rule for directories-only completion |
| `docs/working/nexus-terminal-iteration-167-working.md` | new | Working document and verification log |
| `docs/iteration_reports/nexus-terminal-iteration-167-report.md` | new | This report |

## Key decisions

- **There is exactly one completion surface.** Deleting the fallback is cheaper than teaching the
  file browser to be shallow and directories-only: two surfaces with two scan policies is how the
  Windows list drifted from macOS in the first place.
- **`directories_only` is data on the batch, not a second provider.** The UI needs to know whether
  a lone row may be accepted; deriving it from the command string in the view would duplicate the
  policy table. The provider already resolved the policy, so it ships one boolean.
- **The single-match rule is a pure helper.** `single_tab_match_is_acceptable` takes the five
  independent predicates and is unit-tested as a matrix, instead of an inline condition that only a
  screenshot can catch.
- **The caption band reuses the horizontal buttons.** `windows_vertical_caption_band` wraps
  `windows_caption_buttons(zoom)` in a 30 pt drag row, so hit-testing, glyphs and close semantics
  cannot drift between the two layouts.
- **Custom colour stays icon-only.** The vertical row is the last surface that painted the colour on
  a border; removing the branch keeps one rule for both strips, and the static validator now fails
  if it comes back.
- **Completion depth is a property of the argument policy.** ADR-0080:
  `docs/adr/0080-directories-only-completion-first-level.md`.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `cargo test -p nexus-ui --lib --features lua-config` | passed | 310 tests, 0 failures; includes the single-match acceptance matrix |
| `cargo test -p nexus-ergonomics` | passed | 47 tests, 0 failures; includes the shallow `cd` scan |
| `cargo clippy -p nexus-ui --lib --features lua-config -- -D warnings` | passed | after the `fn_params_excessive_bools` reason and the `AppKit` doc link |
| `python3 scripts/static-validate.py` | passed | 208996 files; workspace manifest `c1878e754050` |
| `scripts/check.sh` | passed | `tmp/check-167.log` |
| `./scripts/package-macos.sh` | passed | `tmp/package-167-macos.log` |
| `just package-windows` on `windows-bench` | passed | `tmp/package-167-windows.log` |
| macOS visual `tmp/visual-167-mac-cd5` | passed | `cd ` + Tab opens the list with the caret in the filter; typing `D` filters live; no auto-descend |
| Windows visual `tmp/visual-167-win-cd4` | passed | First-level `AppData\` list, draft stays `cd `, relative names without quotes |
| Windows visual `tmp/visual-167-win-cdlist` | passed | `cd ` + `D` in an empty profile keeps the compact list and shows `No matches`; no file browser |
| Windows visual `tmp/visual-167-win-cdparity2` | passed | `cd D` → `Desktop\`, `Dev\`, `Documents\` in the same compact design as the macOS capture |
| macOS visual `tmp/visual-167-mac-cd6` | passed | Reference capture for the same command: `dev-docs/`, `dist/`, `docs/` |
| macOS visual `tmp/visual-167-mac-quickopen2` | passed | `Cmd+T` renders the compact one-line list instead of the two-line card |
| Windows visual `tmp/visual-167-win-quickopen` | passed | `Ctrl+T` renders the same compact list |
| macOS visual `tmp/visual-167-mac-commands4` | passed | `/` with the `skills` feature renders one compact `/skill` row |
| macOS visual `tmp/visual-167-mac-slash-noskills` | passed | `/s` without the feature paints nothing and keeps the draft |
| Windows visual `tmp/visual-167-win-vert` | passed | Caption band with minimize/maximize/close above the rail; right-click opens the tab menu |
| Windows visual `tmp/visual-167-win-close2` | passed (paint only) | Band drawn above the rail; the injected click on close does not reach GPUI's `WindowControlArea` hit test |
| Windows control experiment `tmp/visual-167-win-closehoriz2` | no-op | The same injected click on the horizontal bar's close button also does nothing, so the method cannot verify native caption buttons |
| Windows visual `tmp/visual-167-win-rowclick` | passed | An injected click on a vertical row selects that tab, so the injection path itself reaches the app |
| Windows visual `tmp/visual-167-win-color8` | passed | Ocean tints the vertical icon, no coloured outline |
| `git push -u origin iteration-167` then `git merge --ff-only iteration-167` | passed | The branch was pushed from macOS, pulled on the Windows checkout and fast-forwarded into `main` |

## Commands

```sh
cargo fmt --all
cargo clippy -p nexus-ui --lib --features lua-config -- -D warnings
cargo test -p nexus-ui --lib --features lua-config
cargo test -p nexus-ergonomics
python3 scripts/static-validate.py
./scripts/check.sh
./scripts/package-macos.sh
# Windows builder (windows-bench), Git Bash
./scripts/package-windows.sh
# visual harness, macOS and Windows
python3 scripts/visual_test.py --binary target/debug/nexus-terminal --out tmp/visual-167-mac-cd5 \
  --wait 9 --input-startup-ms 5000 --input-delay-ms 900 --input 'type:cd\s' --input key:tab \
  --input 'type:D' --quit-after-ms 13000
```

## Not done and limitations

- **Native caption button clicks are unverified.** GPUI resolves `WindowControlArea` from its own
  last mouse-move hit test (`window.mouse_hit_test.ids`). Neither the harness's synthetic clicks nor
  an injected `mouse_event` populates it, so clicking the band's close button does nothing in the
  harness. The control experiment on the horizontal bar
  (`tmp/visual-167-win-closehoriz2`) fails the same way, so this is a harness limit, not evidence
  that the band is broken. Minimize and maximize were therefore not exercised either.
- **The fullscreen hide path is not captured.** The band is gated on `!window.is_fullscreen()`, but
  no capture toggles fullscreen on Windows.
- **Minimize/maximize glyph hover states are not captured** for the same reason as the clicks.
- The Windows checkout still holds a `git stash` entry with the stale `scp` copies from before the
  branch sync; it is superseded and can be dropped.

## Notes for the next iteration

- Use `git fetch` + `git switch` on the Windows builder instead of `scp` for sources. The stale
  copies were what made the two trees look like they had drifted.
- If native window controls must be verified by capture, the harness needs a mode that sends a real
  `WM_NCHITTEST`-aware click (or a `WindowControlArea` override that lets a synthetic click report
  the area). The current `click:` input bypasses GPUI's platform hit test by design.
- `CompletionBatch::directories_only` is now part of the completion contract; any new provider must
  set it or `cd` will regress to auto-descend.
- The `nexus::completion` debug target stays in the harness log; keep it if a future completion
  regression needs the same focus/trigger evidence.
