# Iteration 7 — window, composer, history, context-menu and Git corrections

**Date:** 2026-07-30
**Baseline:** `nexus-terminal-iteration-6-result.zip`
**Visual evidence:** `current-12.png`, `current-13.png`
**Primary target:** macOS, Rust/GPUI

## 1. Scope

This pass addresses the regressions visible on a smaller display and the remaining state-machine defects around the native prompt:

- smaller default window and an explicit fullscreen escape control;
- one coherent auto-growing composer surface instead of independently positioned text, background and ghost elements;
- deterministic Enter/Shift+Enter/Tab/Right/Up/Down routing;
- Ctrl+R using the main composer as its query buffer;
- shell-history participation in ordinary prompt navigation;
- Git detection before the first trustworthy OSC 7 update;
- pointer-anchored, viewport-constrained block context menus;
- native selection of completed command/output text;
- correction of the temporary `ZDOTDIR` bootstrap that could suppress the user's zsh startup files.

The pass deliberately does not replace `gpui-component`, fork its input widget or introduce a shell/man invocation on each keystroke.

## 2. Window behavior

The default centered window is now `960×600` with a `640×420` minimum. The window remains movable, resizable and minimizable, and macOS owns the real traffic lights through the transparent native titlebar.

Native macOS fullscreen normally hides the titlebar. A compact in-app exit control is therefore rendered only while `Window::is_fullscreen()` is true and calls `Window::toggle_fullscreen()`. This does not simulate close/minimize/zoom buttons and does not replace AppKit window controls.

Runtime acceptance still requires macOS because Linux static validation cannot prove AppKit hit-testing, edge resizing or fullscreen-titlebar behavior.

## 3. Native composer ownership

The composer now uses `InputState::auto_grow(1, 6)` with soft wrapping. This was selected instead of the code-editor mode because the pinned `gpui-component 0.5.1` code editor reserves additional internal scrolling space, which produced the detached border/text geometry visible in `current-12` and `current-13`.

The prompt glyph, input, muted suggestion and footer are children of one bounded surface. The input owns draft text, selection, IME and scrolling. The surrounding pane only computes the bounded composer/overlay geometry.

Behavior:

- `Enter` dispatches the Nexus `SubmitPrompt` action;
- `Shift+Enter` remains the input widget's secondary-enter/newline action;
- the field grows from one through six visual rows;
- after the cap, the input widget scrolls its own viewport;
- multiline drafts keep Up/Down for cursor movement;
- single-line drafts route Up/Down to command history.

## 4. Suggestion and completion state machine

`Tab` resolution is now explicit:

1. accept the selected open picker item;
2. otherwise accept an applicable ghost suggestion;
3. otherwise open typed completion.

`Right` accepts the full suggestion only when the caret is at the end of the draft; otherwise it dispatches the normal input cursor movement. `Alt+Right` accepts the next suggestion word or falls back to native word movement.

The visible ghost uses the input component's suffix slot to share the same vertical alignment and clipping surface as the draft. The pinned dependency exposes its internal caret-anchored inline-completion state only privately, so exact syntax-decorated caret projection is not claimed. Achieving that requires a reviewed dependency upgrade or a small maintained fork rather than another independent absolute-position overlay.

The executable command catalog remains asynchronous and cache-backed. It is derived from PATH, shell catalog data and static completion specifications; no `man`, shell or filesystem process is spawned per keypress.

## 5. Ctrl+R and ordinary history navigation

History search now keeps focus in the main composer. It does not render or focus a second query field.

Opening Ctrl+R snapshots the original draft and immediately uses the current draft as the search query. Subsequent composer changes refresh the history provider. The following actions restore the original draft and close the overlay:

- second `Ctrl+R`;
- `Escape`;
- `Ctrl+C`;
- `Ctrl+Z`.

Accepting a row inserts without execution. Picker Up/Down continues to use cyclic selection and the picker visible window keeps the selected row materialized.

Ordinary prompt Up/Down uses a bounded, deduplicated sequence composed of:

1. current pane blocks;
2. prefetched `.zsh_history`/Bash history;
3. the in-memory Nexus history hot cache.

No SQLite or shell process I/O occurs in the key event. Down from the newest recalled item restores the draft that existed before navigation.

Historical multiline events are preserved in persistence but normalized to a safe single-line editor draft when recalled. Continuation backslashes and physical line breaks are not allowed to accidentally create a malformed visual draft.

## 6. Git and startup CWD

Git queries now use an effective CWD:

1. trusted session CWD when present;
2. the session command CWD;
3. configured initial CWD;
4. `NEXUS_INITIAL_CWD`;
5. process CWD;
6. `/` only as the final fail-safe.

This means Git context can be requested before the first OSC 7 marker instead of being cleared as “not a repository”. A source ZIP itself has no `.git` directory; branch and dirty counters can only appear when Nexus runs from or changes into a real Git working tree.

## 7. zsh bootstrap correction

The previous per-session zsh wrapper started the process with `ZDOTDIR` pointing to a temporary Nexus directory and then derived the “original” directory from that already-overridden value. As a result, later zsh startup files such as `.zprofile` and `.zshrc` could continue resolving inside the temporary directory. This could suppress aliases, plugins, history configuration and prompt setup.

The wrapper now:

1. stores the real user startup directory;
2. restores it before sourcing the user's `.zshenv`;
3. captures a user-updated `ZDOTDIR`, if any;
4. sources the Nexus integration;
5. leaves the final user `ZDOTDIR` active for `.zprofile`/`.zshrc`.

A regression test checks the generated wrapper ordering.

## 8. Block interaction and menus

Completed block content uses a selectable `TextView`, so drag selection and `Cmd+C` target terminal command/output text rather than block chrome. Secondary-button input is intercepted before selection begins.

Both right-click and the three-dot action open the same pane-level menu. The pointer coordinate is converted to pane coordinates, then clamped against the live viewport. The menu opens on the right when space exists and otherwise on the left; vertical placement is bounded so the complete scrollable menu remains reachable on small displays.

The menu closes on:

- Escape;
- any selected menu action;
- any mouse-down outside the menu;
- focusing another block.

The menu is rendered above a dismissal layer and outside the block layout, so it cannot move the block or appear beneath the composer.

## 9. Path intelligence limitation

Safe path tokenization and asynchronous path validation remain active, and their state is reflected in composer context chips. Exact blue underline decoration is not enabled in AutoGrow mode because `gpui-component 0.5.1` exposes diagnostics for code-editor/highlighter mode, while the AutoGrow path does not paint those diagnostics. Reintroducing the code editor would restore the geometry defect fixed by this iteration.

The correct next step is either:

- upgrade after upstream AutoGrow highlighting support is available and regression-tested; or
- vendor a narrowly maintained input patch with tests for IME, selection, wrapping and six-row growth.

## 10. Verification boundary

Dependency-free validation covers repository structure, TOML/plist parsing, shell/Python syntax, lexical Rust checks, generated assets, manifest and archive integrity.

The following remain mandatory on the target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just dev
```

Manual checks must include resize from every edge/corner, native traffic lights, enter/exit fullscreen, one-to-six-row composer growth, IME, Ctrl+R restoration and cyclic visibility, prompt Up/Down, Tab/Right suggestion acceptance, a real Git repository, block selection and context-menu placement at every viewport edge.
