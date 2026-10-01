# Nexus Terminal — working doc for iteration 134 (working, not a report)

Doc status: **current as of post-recon, pre-implementation.**
Update as work progresses, so it survives context compression.

---

## 1. Task (input, verbatim in meaning)

Four items from the client's message:

1. **Copying from the right-click context menu does not copy the contents of the current block** — it should copy normally.
2. **Drag selection doesn't scroll**: if you drag the mouse (without releasing) toward the top/bottom edge — it should smoothly auto-scroll and continue selecting.
3. **Tab**: when `./` or some directory has been typed and the caret is at the end — a suggestion popup should appear listing files/folders of the current directory. In general, work out the suggestion-selection algorithm like in Warp and partially oh-my-zsh; **oh-my-zsh is preferred** (there everything is text in the terminal; we have the ability to show popups). Investigate sources: `/Users/user/Dev/warp` (available), `~/.oh-my-zsh` (installed on the machine, zsh 5.9).
4. **cmd/ctrl+c in input mode** (when keystrokes are not forwarded to the command): if something is selected with the mouse — clear the selection; if nothing is selected — clear the input field. Currently it "sort of works, but unstable and not fully thought through (clearing selection, etc.)".

Process: recon first → **this doc** → implementation → report at `docs/iteration_reports/nexus-terminal-iteration-134-report.md` → zip `<project-id>-iteration-134-result.zip` (excluding target/build/dist/node_modules/caches/secrets/agent logs).

## 2. Context and baseline

