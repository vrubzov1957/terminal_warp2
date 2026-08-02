# Iteration 36 — internal commands, split Git Review and Search Review

Date: 2026-08-02

## Scope

This iteration continues from the iteration-35 candidate. It does not change the terminal core, PTY ownership, shell integration, SSH transport, or the manifest-driven Mini-App security model.

The work addresses four connected UX/runtime areas:

1. internal slash-command routing;
2. Mini-App output-budget and completion-block behavior;
3. side-by-side Git Review;
4. a full-pane viewer for Workspace Search and Quick Open results.

## Internal command routing

The command composer now treats a leading slash token as an application command only when it matches the bounded internal-command grammar. Absolute filesystem paths such as `/usr/bin/env` remain ordinary shell input.

Typing `/` opens a dedicated internal-command picker. The initial registry contains `/skill`; future terminal-management commands can be added to the same static registry without entering shell completion or executable validation. Accepting `/skill` inserts `/skill ` and opens the installed package picker. Internal commands use their own parser and therefore do not receive a false “command not found” diagnostic from the shell catalog.

## Mini-App runtime correction

Captured `print` output is now charged to the existing output-byte limit instead of `max_host_calls`. The host-call limit remains reserved for filesystem, process, UI, context, network, and other privileged host transitions. This prevents ordinary read-only inventory/report scripts from exhausting a security budget by printing a bounded list.

A regression test runs forty print calls with a host-call budget of one. The output remains bounded by the normal output quota.

Runtime failures keep the full diagnostic in the Mini-App panel. The compact prompt status reports only the package state and directs the user to the panel.

The existing `[skills].emit_completion_block` option is retained. It is now exposed as “Mini-app completion blocks” under General settings, and every Mini-App panel shows whether completion blocks are On or Off. A successful action can append stdout, headings, warnings, Markdown, and logs as a bounded completed synthetic block.

## Git Review split layout

Git Review now has two presentation modes over the same `GitFileDiff` snapshot:

- Unified: the existing one-column sequence;
- Split: paired old/new rows.

The split mapper groups contiguous removals and additions and aligns them into `left/right` row pairs. Missing counterparts render as empty cells. Context lines appear in both columns. Existing changed-span metadata is rendered inside each side, so replacements remain distinguishable from whole-line additions/removals.

Soft wrapping is intentionally disabled in the first split implementation. Both columns use fixed-height rows and horizontal scrolling, preserving deterministic vertical alignment and virtualization. The file list can be collapsed and restored without changing the selected file or diff layout.

## Search Review

Enter on a Workspace Search or Quick Open result now opens a full-pane Search Review instead of immediately discarding the picker state.

The viewer stores the original `OverlayModel`, ranked result order, selected result index, query, and search root. Returning with Escape restores the same result model and current selection.

The left side shows results in exactly the picker order. Selecting another row updates the preview while preserving the new index for return. The sidebar can be hidden or restored using the same geometry convention as Git Review.

For content results, a bounded background worker:

- validates that the target resolves under the frozen workspace root;
- rejects non-regular or external targets;
- observes the configured file-size limit;
- avoids rendering binary or invalid UTF-8 data;
- merges overlapping ranges around matches;
- shows three lines of context before and after each match;
- retains ripgrep byte ranges for exact blue word emphasis.

Path/name results and directories are identified explicitly instead of inventing content matches. The header provides Open file/Open folder and Reveal folder actions through the existing OpenTarget service. Up/Down changes the selected result, Enter opens it, and Escape returns to the original picker.

## Architectural decision

Git Review and Search Review share presentation conventions rather than one artificial universal domain model:

- full-pane review ownership;
- collapsible left navigation;
- fixed no-wrap rows;
- horizontal content scrolling;
- bounded background data preparation;
- existing OpenTarget actions;
- application-owned keyboard routing.

Git retains `GitReviewSnapshot`/`GitFileDiff`; search retains `WorkspaceSearchMatch` and derived preview hunks. This avoids duplicating low-level UX behavior without forcing terminal search data into Git diff semantics.

## Dependency-free validation

Run:

```bash
python scripts/static-validate.py
python scripts/validate-iteration-33.py
python scripts/validate-iteration-34.py
python scripts/validate-iteration-35.py
python scripts/validate-iteration-36.py
```

The target Mac must additionally run:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

## Manual acceptance on macOS

1. Type `/` in an empty native prompt. Confirm only internal commands are listed and no missing-binary diagnostic appears.
2. Accept `/skill`. Confirm `/skill ` remains in the composer and the package picker opens.
3. Run Workspace Inventory in a directory with more than twenty entries. Confirm it completes and its output remains in the Mini-App panel.
4. Toggle Settings → General → Mini-app completion blocks. Run the package again and confirm a bounded completed block appears only when enabled.
5. Open Git Review, switch between Unified and Split, inspect replacement spans, scroll a long line horizontally, and hide/show the file list.
6. Run Workspace Search, choose a later result, press Enter, move through results with Up/Down, inspect context/highlighting, open/reveal the target, then press Escape. Confirm the picker returns at the current selected result.
7. Repeat with Quick Open path and directory results; confirm they are labeled as path/name matches and do not fabricate text hunks.
