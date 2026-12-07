# Iteration 117 — Rich frame atomicity, projection burst coalescing and terminal fallback stack

## Scope

Iteration 116 fixed the known selection renderer swap, row-stable live caching, one 60 Hz presentation cadence, Settings font picker behavior and cell-owned glyph geometry. The new 1.png–6.png sequence still exposes a separate boundary defect: an ordinary, non-DEC2026 multi-row redraw can be published after one PTY read even when more bytes from the same logical redraw are already queued. That freezes a semantically valid but visually intermediate model state: upper rows are from the new progress frame while lower rows are still from the previous one. A Braille spinner can disappear for the same reason when its erase and replacement arrive on opposite sides of that snapshot boundary.

The iteration therefore does not replace the renderer or lower the frame rate. It makes the producer-to-projection boundary more coherent, removes small per-row direct-paint allocation overhead, and makes terminal symbol/emoji fallback deterministic.

## Warp reference findings used

The supplied `warp_v1_big(1).zip` is reference-only. Its relevant architecture separates PTY mutation from presentation wakeups. The PTY event loop can consume a bounded amount of already-buffered data before issuing one wakeup, synchronized-output bytes suppress premature wakeups, and the terminal view is driven through a 60 Hz-throttled wakeup stream. Its renderer paints from persistent terminal state rather than serializing a semantic snapshot after every kernel read.

The transferable principle is not Warp code: **a kernel/PTTY read boundary is not a visual frame boundary**. Nexus keeps its own projection model and ordered snapshot semantics, but now drains a bounded burst of already-queued raw bytes before the DEC2026 framer/projection step.

Warp also owns an explicit fallback stack around its terminal font instead of delegating every glyph decision to platform fallback. Nexus adopts that policy boundary while preserving terminal-model cell occupancy.

## 1. Projection burst coalescing

`nexus-session` now uses:

- `PTY_CHUNK_SIZE = 64 KiB` to reduce reader wakeups without inflating bounded queues excessively;
- `PROJECTION_BURST_MAX_BYTES = 256 KiB`;
- `PROJECTION_BURST_MAX_CHUNKS = 32`;
- `PROJECTION_PRESENTATION_SETTLE = 2 ms`;
- `PROJECTION_PRESENTATION_MAX_DEFER = 17 ms`.

When the projection worker receives one PTY chunk it immediately drains additional chunks already present in the projection queue, up to those bounds, and concatenates them in original FIFO order. Only then does the combined raw byte stream enter `SynchronizedOutputFramer` and `ProjectionEngine`.

This preserves byte order and DEC2026 semantics. It does not sleep the PTY reader, does not discard a snapshot delta, and does not create another terminal model.

For ordinary non-DEC output, a dirty frame also gets a 2 ms quiet-window after the most recent PTY input. This catches writes that belong to the same logical redraw but arrive just after the queue drain. Continuous output cannot wait indefinitely: the dirty frame is force-eligible after 17 ms, preserving approximately the 60 Hz presentation envelope rather than turning the fix into a 30 FPS throttle. Lifecycle/critical and completed DEC2026 publications keep their existing immediate paths.

### Expected effect

For Rich-style redraws made of many small writes, multiple physical PTY reads should collapse into fewer projection advances and fewer opportunities to publish top-new/bottom-old intermediate states. New telemetry reports physical read chunks versus projection read batches/coalesced chunks/max batch size.

## 2. Direct-paint hot-path cleanup

The pane still uses one GPUI canvas and still paints terminal cells through the direct scene. Iteration 117 removes a frame-local `Vec<TerminalSelectionSpan>` allocation for every prepared running-row segment. Selection spans remain in scene-global row coordinates and the paint helper receives a `selection_row_base`.

The overlay also samples `window.content_mask().bounds`, terminal font size, line height and horizontal inset once per pane-level canvas paint rather than once per live-row segment. This is intentionally a small optimization; the per-glyph GPUI submission path remains profiler-gated for a later iteration if Instruments still identifies it as dominant.

## 3. Deterministic terminal glyph fallback

The selected terminal font remains the base font and remains the owner of ASCII/text style. A separate fallback catalog is resolved once from renderer-visible installed families:

- text symbols: `Noto Sans Symbols 2` → `Noto Sans Symbols` → `Apple Symbols` → `Segoe UI Symbol` → `DejaVu Sans`;
- emoji: `Noto Color Emoji` → `Apple Color Emoji` → `Segoe UI Emoji` → `Twemoji Mozilla`;
- Nerd/PUA: `Hack Nerd Font` → `Hack Nerd Font Mono` → `Symbols Nerd Font Mono` → `Symbols Nerd Font`.

This is a preference stack, not bundled payload. If a preferred family is unavailable, GPUI/platform fallback remains the final safety net.

Presentation classification is terminal-specific:

- explicit VS16, ZWJ/keycap and emoji-range scalars use emoji fallback;
- explicit VS15 uses text-symbol fallback;
- Braille U+2800–U+28FF uses text-symbol fallback, covering Rich/TUI spinners;
- plain arrows/misc technical/misc symbols/dingbats use text-symbol fallback;
- private-use glyphs use Nerd fallback when available;
- ordinary text uses the configured base terminal family.

A one-cell plain symbol that still shapes as emoji gets the existing VS15 retry. Regardless of selected font, the terminal model remains authoritative for column width and the glyph origin remains normalized to the current cell.

The glyph-atlas typography signature now includes the resolved fallback-family identities, so a changed fallback catalog cannot reuse stale dynamic glyph templates.

## 4. Hack payload correction

Unlike the older research input described by iteration 116, the authoritative `archive_v116.zip` supplied for this iteration already contains four non-empty Hack 3.003 TTF faces. Their embedded family/version metadata and file hashes were checked locally. `assets/fonts/hack/manifest.toml` was stale and still declared them placeholders; iteration 117 corrects the manifest to `payload_state = "bundled"` and records SHA-256/size metadata for all four faces.

Runtime registration remains guarded by `nexus-app`; a future empty/corrupt payload still cannot be treated as successfully registered merely because a filename exists.

## 5. Acceptance and telemetry

For the user's exact Rich workload, compare Nexus and Warp with the same geometry, Hack base font, font size, line height and power state. TRACE diagnostics must be disabled for CPU measurements.

Iteration-117-specific evidence:

- `pty_read_chunks > projection_read_batches` during bursty redraws;
- `projection_coalesced_chunks > 0` when multiple reads were queued;
- no long-lived frame with upper/lower progress rows from different logical updates;
- Braille spinner remains continuously represented except where the producer itself intentionally changes it;
- ordinary Rich CPU moves toward the Warp baseline without reducing the visible cadence below the 60 Hz gate;
- `⏩`, hourglass and Braille use deterministic text-symbol presentation when a preferred symbol family is available; explicit VS16 remains emoji.

The supplied `tests/fixtures/terminal-burst-atomicity-117.py` deliberately emits a 10-row redraw as many tiny writes. Run it both normally and with `--dec2026`.

## Non-goals

- no custom Metal renderer;
- no replacement of GPUI `ListState`;
- no dropping of ordered projection snapshots;
- no 30 FPS CPU workaround;
- no third-party symbol/emoji font payload added in this iteration;
- no per-character substitution of application output with UI icons.
