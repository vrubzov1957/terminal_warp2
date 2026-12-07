# Iteration 37 — input routing, search deduplication, persistent Settings and mini-app form UX

Date: 2026-08-02

## Scope

This iteration is a corrective pass over the iteration-36 candidate. It keeps the terminal/PTTY model, skill security boundary, Git Review domain model and workspace-search worker unchanged. The changes are confined to composer routing, review presentation state, title-bar geometry, Settings navigation and the host-owned mini-app launch form.

## Composer and internal-command routing

Shell executable/path diagnostics now run only for ordinary shell drafts. They are suppressed for:

- bounded internal slash-command drafts such as `/skill`;
- the internal-command picker;
- the installed-skill picker;
- Ctrl+R history queries;
- Workspace Search and Quick Open queries.

Completion and file insertion overlays still retain shell diagnostics because they edit a shell command rather than switching the composer into a different domain mode.

Picker-row mouse acceptance now stops event propagation before changing the selected item. Selecting `/skill` therefore only inserts `/skill ` and opens the package picker; the click cannot fall through into prompt submission.

The composer subscription also recognizes the transient single newline that GPUI/IME fallback paths may insert before `PressEnter`. While a composer-owned overlay is active, that intermediate change no longer refilters or clears the ranked model; the subsequent Enter handler repairs the newline and accepts the preserved selection. This covers Workspace Search, history and slash-command pickers without routing their query to the shell.

The Backspace exit boundary is represented by one shared predicate used by both raw key routing and the GPUI key context. Workspace Search exits when the query is empty or the cursor is at byte offset zero. Slash-command and skill pickers retain their own prefix boundaries.

## Workspace Search and Search Review

The picker and the viewer now use a file-scoped stable identity. Multiple content matches for the same relative path produce one file row while all original `WorkspaceSearchMatch` values are retained separately for preview generation.

Search Review therefore receives:

- one ordered entry per file for navigation;
- the complete match set for hunk construction and exact range highlighting;
- the file-scoped selected ID when returning to the picker.

Changing the selected file in Search Review and returning with Escape restores the same file in the original overlay. The preview keeps horizontal scrolling and now exposes a vertical scrollbar for long match lists.

## Mini-app launch form

The always-visible Additional Arguments field has been removed. The host form now provides an `Add argument` action beside file/folder actions. It opens a temporary input and Add button; successfully parsed values become removable accent tags and the editor is cleared and hidden.

Tagged arguments are bound through the existing manifest-order binder at Run time. No package-owned GPUI controls or new execution authority were introduced.

The bounded path list explicitly consumes wheel propagation after its own scrollbar handler, preventing the terminal timeline from scrolling while the pointer is over the mini-app list.

## Prompt status and private mode

The prompt footer now allocates flexible space to the left hint and a bounded, ellipsized status area on the right. Full mini-app diagnostics remain in the mini-app panel; long failure text cannot displace composer controls.

The private-input surface changed from a warm light gray to a darker neutral blue-gray (`#202A35`).

## Tabs and Settings lifecycle

Settings now has an explicit `settings_tab_open` lifecycle separate from the active screen. Switching to a terminal tab no longer destroys the Settings tab. Settings closes only through its close button or the normal close-tab shortcut while Settings is active.

The Settings tab is part of the same horizontally scrollable tab strip as terminal tabs. The strip width includes Settings and reserves the complete fixed footprint for window controls, fullscreen, mascot, side-panel and profile/settings controls.

Terminal-tab title layout now reserves fixed left/right control zones directly. The previous gradient masks were removed, eliminating the double-layer hover/selection appearance and the pale vertical seam.

The dormant composer/input surface has a bounded click target that activates the persisted tab as a new process through the existing restore path. Archived output remains inspectable without making every pane click a reconnect action.

## Settings search

Settings search now indexes concrete right-pane rows in addition to left navigation labels. Matching sections remain visible in the left list, while the right pane presents accent-highlighted result cards with the setting title, searchable description keywords and owning section.

## Validation

Dependency-free validation:

```bash
python scripts/static-validate.py
python scripts/validate-iteration-33.py
python scripts/validate-iteration-34.py
python scripts/validate-iteration-35.py
python scripts/validate-iteration-36.py
python scripts/validate-iteration-37.py
```

Target-macOS validation remains:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

## Manual acceptance

1. Type `/`, click `/skill`, and confirm `/skill ` remains in the composer and the package picker opens without executing `/`.
2. Type `/skill`, use Ctrl+R, Workspace Search and Quick Open, and confirm no missing-binary diagnostic appears in non-shell modes.
3. Press Enter on a Workspace Search result, navigate files in Search Review, return with Escape and confirm the same unique file remains selected.
4. Search a file with many matches and confirm the right preview scrolls vertically while long lines still scroll horizontally.
5. Open a mini-app GUI, add many files and wheel over the list; only the list should move. Add quoted/freeform arguments, confirm removable tags appear, then Run.
6. Produce a long mini-app failure and confirm the prompt footer remains one bounded line while the panel retains the full message.
7. Open Settings, switch among terminal tabs, then return to Settings. Confirm the tab persists until explicitly closed and fixed title-bar controls remain visible with many tabs.
8. Search Settings for `completion blocks`, `provider endpoint`, `history`, and `font`; confirm matching right-pane items appear highlighted.
9. Open a dormant archived tab and click its input area; confirm a new process is created through the existing restore flow.
10. Enable private input and confirm the composer uses the darker neutral surface.
