# Iteration 52 — event-driven projection, bounded viewport cache and native input colors

Date: 2026-08-04

## Scope and supplied evidence

This iteration starts from the complete iteration-51 repository. The performance source is `report51logs.md`; the compile-diagnostic source is `report51comp.md`; `current-51-input.png`, `current-50-input.png` and `warp-50-input.png` are the input-color references.

The supplied pane trace contains 11 performance samples for a 1,693-item transcript. During the scroll pass the prepared-row cache grows from 150 to 723, 986, 1,237, 1,421, 1,468 and finally all 1,693 virtual items. Every sample reports zero evictions and zero cache-maintenance passes. Several intervals have zero snapshot updates/repaints but 242–285 pane renders in about five seconds, while only 23–30 rows are materialized. This proves that GPUI list virtualization is working, but iteration 50/51 accidentally converted the preparation cache into full-transcript retention while layout and paint still rebuild the materialized rows at display cadence.

A second independent idle cost was found below the UI: every session created `nexus-snapshot-tick`, an OS thread that woke the semantic projection worker every 8 ms (125 wakeups per second), even when there were no PTY bytes, commands, dirty snapshots or pending timeouts. This matches the reported high CPU for a long-running idle server. The public `gpui-terminal` implementation is already push-based and calls `cx.notify()` only when bytes arrive, so the permanent cadence belonged to Nexus rather than the terminal widget.

The input regression has a separate root cause. Iteration 51 appended a Tree-sitter query using `((_) @string.special ...)`. The wildcard can capture enclosing Bash syntax nodes, allowing one validated path predicate to disturb or override normal command/argument highlighting. The correct implementation retains the built-in Bash query and adds exact captures only to leaf nodes that can hold a path token.

## Event-driven projection deadlines

The projection worker no longer owns a cadence channel or snapshot-tick thread. At the beginning of each loop it derives at most three real deadlines:

- remaining shell-integration fallback timeout;
- remaining unconfirmed-submit timeout;
- remaining adaptive snapshot-publication interval, but only while output is dirty.

The worker waits on PTY bytes and control commands with `flume::Selector`. When at least one deadline exists it uses `wait_timeout` for the earliest remaining duration. When no deadline exists it uses blocking `wait`, causing an idle server to consume no projection CPU. Continuous output still publishes at the existing 32/64/125/250 ms adaptive intervals, and critical shell/prompt changes still publish immediately.

This removes one permanent OS thread per session and approximately 125 idle selector wakeups per second per session without changing output ordering or lowering scroll FPS.

## Bounded viewport preparation window

The 4,096-entry recency cache is replaced with a strict 256-item index window centered on the GPUI materialized range. The window uses:

- 64 items of desired margin around the current range;
- a 24-item inner guard band;
- recentering only when the materialized range crosses that guard or the model shrinks;
- a hard emergency bound if an unusual layout pass requests more than 256 items before the next frame boundary.

Rows outside the resident window are evicted immediately on recentering. A full walk through a 1,500+ row transcript therefore cannot leave every row resident. Stable scrolling inside the guard performs no cache maintenance, while large jumps require one bounded `HashMap::retain` over at most a few hundred entries rather than retaining the entire transcript.

GPUI overdraw is reduced from four terminal rows to two rows (24–48 px). This preserves enough pre-layout for trackpad motion while reducing text shaping and paint work outside the visible viewport.

## Native composer highlighting

The composer remains a single `gpui-component::InputState`. With no validated path tokens it uses the built-in `bash` highlighter directly. When the asynchronous path service confirms existing files, directories, executables or symlinks, Nexus clones the Bash `LanguageConfig` under the pane-specific language name and appends exact `@string.special` predicates for only:

- `word`;
- `raw_string`;
- `string`.

No wildcard node capture is used. Consequently Bash command, option and argument colors remain intact, and only the exact existing path receives the muted-green `string.special` foreground. Missing paths retain ordinary Bash coloring. Diagnostics stay empty, so no wavy underline is produced.

## Compile corrections

The target report identified two compiler errors and three warnings in `crates/nexus-ui/src/pane.rs`:

- the enhanced composer now captures a scoped `&mut *window` reborrow, so `window` remains usable by `subscribe_composer`;
- the disabled-composer placeholder branches all return `&'static str`, matching `running_command_status()`;
- `cache_maintenance_passes`, `command_decoration_is_direct` and `byte_range_to_input_positions` are gated with `#[cfg(test)]` because they exist only for regression tests.

The existing `show_syntax_selector` field is not duplicated; stale target fingerprints should be cleared on the target machine if an old build reports that field as missing.

## Tests and contracts

Rust regression tests cover:

- projection workers blocking indefinitely when there is no real deadline;
- earliest-deadline selection and adaptive snapshot intervals;
- cache size remaining at or below 256 while walking a 1,502-row model;
- no repeated cache maintenance inside a stable guard window;
- recentering after guard crossing and pruning on shrink;
- semantic path queries using Bash leaf nodes and never wildcard `_` captures;
- built-in Bash fallback when there are no validated paths.

`scripts/validate-iteration-52.py` enforces the same architecture without requiring the Rust toolchain.

## Target macOS verification

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Manual acceptance:

1. Run a server that becomes quiet for at least 60 seconds. Confirm CPU returns close to ordinary idle and no 8 ms projection cadence exists.
2. Scroll the same 1,500+ line transcript used for iterations 49–51. Confirm immediate input response and that `viewport_cache_items` remains bounded near the viewport instead of reaching `virtual_items`.
3. Confirm `viewport_cache_evictions` increases while traversing a long transcript and maintenance remains quiet inside a stable window.
4. Enter `uv run summaries /Users/user/Desktop/Валом/subtitles/ --modes ...`. Confirm normal Bash token colors remain visible and only the existing directory is muted green, with no underline.
5. Change the directory to a missing path. Confirm it returns to normal syntax color.

## Known limitations

The packaging environment has no Cargo, rustc, rustfmt or macOS GPUI/AppKit/Metal runtime. Dependency-free contracts and archive integrity can be verified here; native compilation, Clippy, tests and measured CPU improvements remain release gates on the target Mac. Exact CPU percentages depend on hardware, refresh rate, window size and font shaping; the architectural acceptance criteria are no idle 8 ms projection poll, a strictly bounded preparation cache and preserved native Bash highlighting.