- Project: `nexus-terminal` (`.llm/project.json`), Rust + GPUI 0.2.2 + gpui-component 0.5.1, a Warp analog.
- Working tree: `/Users/user/Dev/terminal_warp2` (main branch), HEAD at recon time — `bea3638 fix(ui): stabilize timeline scroll position and selection hit-testing` (a fresh commit touching selection/hit-testing — keep in mind it may have introduced a regression in selection paths).
- Iteration 133 reported (`docs/iteration_reports/nexus-terminal-iteration-133-report.md`); next report is **134**.
- Directory `docs/working/` was created by this iteration (didn't exist before).
- Native checks: `bash scripts/cargo-nexus.sh check/test/clippy ...`; bootstrap `bash scripts/prepare-gpui-component-semantic-patch.sh` (third-party already materialized in `target/nexus-third-party/gpui-component-0.5.1`, patched by `scripts/patch-gpui-component-semantic-input.py`).
- User config: `~/Library/Application Support/dev.nexus.NexusTerminal/config.toml` — **ergonomics.enabled=true, completion.enabled=true, intent_tip.enabled=true, intent_tip.accept_key="Tab", debounce_ms=180, min_confidence=0.72**. This is important for the item-3 hypothesis.

## 3. Map of the territory (actual code locations)

All paths below are `crates/nexus-ui/src/pane.rs` unless stated otherwise.

### Item 1 — block context menu and Copy
- Menu opening: `capture_any_mouse_down` in block render ≈ L15030–15050: `MouseButton::Right` → `prepare_block_context_selection(id)` + `open_block_menu = Some(BlockMenuState{..})`.
- Menu render: `render_block_menu_overlay` ≈ L15585+. **"Copy"** item ≈ **L15697** → `this.copy_block_actions(id, false, cx)`; "Copy commands" → `copy_block_actions(id, true, cx)`.
- `copy_block_actions` — **L12391**:
  ```rust
  if !commands_only && self.timeline_selection_range().is_some() {
      return self.copy_timeline_selection(cx);   // ← (a)
  }
  let ids = self.block_action_ids(context_block_id); // use_selection via selected_blocks
  ... // (b) copies "$ command\n{plain_output}" of all selected blocks
  ```
- `timeline_selection_range()` — L11898; `copy_timeline_selection` — L11932 (returns `false` without a status_message on empty range/invalid slice).
- **Important:** right click (`prepare_block_context_selection`, L11886) manages ONLY `selected_blocks` and **does not touch `timeline_selection`**. `timeline_selection` persists after a drag ends (`finish_timeline_selection` sets `dragging=false`, but doesn't `take()`), reset only on a new regular click (`begin_timeline_pointer_interaction`, L11682), `select_block_with_modifiers`, `select_all`, etc.
- `prepare_block_context_selection`: if the block is already in `selected_blocks` — only `focused_block = Some(id)`, otherwise `select_single_block(id)`.
- Clipboard is written via `cx.write_to_clipboard(ClipboardItem::new_string(..))` — works elsewhere (e.g., "Output target copied" L15683).

### Item 2 — drag selection and scrolling
- Selection extension: `extend_timeline_selection_from_pointer(position)` — **L11702**: if `dragging` → `timeline_text_offset_at_position(position)` → update `focus`. NO scrolling.
- Two timeline renders:
  1. **Virtual (default)** — `render_timeline` L14013 (legacy only under `NEXUS_LEGACY_TIMELINE`). List: `self.timeline_list: gpui::ListState`. Mouse-move ≈ **L14370**: `event.dragging() && pressed==Left && extend_timeline_selection_from_pointer(event.position)`.
  2. **Legacy** — `render_legacy_timeline`, div `track_scroll(&self.timeline_scroll)` (ScrollHandle), mouse-move ≈ L14728.
- gpui `ListState` API (registry `~/.cargo/registry/.../gpui-0.2.2/src/elements/list.rs`): **`scroll_by(Pixels)`** (L323, positive value — down), `scroll_to(ListOffset)`, `logical_scroll_top()` (L318), **`viewport_bounds()`** (L473) = `last_layout_bounds` — set in `prepaint(bounds)` → **window coordinates**, the same as `event.position` (confirmed in comment L15620: "MouseDownEvent coordinates are window-relative").
- Selection hit-test: `timeline_text_offset_at_position` (uses `timeline_block_at_position`/painted bounds, ≈L12270–12385) — clamps to the nearest line when the position is outside a block (that works for us: after scrolling, the "line under the cursor" changes).
- `painted_item_bounds` (TimelineViewportPipeline, L1993) updates on prepaint each frame → after `scroll_by` + `notify`, hit-test updates on the next frame (a 1-tick lag is acceptable).

### Item 3 — Tab suggestions
- Tab keyboard path (composer focused, plain Tab):
  1. **`handle_composer_key_down`** (capture_key_down on composer root, **L16290**, branch `is_tab_key(key) && plain` ≈ **L16363**): `accept_prompt_history_preview()` → `stop_propagation` → **`if !self.accept_intent_tip(window, cx) { open_completion_with_trigger(Tab) }`**. Capture intercepts the KEYSTROKE before keymap dispatch.
  2. Keymap: `tab → AcceptSuggestion` in contexts `NexusPrompt` and `NexusPrompt && Input` (`crates/nexus-ui/src/actions.rs` L82, L219; depth 2 beats the depth-1 `InputState` binding `tab → IndentInline` from gpui-component `src/input/state.rs` L127). Handler `accept_suggestion` **L10893**: overlay→`accept_picker`; otherwise `accept_intent_tip`; otherwise `open_completion_with_trigger(Tab)`.
  3. Duplicate: `capture_input_indent_inline` (**L15901**, capture on IndentInline) — same logic with `accept_intent_tip` first.
- **`accept_intent_tip` (L7803)**: if a ready Cactus/online tip exists → **inserts the tip's command into the draft and returns true** → Tab does NOT open the popup. Config has `intent_tip.enabled=true` → **main hypothesis for "popup doesn't show"**: when a tip is visible/ready, Tab takes the input for itself. Need a priority: path-token → file popup bypassing the tip.
- `open_completion_with_trigger` (**L10574**): early exit if `!can_open_completion_overlay()` (mode != NativePrompt or `ergonomics.enabled=false`) or `!config.ergonomics.completion.enabled` (true in the config). Creates `overlay = Some(OverlayModel{kind: Completion, picker Prefix-mode})`, sends `CompletionRequest{trigger, deadline: now+250ms}`.
- **The popup renders whenever `overlay.is_some()`** (`render_overlay` L17918, even with 0 rows — "No matching results"). So if Tab reaches `open_completion_with_trigger` — the popup is visible. Therefore "popup doesn't appear" ⇒ Tab doesn't get there (intent-tip / focus not in composer / mode not NativePrompt) **or** the popup is instantly closed by a fallback: `apply_completion_batch` → `complete && ranked.is_empty()` → locally: `open_files(...)` (also a popup) / for remote — close (L10640–10660).
- Suggestion backend: `crates/nexus-ergonomics/src/lib.rs`:
  - `token_context` L1400: `path_context = query.contains('/') || starts_with('.') || starts_with('~')`; `command_position` (by spaces/`;&&||`).
  - `filesystem_candidates` L1864: works for Explicit/Tab/PathContext; `path_search_root` L2158 (`"./"` → cwd, `expanded.is_dir()`), depth `max_depth=1` for Tab, prefix name match `tab_file_candidate_matches` L2216 (empty prefix → all entries), `candidate_from_file` L1942 — insert = `typed_directory_prefix(query)` + relative, a directory gets `/`.
  - Sorting for Tab: `compare_candidates` L2137 — group first (Commands < … < Directories/Files < History…), then score.
  - Tests: `tab_filesystem_completion_is_shallow_and_prefix_only` (tempdir, prefix "al"), `tab_completion_ranks_local_paths_above_distant_history`, `filesystem_candidate_preserves_typed_directory_prefix` — **no test for the `"./"` token yet**.
  - History for Tab is filtered by `completion_prefix_matches(command, typed_prefix)` L1432.
- UI picker: `crates/nexus-picker/src/lib.rs` — `PickerState`: `select_next/select_previous` **cyclically** (wrap), `selected()` by `selected_id`, `visible_window(max_rows)`; `Prefix` mode is enabled for the Tab overlay.
- Navigation in an open overlay: `handle_composer_key_down` branch `overlay.is_some() && plain` (L16307): up/down → picker, **enter|tab → `accept_picker`** (L16363), escape → close. Keymap: `tab→PickerAccept` in `NexusOverlay` and `NexusOverlay && Input` (actions.rs L147, L279), `shift-tab→PickerPreviousPage`.
- `accept_picker` L11425: `OverlayPayload::Completion(candidate) => candidate.apply(&original)` — insertion into the original draft; for File — assembling with quoting; DirectoryNavigation — immediate `cd`+submit.
- `close_overlay(true, ...)` — the restore-draft parameter (verify during implementation: Esc restores the draft — the overlay hint indeed says "Esc restore draft").

### Item 4 — cmd/ctrl+c
- Keymap (`actions.rs`): `ctrl-c → ClearPromptInput` in `NexusPrompt` (L92), `NexusOverlay` (L94), `NexusPrompt && Input` (L232), `NexusOverlay && Input` (L283); `ctrl-c → InterruptRunningCommand` in `NexusBusyPrompt` (L96). **`cmd-c` is not bound to clearing anywhere.**
- `cmd-c/ctrl-c/ctrl-shift-c → CopyTerminalSelection` in `NexusTimelineSelection` (L123–136), **`NexusTimelineSelection && Input` (L140–151, depth 2!)**, `NexusTimelineSelection && TextView` (L155–166).
- Contexts: pane container `key_context(pane_context)` (**L14090/L14647**) = `"NexusPane NexusTimelineSelection"` only when `selection_range.is_some()`; composer root `key_context(prompt_context)` (**L16633**) = `NexusPrompt` / `NexusOverlay` / `NexusBusyPrompt`; `Input` — from `InputState`. Focus in composer ⇒ both `NexusPrompt` and (when there's a selection) `NexusTimelineSelection` are in the path ⇒ **for ctrl-c and cmd-c with a text selection, a depth-2 binding race** → "not always stable".
- gpui-component Input (depth 1, context `Input`): `cmd-c → Copy`, `ctrl-c → Copy` (`src/input/state.rs` L168/L170). Consequence: **cmd-c with no selection never clears the input** — it falls through to `InputCopy`.
- `clear_prompt_input` (**L11102**):
  ```rust
  if self.copy_preferred_content(window, cx) { return; }   // ← copies and RETURNS: input is not cleared, selection NOT removed
  if self.overlay.is_some() { close_overlay; return; }
  ... set_input_value("") // clearing
  ```
- `copy_preferred_content` (**L11990**): 1) selection in composer → copy, true; 2) `timeline_selection.is_some() && copy_timeline_selection` → true; 3) `copy_selected_blocks(false)` (L11973) → **copies selected blocks and true**. ⇒ **leftover `selected_blocks` (e.g., after a right click) ⇒ ctrl-c copies blocks and does NOT clear the input** — the main "sometimes doesn't clear".
- `capture_input_copy` (capture on InputCopy, L16079, attached to composer root L16656 and to pane container L14279/L14649): `if copy_preferred_content { stop }` — otherwise InputState copies itself. Clears nothing.
- Do not touch behavior outside the input (foreground): `NexusForegroundProcess`/`NexusBusyPrompt` — they have their own `interrupt_running_command`.

