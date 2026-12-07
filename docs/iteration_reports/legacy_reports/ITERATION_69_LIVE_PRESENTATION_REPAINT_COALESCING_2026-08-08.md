# Iteration 69 — live-presentation repaint coalescing

## Goal

Target-Mac acceptance of iteration 68 reports correct visual behavior, but a continuously animated Python/Rich progress surface consumes roughly 20% CPU versus roughly 10% in Warp. Static server output, huge-history scrolling and idle behavior are already close enough to the reference that this iteration deliberately avoids broad renderer/list changes.

## Warp architecture reference

The supplied `warp_v1_big.zip` is used only as an architectural reference. No Warp implementation code is copied.

Relevant transferable observations:

- `app/src/terminal/event_listener.rs` gives terminal wakeups a dedicated channel specifically so successive wakeups can be coalesced under high throughput.
- `app/src/terminal/view.rs` caps terminal wakeup delivery through `WAKEUP_THROTTLE_PERIOD` / `MAX_WAKEUPS_PER_SECOND`.
- `app/src/throttle.rs` drains queued wakeups and emits the newest available event after the throttle period rather than rendering every transport notification.
- `app/src/terminal/block_list_element.rs` keeps viewport work bounded and avoids remeasuring unrelated rich content unless it is dirty.

The useful principle for Nexus is therefore not “lower animation FPS”. It is: **process transport/model changes losslessly, but do not schedule a frame if the presentation is unchanged**.

## Nexus root cause

Iterations 67–68 intentionally stabilize Rich/tqdm-style erase/redraw sequences:

1. every ordered projection snapshot is merged into the persistent virtual model;
2. transient shrink-only rows are quarantined until a stable shorter row repeats or a non-shrinking redraw arrives;
3. completion remains an exact synchronization barrier.

However, the pane still called `cx.notify()` for every output snapshot whenever the viewport was near the live tail, even when step 2 produced `changed_from = None` and therefore no visible model change. Those no-op frames still rebuilt GPUI elements and repainted all visible direct canvases. An animated progress surface can generate several PTY publications per logical visual tick, making this redundant work disproportionately expensive.

## Change

`sync_timeline_virtual_model` now returns whether the **presentation** changed.

- Every snapshot is still assigned and merged in arrival order before any notification decision.
- A quarantined erase/partial-redraw publication updates pending live state but returns `presentation_changed = false`.
- The pane skips `cx.notify()` for that output-only no-op at the live tail.
- The next meaningful redraw still notifies immediately. Existing snapshot publication intervals are unchanged.
- Lifecycle, clipboard/history/workspace/catalog/Git refreshes, explicit tail navigation, transcript selection and active block search still force repaint.
- A no-op sync also skips `recalculate_item_starts()`, avoiding variable-list geometry work when item geometry did not change.

Telemetry adds `snapshot_unchanged_presentation_updates`, allowing target logs to show how many ordered publications were intentionally merged without a frame.

## Preserved performance and correctness invariants

- one authoritative terminal state;
- ordered running-output delta merge remains lossless;
- no PTY publication is dropped from the semantic model;
- no new timer, queue or frame-rate limiter;
- `SNAPSHOT_PUBLISH_*` cadence is unchanged;
- 24-row output chunks remain unchanged;
- 256-item viewport/source/paint cache bound remains unchanged;
- GPUI `ListState` remains the single scroll model;
- direct display-first scene rendering remains the normal path;
- iteration-68 row-width/height stabilization remains intact;
- completion still replaces live presentation with exact retained output.

## Target acceptance

Run the exact same Python/Rich animation used for the 20% measurement and compare a similar time window:

1. Visual output must remain as stable as iteration 68, with no returning height/width flicker.
2. Meaningful progress updates must remain visually smooth. There should be no new fixed 10/15/20 FPS cap.
3. Compare Activity Monitor/Instruments CPU against iteration 68 and Warp under the same terminal size/workload.
4. With `RUST_LOG=nexus=info`, inspect `pane performance sample` and record `snapshot_updates`, `snapshot_repaints`, and `snapshot_unchanged_presentation_updates`. During erase/redraw animation, the last value should become non-zero when transient publications are being coalesced.
5. Re-run the iteration-59 huge-output scroll fixture. Chunk size, cache limits, direct-frame ratio and scrolling behavior must remain unchanged.
6. Re-run exact-bottom selection/scrollbar/menu and floating down-control checks from iterations 65–68.

If CPU remains materially above Warp while `snapshot_unchanged_presentation_updates` is high and direct rendering remains near 100%, the next step should be Instruments attribution before any custom-list or scene-cache rewrite.
