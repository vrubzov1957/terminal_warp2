# Nexus Terminal — Iteration 37 report

**Date:** 2026-08-02  
**Project:** `nexus-terminal`  
**Iteration:** 37  
**Status:** **PARTIAL**

The requested implementation is present in the candidate repository and all dependency-free repository/iteration contracts pass. The status is PARTIAL because the execution environment does not contain `cargo`, `rustc`, `rustfmt` or `clippy`, and therefore native Rust compilation, linting, tests and macOS GPUI interaction could not be verified here.

## Input roles and precedence

- `archive_v36(1).zip` — **main archive and source of truth** for iteration 37.
- `ITERATION_36_INTERNAL_COMMANDS_GIT_SPLIT_SEARCH_REVIEW_2026-08-02(1).md` — authoritative description of the immediately preceding candidate and its acceptance contract.
- `ITERATION_35_SKILL_LAUNCHER_GUI_BLOCK_ANCHORING_2026-08-02(1).md` — supplementary launcher/mini-app UI context.
- `ITERATION_34_SKILL_PACKAGE_MANAGER_FOUNDATION_2026-08-02(1).md` — supplementary package-manager context.
- `ITERATION_33_GENERIC_LUAU_PERMISSION_RUNTIME_2026-08-02(1).md` — authoritative security/runtime context retained without widening permissions.
- `ITERATION_32_TRUSTED_LUAU_SKILLS_2026-08-01(1).md` — historical context explicitly superseded by iteration 33 where they conflict.
- `ch_roadmap_1-11(1).md` — product/architecture orientation; not used to override the iteration task or source archive.

No alternative code archive was merged into the project.

## What was done

### Internal commands and composer routing

- Shell executable/path diagnostics are now restricted to ordinary shell input.
- Internal slash-command drafts, the `/` command picker, `/skill` picker, Ctrl+R history and Workspace Search/Quick Open queries bypass shell binary validation.
- Picker-row mouse acceptance stops propagation before changing and accepting selection, preventing `/skill` selection from falling through into prompt submission.
- Added protection for GPUI/IME fallback paths where InputState inserts a transient newline before `PressEnter`: active overlay ranking and selection are preserved until Enter acceptance.
- Backspace exit boundaries for nested composer modes are evaluated by one shared predicate used by both raw key routing and GPUI key-context routing.

### Workspace Search and Search Review

- Workspace Search picker identity is now file-scoped, so multiple matches in one file produce one navigation row.
- All original match records are retained separately and passed to Search Review for hunk construction and exact match highlighting.
- Returning from Search Review restores the selected file in the original picker model.
- Long Search Review content now has vertical scrollbar behavior while retaining no-wrap horizontal scrolling.
- Enter acceptance uses the preserved ranked model instead of allowing a transient newline refresh to clear the result list.

### Mini-app host form

- Removed the always-visible Additional Arguments field.
- Added an `Add argument` action, temporary argument editor, submit action and removable argument tags.
- Tagged values are passed through the existing manifest-order argument binder; no package-owned GPUI controls or new execution authority were introduced.
- Overflowing mini-app path lists consume wheel propagation after their own scrolling path so terminal blocks are not scrolled through the list.

### Prompt status, private mode and archived sessions

- Prompt footer hints and status text have independent bounded regions with no-wrap ellipsis.
- Full mini-app errors remain in the mini-app panel; compact prompt status cannot displace other composer controls.
- Private input background changed to dark neutral blue-gray `#202A35`.
- A bounded click target over the archived composer/input area invokes the existing persisted-tab activation path and creates a new process; archived output outside that target remains inspectable.

### Tabs and Settings

- Settings now has an explicit persistent tab lifecycle separate from the currently rendered screen.
- Switching to a terminal tab no longer closes Settings; it closes only through its close control or the normal close-tab action while Settings is active.
- Settings participates in the shared horizontally scrollable tab strip and its width is included in the tab budget.
- Fixed title-bar controls, mascot and settings/profile controls remain outside the scrollable tab budget even at narrow widths.
- Terminal tab labels reserve explicit left/right control zones; gradient masks were removed to eliminate the double-layer hover/selection seam.
- Settings search now indexes concrete right-pane settings as well as section names/descriptions and renders matching entries as accent-highlighted result cards.