## 4. Hypotheses (to be verified)

- **H1 (item 1):** right click doesn't reset `timeline_selection`; "Copy" deterministically goes into the `copy_timeline_selection` branch with the old/invisible selection (or returns false with no fallback → "nothing happens at all"). If there's no selection — block copying works. **Fix:** the "Copy" menu item copies THE block's content; the selection branch — only if the selection intersects this block (via `selected_timeline_block_ids_for`), and always with a fallback to the block on `false`.
- **H2 (item 2):** auto-scroll exists nowhere — a pure new feature. Plan: store the last pointer position while dragging; a tick task (~16–30 ms) while the cursor is in the edge zone (≈24 px from top/bottom of `viewport_bounds`): `timeline_list.scroll_by(±step)` → `extend_timeline_selection_from_pointer(last_pos)` → `notify`. Stop: mouse-up (`dragging=false`), leaving the zone, scroll stops moving (hit the edge). Legacy path (`NEXUS_LEGACY_TIMELINE`) — separately, or record as a limitation.
- **H3 (item 3):** popup doesn't show because Tab is first captured by `accept_intent_tip` (enabled in the config, accept_key=Tab), or the path never reaches `open_completion`. **Fix priority:** path-token (`/`, `.`-prefixed, `~`, or `cwd.join(token).is_dir()` via synchronous stat) → straight to the file popup bypassing the tip; otherwise as before. Plus the algorithm: single candidate → auto-accept; directory → append `/` and reopen the popup with its contents (descend); in the open menu Tab — **cycle** (oh-my-zsh menu-select), Enter — accept; Esc — draft rollback (already exists).
- **H4 (item 4):** instability = (a) `cmd-c` isn't bound to clearing at all; (b) the depth-2 race of `NexusTimelineSelection && Input` vs `NexusPrompt && Input`; (c) `clear_prompt_input` exits early via `copy_preferred_content` on leftover `selected_blocks`/`timeline_selection`. **Fix:** a single handler: overlay → close; any selection (composer / timeline / blocks) → copy **and clear the selection**; otherwise → clear the input. Bind `cmd-c` to it in `NexusPrompt`, `NexusPrompt && Input`, `NexusOverlay`, `NexusOverlay && Input`; remove the conflicting `NexusTimelineSelection && Input` bindings for c-keys (they'd be overridden by the prompt branch when composer is focused; outside the composer the depth-1 `NexusTimelineSelection` still works — copying is preserved).

