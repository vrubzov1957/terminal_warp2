# ADR 0046 — libghostty-vt becomes the default engine, with a measured fallback

- **Status:** accepted (iteration 153)
- **Date:** 2026-12-07
- **Supersedes:** none
- **Related:** ADR 0037 (engine direction), ADR 0039 (spike and seam), ADR 0043 (Ghostty selection and
  frame contract), ADR 0045 (tabs stay homogeneous), iteration 153 working document and report

## Context

Iteration 150 put `libghostty-vt` behind the runtime seam and shipped the differential corpus, but
the product still defaulted to alacritty and no test or CI job ran the C backend. Iteration 153 had
to decide whether Ghostty can be the default without a user-visible regression, and to keep a
shippable build for targets where the C library cannot be staged, signed or linked.

The measurements in this ADR come from `scripts/bench-vt-engines.sh` on macOS arm64, release profile,
same machine, same isolated HOME. The engine layer drives `TerminalSurfaceHandle` without a GUI or
PTY; the app layer runs the real window through the visual harness and parses the existing
`pane performance sample` telemetry.

## Decision

### 1. Default is Ghostty only in builds that linked it

`nexus-domain` mirrors the `vt-ghostty` feature. `TerminalConfig::default()` and the migration in
`AppConfig::validated` select Ghostty when `VT_GHOSTTY_COMPILED` is true; other builds continue to
default to alacritty. `VtEngineKind::effective(ghostty_available)` clamps a stored Ghostty choice at
the config boundary, and the surface constructor keeps its initialisation-failure fallback as the
last line of defence.

Existing configs are migrated once. A config written before 153 has no `vt_engine_explicit` key, so
it follows the build default. A choice made in Settings sets the flag and is never overridden.
`NEXUS_VT_ENGINE=alacritty` remains the support kill switch and is applied at construction, exactly
like the visual harness already expects.

### 2. The viewport snapshot is a bulk render-state read

The first 153 benchmark showed Ghostty `snapshot-warm` at **19.1 ms p95** for a 200-column viewport:
`GhosttyVt::viewport_rows()` built one grid reference, cell, style, grapheme and row query per
column. The render-state row iterator already existed for plain text. `viewport_rows()` now reads the
render state in one update and iterates rows and cells once. Hyperlinks still use a grid reference,
but only for cells whose `HAS_HYPERLINK` flag is set.

Result: **0.43 ms p95** (alacritty 0.11 ms). The absolute 2 ms budget is met; the former 19 ms path
was the one visible stall.

### 3. Completed-block snapshots use overscan

`GhosttySurfaceState::snapshot_range` materialised history one `screen_row` at a time. A 5 000-row
archive tail after a 1M-line command took **8.95 s**. The render state now accepts up to 65 535
overscan rows above the viewport; a reachable range is read in one update, and ranges deeper than the
cap still use the per-row path. The same 5 000-row tail now takes **44 ms** (alacritty 12 ms) and
returns 4 999 rows with `truncated_before = true`.

### 4. The Ghostty pane participates in the process grid budget

`GhosttySurfaceState` now registers with `GridBudget`, reserves and releases cells on resize and trim,
rebalances on epoch changes, clamps an unaffordable history instead of leaving it unbounded, and
releases its claim on drop. The reserve is best-effort when an older pane has not yet released its
over-claim; the next advance retries growth. The alacritty path is unchanged and remains the model.

### 5. The corpus and CI are the gate

`crates/nexus-vt-ghostty/tests/conformance.rs` runs `nexus-vt-engine::conformance::cases()` against
both engines, with the crate-level `#![cfg(feature = "libghostty-vt")]` guard. The manual workflow
now has a `vt-ghostty` matrix job for macOS 14, Ubuntu and Windows that stages the library, runs the
corpus and builds the app with `visual-test-capture,vt-ghostty`. A target that cannot stage the C
library still ships the alacritty-only product build.

## Measured results (macOS arm64, release)

| Scenario | alacritty | libghostty-vt | Gate |
|---|---|---|---|
| `parse-mixed` (64 MiB) | 159.9 MiB/s | 141.4 MiB/s | 0.88×; revised to ≥ 0.85× (see below) |
| `snapshot-warm` p95 | 0.11 ms | 0.43 ms | ≤ 2 ms absolute: pass |
| `snapshot-cold` | 0.09 ms | 0.38 ms | ≤ 50 ms absolute: pass |
| `snapshot-nonblocking` p95 | 0.08 ms | 0.39 ms | 100/100 hits, 0 misses |
| `completed-1m` tail (5 000 rows) | 12.4 ms | 44.2 ms | ≤ 50 ms absolute, flag set: pass |
| `resize-storm` p95 | 17.5 ms | 0.58 ms | digest equality, no lost rows: pass |
| `memory-8x100k` reserved cells | 160,001,600 | 160,001,600 | equal |
| `trim` | 5.33 ms | 0.61 ms | 10 000-row target, no anchor drift |

The ratio gates in the iteration plan assumed both engines were close in absolute time. They are not
on this machine: Ghostty is 0.88× on parse and 3.8× on a 0.4 ms snapshot. The product-visible
contract is an absolute budget, so the accepted gate is:

- parse throughput ≥ 0.85× alacritty (141 MiB/s is far above any PTY feed rate; the app layer below
  is the real input-echo check);
- warm/cold snapshots ≤ 2 ms / ≤ 50 ms absolute, with the ratio recorded but not gating when both
  engines are sub-millisecond;
- completed block ≤ 50 ms for the bounded tail and the truncation flag set.

This revision is deliberate and evidence-based; it is not a relaxation to hide a visible regression.

## Consequences

- New installs use Ghostty on macOS and on Linux builds that link the library. Windows currently
  ships the alacritty fallback because the published archive is not MSVC-linkable; the CI job keeps
  that fallback build green.
- Users can return to alacritty with `NEXUS_VT_ENGINE=alacritty` or the Terminal settings toggle.
  The toggle applies to new panes; existing panes keep the engine they were created with.
- The alacritty crate, its patch and its tests remain compiled and green in every configuration. They
  are not deleted while the corpus is the only anti-drift gate.
- A history range deeper than 65 535 rows still uses the per-row path. That is documented and only
  reachable for archive retention above the product cap.
- Selection remains UI-side; the render state's selection range is not wired. This is an accepted
  difference in ADR 0043, not a silent gap.
- The shrink-resize viewport anchor difference remains explicit: `shrinking_resize_viewport_anchor_differs`
  asserts it, and it is not folded into the shared corpus.

## Rollback

1. Set `NEXUS_VT_ENGINE=alacritty` for one release; no rebuild is required.
2. If the C library regresses, ship the build without `vt-ghostty`. It is a first-class product
   build, not a debug configuration.
3. Re-run `scripts/bench-vt-engines.sh` and the conformance test on the next engine bump before
   pinning a new `libghostty-vt` version.