### Validation and documentation

- Added an iteration-37 dependency-free contract validator.
- Added iteration-37 architecture/acceptance documentation.
- Updated the mini-app quickstart, changelog and repository SHA-256 manifest.
- Restored the established idle mascot frame budget required by the repository static contract.

## Changed and new files

| Path | Change and reason |
|---|---|
| `crates/nexus-ui/src/pane.rs` | Composer diagnostic routing, Enter fallback preservation, shared Backspace boundary, search deduplication/full-match state, Search Review vertical scrolling, mini-app argument tags and contained wheel handling, bounded footer status, regression tests. |
| `crates/nexus-ui/src/workspace.rs` | Persistent Settings lifecycle, tab-strip geometry and title control reservation, removal of layered gradients, right-pane settings search index/results, bounded archived-input activation target, regression test. |
| `crates/nexus-ui/src/theme.rs` | Dark neutral private-input surface token. |
| `assets/mascot/nexus-mascot.toml` | Restored idle `frame_hold = 8` to satisfy the established animation/static-validation budget. |
| `docs/ITERATION_37_INPUT_ROUTING_SEARCH_SETTINGS_MINIAPP_UX_2026-08-02.md` | New iteration design, invariants, validation commands and manual acceptance procedure. |
| `docs/SKILLS_MINI_APPS_QUICKSTART.md` | Documented contained path scrolling and Add argument/tag workflow. |
| `scripts/validate-iteration-37.py` | New dependency-free source contract for iteration-37 behaviors. |
| `CHANGELOG.md` | Added release notes for iteration 37. |
| `MANIFEST.sha256` | Regenerated complete source manifest including changed/new files. |

## Architectural decisions important for future iterations

1. **Validation follows composer domain.** Shell diagnostics may run only when the draft will be sent to the shell. Internal commands, search and history keep separate parsing/validation paths.
2. **Enter fallback may not mutate overlay state.** GPUI/IME transient edit events are presentation artifacts; ranked picker ownership remains with the application until acceptance.
3. **Search navigation identity and preview evidence are separate.** Navigation is unique by file; preview generation retains every match record. Do not collapse evidence to the first result.
4. **Settings tab existence is not the same as active screen.** Future app-owned tabs should use the same explicit lifecycle model rather than temporary screen switches.
5. **Fixed title controls never participate in tab overflow.** Only session/settings tabs scroll; window controls, mascot and global controls have reserved geometry.
6. **Mini-app UI remains host-owned and schema-driven.** Argument tags are host state passed through the existing binder; packages gain no direct GPUI or ambient process/filesystem access.
7. **Archived context remains read-only until a bounded activation gesture.** Reconnection creates a new session through the existing restore path and does not pretend to revive the previous process.

## Checks

| Command | Result | Details |
|---|---|---|
| `python scripts/static-validate.py` | **passed** | `Static validation passed: 265 files; workspace manifest 71d84d77ca9f` |
| `python scripts/validate-iteration-33.py` | **passed** | Generic Luau runtime/security contracts retained. |
| `python scripts/validate-iteration-34.py` | **passed** | Package-manager foundation contracts retained. |
| `python scripts/validate-iteration-35.py` | **passed** | Skill launcher/host GUI/block anchoring contracts retained. |
| `python scripts/validate-iteration-36.py` | **passed** | Internal commands, split Git Review and Search Review contracts retained. |
| `python scripts/validate-iteration-37.py` | **passed** | New routing/search/settings/mini-app UX contracts present. |
| Repository delimiter/source sanity scan (inside `static-validate.py`) | **passed** | Modified Rust sources have balanced delimiters and no unfinished implementation macros. |
| `MANIFEST.sha256` full-file verification | **passed** | All 264 manifest entries exist and match their SHA-256 digest. |
| `cargo fmt --all -- --check` | **failed** | `bash: line 1: cargo: command not found` (exit 127). |
| `cargo check --workspace --all-targets --all-features` | **failed** | `bash: line 1: cargo: command not found` (exit 127). |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **failed** | `bash: line 1: cargo: command not found` (exit 127). |
| `cargo test --workspace --all-features` | **failed** | `bash: line 1: cargo: command not found` (exit 127). |
| `cargo run -p nexus-app` | **failed** | `bash: line 1: cargo: command not found` (exit 127); macOS/GPUI runtime also requires the target development machine. |
| Manual macOS acceptance | **not run** | This environment is not the target macOS desktop and cannot exercise AppKit/GPUI input, scrolling and title-bar behavior. |

