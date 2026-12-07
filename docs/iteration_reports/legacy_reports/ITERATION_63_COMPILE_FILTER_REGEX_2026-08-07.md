# Iteration 63 — compile repair and compact regex block filter

## Input from target macOS

Iteration 62 reached `nexus-ui` but stopped on three `E0599` diagnostics caused by calling `String::trim` as an associated function in `Option::map`. The target screenshot also showed that the block-filter popover was visually oversized compared with the terminal chrome.

## Compile repair

All three query-normalization sites now use closure-based trimming (`|query| query.trim()`), preserving the previous borrowed-string semantics without relying on an invalid `String` associated method.

## Compact block-filter popover

The popover is still overlay geometry and therefore does not change block/list height. Its width is capped at 314 px, controls use a 22 px compact height, and the input text is explicitly 10 px. The placeholder is shortened to `Filter output`.

The funnel is now an actual state indicator. A valid non-empty filter fills the funnel button with the theme accent even when the popover is closed. An invalid regular expression uses the warning tone instead of pretending that filtering is active.

## Dismissal and in-memory lifetime

`active_search_block` owns only popover visibility. Query text, case mode and regex mode remain in pane-owned `HashMap`/`HashSet` state keyed by `BlockId`; no filter state is written to SQLite or project configuration.

A left click outside the popover dismisses only the popover. The generic outside-click path intentionally does not force composer focus because the target may be another explicit text input. Clicks inside the filter popover and on its funnel toggle stop propagation. Pressing Enter/Escape closes the popover without clearing the stored query.

## Regex mode

A `.*` toggle enables regex matching per block and is off by default. It uses the workspace-pinned Rust `regex` crate already present in the repository, so no new third-party package family is introduced.

The filter matcher is compiled once per filtering pass rather than once per output line. Case sensitivity applies to both literal and regex modes. Invalid expressions are non-destructive: the original block output remains visible, the popover reports `regex!`, and the funnel is not shown as an active successful filter.

## Target-Mac acceptance

1. `cargo check` must pass the three previously reported `String::trim` sites and reveal any later hidden diagnostics.
2. Open a block filter and verify the compact geometry is close to Warp-scale chrome.
3. Enter a literal filter, click elsewhere, and verify the popup closes while the block remains filtered and the funnel stays accent-filled.
4. Reopen the same block filter and verify the previous query is restored.
5. Enable `.*` and test a valid regex, case-sensitive regex, zero-match regex and invalid regex (`[`).
6. With invalid regex, verify output is not destructively hidden.
7. Click another text-owning surface while the filter is open and verify the filter closes without focus being stolen back to the composer.