## 5. References

- Warp: `/Users/user/Dev/warp` (crates/, app/) — check completion widget / block copy behavior as needed.
- oh-my-zsh: `~/.oh-my-zsh` (looking for menu-select: `grep -rn "menu select\|menu-select\|_menu_complete" ~/.oh-my-zsh`); zsh 5.9 on the machine.
- Termius screenshot — visual appearance reference (don't copy blindly).

## 6. Work status

| # | Task | Status |
|---|------|--------|
| 0 | Recon of repo, API, state flow, tests | ✅ done (this doc is the outcome) |
| 1 | Working doc `docs/working/nexus-terminal-iteration-134-working.md` | ✅ done |
| 2 | Item 1: deterministic Copy from context menu (+test for selection/block choice) | ✅ done — `copy_block_actions` + `block_menu_copy_prefers_selection` + test |
| 3 | Item 2: auto-scroll when dragging toward edges | ✅ done (virtual timeline) — `timeline_drag_edge_step` + task loop + test; legacy env-path is a documented limitation |
| 4 | Item 3: Tab → file popup (path-token bypassing the tip), auto-descend into directories, Tab-cycle in menu; tests for `./` and dir-token; review Warp/oh-my-zsh | ✅ done — `handle_tab_completion` / `tab_token_targets_path_or_directory` / `apply_completion_batch` / `cycle_or_accept_overlay` + `path_search_root`/`file_name_prefix` fixes + test |
| 5 | Item 4: unified cmd/ctrl+c deselect→clear, bindings, remove the race | ✅ done — `prompt_copy_or_clear` / `clear_prompt_selection` + keymap + timeline key path |
| 6 | Native checks: fmt, check, clippy, test (scripts/cargo-nexus.sh) | ✅ done — all green (see below) |
| 7 | Report `docs/iteration_reports/nexus-terminal-iteration-134-report.md` + zip | ✅ done |

### Finishing pass (this executor)

The previous executor left the work staged but **not buildable**. What was actually broken and fixed here:

1. **Duplicate method `PaneView::timeline_selection_range`** (pane.rs) — an identical copy of the pre-existing
   method was inserted by the staged change; `E0592 duplicate definitions` stopped `nexus-ui` from compiling at
   all. Removed the redundant copy (the original was also left unused after the new `copy_block_actions`
   switched to `timeline_selection_range_for`, so the whole now-dead method was dropped).
2. **3 × `clippy::doc_markdown`** in the new doc comments (`ListState`, `IndentInline`, `AcceptSuggestion`
   without backticks) — `-D warnings` failed the pedantic gate. Backticks added.
3. **`rustfmt` not applied** — `cargo fmt --all -- --check` reported diffs in the two touched files
   (import ordering in the test module + one wrapped assert). Applied; only the two iteration files changed.

After these three fixes every gate is green.

### Follow-up (заказчик, после приёмки)

1. **Copy активного блока отдавал только команду.** Причина: вывод запущенного блока живёт в live
   terminal surface, а `BlockRecord::output` заполняется только на завершении блока
   (`freeze_completed_output`). Добавлен `PaneView::effective_block_output` — тот же источник, что у
   рендерера (`live_surface_output` для `is_running()`, иначе `plain_output()`); `copy_block_actions`
   использует его.
2. **Авто-скролл вверх при драге: «не идёт / рывками».** Причина: `ListState::scroll_by` считает
   относительно `logical_scroll_top()`, а в tail-follow (`ListAlignment::Bottom`, `None`) это
   end-сентинел `{item_count, 0}` = низ контента, а не верх вьюпорта → шаг вверх уходил не от той
   точки и список возвращался к хвосту. Фикс: `timeline_drag_scroll_anchor` распинивает сентинел в
   явный `ListOffset` по геометрии предыдущего кадра перед шагом вверх;
   `drag_scroll_offset_in_first_visible_item` / `drag_scroll_reached_top` вынесены как чистые
   функции + тест.

Итог: 673 теста, все gate'ы зелёные (1.97.1).

### Decisions locked in before implementation
- Item 1: priority — copy the block; selection is considered only if it intersects the block the menu was applied to; on selection-copy failure — fall back to the block (no "silent" false without a status).
- Item 4: with a selection, the first press — **clear the selection** (keeping the copy in the clipboard, so keyboard copy functionality isn't lost), the second — clear the input. Outside the composer (focus on timeline/block), the old copy behavior stays untouched.
- Item 3: Tab in an open completion/files menu — cycle forward (Enter — accept); in History/Commands/Skills Tab remains "accept". Fix both Tab entry points (capture key_down + action handler + capture_input_indent_inline) through one shared helper, so the paths don't diverge.
- No architectural rewrites; no new dependencies; `nexus-ui` — no unsafe.

### What matters for the next iteration / risks
- Legacy timeline (`NEXUS_LEGACY_TIMELINE`) will get auto-scroll only if we explicitly finish it — otherwise it's a limitation in the report.
- `open_completion_with_trigger` calls the service with `deadline=250ms`: on large directories the fs batch may not fit → fallback to the Files popup; observe behavior.
- The fresh commit `bea3638` changed selection hit-testing — look there if selection bugs appear.