## How to build and run

On the target macOS development machine:

```bash
cd /path/to/nexus-terminal
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Dependency-free checks:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-33.py
python3 scripts/validate-iteration-34.py
python3 scripts/validate-iteration-35.py
python3 scripts/validate-iteration-36.py
python3 scripts/validate-iteration-37.py
```

Release build after the checks pass:

```bash
cargo build -p nexus-app --release
```

## Manual verification

1. In an empty prompt type `/`, select `/skill` by mouse and Enter, and confirm `/skill ` remains in the composer and the installed-package picker opens without shell execution.
2. Type `/skill`, use Ctrl+R, Cmd+Shift+F and Cmd+P, and confirm shell missing-binary decoration does not appear in these nested modes.
3. In Workspace Search press Enter on a non-first result and confirm Search Review opens rather than restarting/clearing the search.
4. Confirm duplicate content matches appear as one file row while the preview contains all match hunks and exact highlights.
5. Move to another file in Search Review, press Escape and confirm the same file remains selected in the restored picker.
6. Open a result with many matches; verify vertical preview scrolling and horizontal long-line scrolling independently.
7. Open a mini-app GUI, add enough files to overflow, place the pointer over the file list and scroll; verify only that list moves. Add quoted/freeform arguments, remove tags and run.
8. Produce a long mini-app failure; verify the full message remains in the panel and the bottom-right prompt status stays one bounded line.
9. Open Settings, switch through terminal tabs and return to Settings; verify the Settings tab remains until explicitly closed. Repeat with enough tabs to overflow and confirm fixed title controls and mascot remain visible.
10. Search Settings for `completion blocks`, `provider endpoint`, `history` and `font`; verify concrete matching rows are accent-highlighted.
11. Open a dormant archived tab, click its composer/input area and verify a new process is created; click archived output away from the composer and verify it remains inspectable.
12. Enable private mode and verify the composer background is dark neutral rather than warm/yellow-gray.

## Known limitations

- Native Rust formatting, compilation, Clippy and tests remain unverified until run with Rust 1.97.1 on the target machine.
- GPUI event ordering, wheel capture, native file picking and title-bar geometry require manual macOS acceptance; source/static checks cannot prove those interactions.
- The archived composer activation hit target is intentionally bounded to the bottom 120 px. Extremely tall restored multiline drafts should be included in manual edge-case testing.
- Settings search presents highlighted result cards and selects the owning section; the query remains visible until the user clears it to edit the section in its normal layout.
- No new dependencies were added and no terminal/PTTY, SSH transport, Git domain model or Luau permission boundary was redesigned.

## Important for the next iteration

- Start from `/workspace/projects/nexus-terminal/current` only after confirming the result archive matches this report.
- Run the complete Rust/macOS validation suite first. Treat any formatter, compile, Clippy or GPUI API failure as an iteration-37 regression and fix it before adding new scope.
- Pay particular attention to the GPUI InputState fallback Enter path, the scrollbar wrapper plus wheel propagation order, narrow-window tab geometry, and dormant multiline composer hit testing.
- Preserve the file-scoped search identity plus full-match evidence split; do not reintroduce per-match duplicate rows in either picker or Search Review.
