# Iteration 94 — semantic composer runtime repair and DEBUG trace

**Date:** 2026-08-11  
**Scope:** Native composer semantic foreground only.  
**Pinned UI line:** GPUI `0.2.2`, `gpui-component 0.5.1`.

## Problem confirmed by iteration 93

The semantic model can already classify `github-backup` as `KnownAlias → CommandExact`, but the live renderer can still paint the composer in the neutral foreground. The immediate cause is the pinned `InputState` lifecycle: `set_highlighter()` replaces the language and clears its live syntax highlighter but does not arm `_pending_update`. If Nexus calls it after the ordinary text-change highlighter update, the following render can see no syntax highlighter and use `editor.foreground` for the whole draft.

## Runtime repair in iteration 94

`PaneView` now keeps two renderer states:

- **desired semantic tokens** — the latest generation-bound projection of command/subcommand/path semantics;
- **applied semantic tokens** — the semantic query known to be armed in the live `InputState`.

When the two differ, Nexus does **not** clear the current highlighter unless it can also arm a rebuild safely. Application is allowed only when:

- the composer is focused;
- the selection is collapsed;
- IME is inactive;
- the current `InputState` text exactly matches the source text used for the semantic snapshot.

The repair then uses the public pinned API in this order:

1. register the semantic-only Bash Tree-sitter query;
2. call `set_value` with the **identical** draft, which `gpui-component 0.5.1` performs with history ignored and which sets `_pending_update` for code-editor mode;
3. call `set_highlighter` for the semantic language while preserving that pending flag;
4. restore the exact cursor position.

The resulting same-text `InputEvent::Change` is tagged with the expected text and consumed at the very start of the composer subscription. Therefore the compatibility rebuild does not invalidate Cactus, increment the editor generation, restart completion/path validation, change history navigation or schedule AI work. If the event text differs, the guard is discarded and the event is processed as a real user edit.

If application is unsafe because of blur, selection or IME, Nexus leaves the currently applied highlighter intact and retries the desired generation on a later semantic refresh. A focus return schedules that retry on the next GPUI frame to avoid focus recursion from cursor restoration.

## Semantic color contract retained

The classifier from iterations 91–92 remains unchanged:

| Semantic role | Tree-sitter capture | Nexus color |
|---|---|---|
| exact executable/builtin/alias/function | `variable.special` | `#5ee561` |
| known command prefix | `variable.special` | `#5ee561` |
| definitive local missing command | `constant.special` | `#f05f68` |
| known static subcommand | `function` | `#17e1dc` |
| positively validated existing path | `string.special` | `#7bad9b` |
| plain/unknown/dynamic/unresolved text | no semantic capture | `editor.foreground #d7dde4` |

Stock Bash syntax remains excluded from composer foreground authority. Command captures remain scoped to Bash `command_name`, so `echo echo` cannot color the ordinary argument merely because its literal equals the command.

## DEBUG observability

Enable the dedicated trace on the target Mac:

```bash
RUST_LOG='nexus::composer_semantics=debug,nexus_ui=info' cargo run -p nexus-app
```

The target is deliberately separate from general `nexus_ui` noise. It logs:

1. input snapshot — generation, byte length, cursor, selection, IME/paste state and a bounded text preview;
2. command classification — byte range, `CommandValidityState`, detail and token;
3. semantic foreground classification — byte range, `InputSemanticKind`, capture and token;
4. path classification — byte range and validation state;
5. renderer desired/applied token snapshots — semantic kind and capture;
6. semantic query registration — language, token count and query byte size;
7. renderer decisions — stale-source skip, focus/selection/IME defer, actual same-value rebuild, synthetic Change consumption;
8. application palette — all five foreground values installed into `HighlightTheme`.

Drafts that look password/token/API-key-like are logged only as `<redacted:N bytes>` and range placeholders; their text is not emitted by this trace.

### Expected `github-backup` chain

A healthy run should contain the semantic equivalent of:

```text
composer input snapshot ...
command classification ... state=KnownAlias token=github-backup
semantic foreground classification ... kind=CommandExact capture=variable.special
semantic renderer token ... kind=CommandExact capture=variable.special
registered semantic-only Tree-sitter highlight query ...
semantic highlighter applied and synchronously armed for rebuild ...
consumed synthetic same-text InputEvent::Change ...
```

If the first two lines are wrong, the problem is classification/catalog. If classification is correct but the renderer token is missing, the semantic snapshot/range merge is wrong. If the token/capture is correct but query registration or rebuild is absent, the problem is the renderer lifecycle. If all are present but the screen color is wrong, inspect theme/capture resolution or GPUI paint behavior.

## Acceptance matrix

Live target-Mac testing should cover at minimum:

- `github-backup` after shell catalog arrival → green and remains green;
- unique prefix of a known command → green; exact transition stays green;
- definitive nonexistent command/prefix → red;
- `uv run --modes` → `uv` green, `run` turquoise, `--modes` neutral;
- `echo echo` → only first `echo` receives command color;
- existing path argument → pale green after positive async validation;
- missing ordinary path argument → neutral;
- direct executable path command → green; direct missing command path → red;
- pipelines / wrappers / multiline draft;
- Unicode paths;
- rapid typing and backspace through prefix/exact/missing states;
- shell catalog refresh while draft is unchanged;
- selection present while path/catalog result arrives;
- IME composition while semantic result arrives;
- blur/focus with a pending semantic generation;
- undo/redo after many semantic repaints — no no-op undo steps;
- ghost suggestion, completion and Cactus behavior unchanged.

## Remaining architectural debt

The iteration-94 repair is a compatibility bridge for the pinned dependency, not the desired final transport. The preferred cleanup remains a compile-verified presentation-only arbitrary UTF-8 byte-range foreground API in the exact `gpui-component` line. That future change should remove dynamic literal query registration without changing `SemanticDecorationSnapshot`, command/path services or `InputState` ownership.
