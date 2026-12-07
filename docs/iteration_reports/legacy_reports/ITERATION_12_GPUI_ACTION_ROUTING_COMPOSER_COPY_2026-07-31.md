# Iteration 12 — GPUI action routing, composer baseline and transcript copy

**Date:** 2026-07-31  
**Authoritative source:** `archive_v10.zip`, continued through the formatted iteration-11 candidate that matches `current-19.png`  
**Status:** candidate pending native Rust/macOS gates

## Scope

This iteration addresses the runtime and compile feedback from `current-19.png` and `run10_errors.txt`:

- `Tab`, terminal-end `Right`, prompt `Up/Down`, and Ctrl+R `Up/Down` were consumed by the focused `gpui-component` editor before the pane-level raw-key handlers could act;
- the composer text/placeholder baseline did not match the already centered ghost text;
- completed block-range selection was visible, but `Cmd/Ctrl+C` and `Cmd/Ctrl+A` were still owned by the focused child editor;
- the supplied build log contained two unresolved mouse-event inference errors and one GPUI 0.2.2-incompatible flex helper;
- shell syntax colors needed a deterministic dark highlighter palette rather than inheriting the host appearance.

## Implementation decisions

### 1. Route editor actions, not only physical keys

`gpui-component` translates focused input keystrokes into typed actions such as `IndentInline`, `MoveUp`, `MoveDown`, `MoveRight`, `SelectAll`, and `Copy`. The pane now captures those actions at the composer/timeline boundary and only stops propagation when Nexus owns the operation.

This gives one deterministic path for:

- `Tab`: accept the current ghost/picker result, otherwise open completion;
- `Right`: accept a current suggestion only when the caret is at the end, otherwise retain native caret movement;
- `Up/Down`: move through Ctrl+R results when the overlay is open, or through prompt history only at the permitted prompt boundaries;
- `Cmd/Ctrl+A`: select the pane transcript rather than the draft when the block timeline is the active product surface;
- `Cmd/Ctrl+C`: copy the pane-owned chronological transcript when a timeline range is selected.

The existing raw-key capture remains as a platform fallback for Enter/Shift+Enter and key spelling differences, but it is no longer the sole routing mechanism.

### 2. Keep one text owner

`InputState` remains the only owner of the draft. Ghost completion remains a clipped, paint-only layer. Accepted completion text is normalized through the existing suggestion state and never copied from the visual ellipsis or line wrapping.

### 3. Align the composer by intrinsic editor height

The outer field keeps the configured one-to-six-row geometry. The actual editor element now receives only its intrinsic line-content height and is vertically centered inside the field. The prompt marker, typed text, placeholder, caret, and ghost therefore share the same font size and line-height contract without the suggestion affecting layout.

### 4. Use the bundled shell parser and a deterministic dark syntax palette

The composer remains `InputState::code_editor("bash")` with `gpui-component/tree-sitter-languages`. The Bash grammar is used as a conservative parser for syntax shared with Zsh. No shell process, `eval`, or per-keystroke subprocess was introduced.

Nexus renders a dark terminal surface even when macOS is in light appearance. The global editor highlight palette is therefore pinned to the component library's built-in dark `HighlightTheme`, preventing syntax spans from inheriting low-contrast light-editor colors.

### 5. Selection and clipboard ownership

The pane serializes selected blocks in chronological order as command plus plain output. Copy is available through the keyboard and the existing block context menu. The timeline selection survives focus remaining in the composer.

The current block renderer still uses independent `TextView` instances. Native character selection inside one block remains exact. Once a drag crosses into another independent `TextView`, Nexus can preserve a pane-owned whole-block range and copy it, but cannot obtain private per-character endpoints from both child views. Exact character-continuous cross-block endpoints require a unified transcript selection surface or an upstream/forked selection API and are not falsely reported as complete here.

### 6. Dependency/API audit

The repository remains on the stable compatible family:

| Dependency | Candidate | Audit decision |
|---|---:|---|
| `gpui` | `0.2.2` | Keep; current crates.io stable API used by the component stack |
| `gpui-component` | `0.5.1` | Keep; includes typed input actions and Tree-sitter editor support |
| `gpui-terminal` | `0.1.0` | Keep; only published compatible terminal widget release |
| `portable-pty` | `0.9.0` | Keep |
| `alacritty_terminal` | `0.25.1` | Keep while `gpui-terminal 0.1.0` is tied to the 0.25 line; upgrading the direct dependency alone would duplicate incompatible terminal-core versions |

No dependency was added or upgraded merely to obtain methods from a different GPUI revision. The removed `items_stretch()` call was not part of the pinned crates.io GPUI 0.2.2 API.

## Supplied compiler diagnostics addressed

- Mouse-up capture callback now names `MouseUpEvent` explicitly.
- Mouse-down capture callback now names `MouseDownEvent` explicitly.
- Unsupported `Div::items_stretch()` was removed; the existing flex sizing and explicit child geometry provide the required stretch behavior.
- The two history warnings shown in the supplied log referenced a previous source position; the corresponding unused-parameter function is not present in this authoritative candidate.

## Validation performed in the packaging environment

- repository static validation and manifest verification;
- source scan for the three supplied compile-error patterns;
- dependency pin and feature audit;
- Python and shell source syntax checks where interpreters are available;
- archive file-set and forbidden-output checks.

The packaging environment has no Rust toolchain, zsh, macOS, AppKit, or Metal runtime. The following remain mandatory on the target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-features
just run
```

## Manual acceptance matrix

1. Type a prefix with a visible ghost. `Tab` accepts it; `Right` accepts it only at the draft end.
2. With no suggestion, `Right` moves the caret and `Tab` opens completion rather than inserting a tab.
3. At an empty prompt, repeated `Up` walks newest-to-older commands; `Down` walks back and restores the empty draft.
4. In multiline input, arrows remain editor-owned except at the first/last logical line when prompt history browsing is already active.
5. Open Ctrl+R. `Up/Down` change the visible selected row, `Enter` inserts, and `Escape` restores the original draft.
6. Compare typed text, placeholder, caret, and ghost baseline at 100% and Retina scaling; no layer should sit above the others.
7. Type commands containing options, quoted strings, variables, operators, comments, and invalid syntax; the dark Tree-sitter palette must remain readable.
8. Drag within one completed block and copy exact selected characters using native `TextView` behavior.
9. Drag across blocks, or press `Cmd/Ctrl+A`, then `Cmd/Ctrl+C`; clipboard must contain chronological command/output transcripts.
10. Confirm the right-click action “Copy selected blocks” copies the same pane-owned transcript.

## Next architectural step for exact cross-block characters

Do not add more hover/click heuristics to independent `TextView` children. A future implementation should introduce one of two explicit designs:

1. a unified transcript selection model that maps pointer coordinates to global text offsets and paints selection spans itself; or
2. a targeted upstream contribution/fork exposing child `TextView` selection ranges and programmatic selection endpoints.

Until one of these is implemented and tested, the whole-block range after crossing a block boundary remains the honest bounded fallback.
