# Iteration 86 — native compile and Clippy repair

**Date:** 2026-08-10
**Input evidence:** `it85compile.md` from the target macOS verification of iteration 85.
**Code baseline:** iteration 85 candidate in persistent project storage; no replacement repository archive was supplied.

## 1. Target evidence and scope

The target run fails before application startup in `nexus-ui`: GPUI cannot infer the event type of the new typed tab `on_drag_move` listener. The same file also contains the complete Clippy output that Cargo managed to produce before downstream crates were blocked. That inventory covers `nexus-context`, `nexus-ergonomics`, `nexus-project-workspace`, `nexus-ai`, and `nexus-ssh`.

This iteration is intentionally a repair pass. It does not redesign Cactus, provider routing, terminal rendering, SSH storage, or tab UX. The iteration-85 typed GPUI drag/drop design is retained; only the pinned API typing defect and target-reported quality failures are corrected.

## 2. GPUI compile blocker

The tab strip still uses GPUI 0.2.2 typed drag/drop. The `on_drag_move::<TabDragPayload>` callback now declares the concrete `DragMoveEvent<TabDragPayload>` reference expected by the pinned API, so use of the event's mouse position and typed drag payload no longer depends on closure inference.

The existing gesture ownership remains unchanged:

- tab press selects the tab;
- GPUI owns drag threshold and drag lifecycle;
- drag movement performs live slot reorder;
- typed drop closes the gesture;
- only blank titlebar regions own native window drag.

No manual pressed-button drag state was reintroduced.

## 3. Clippy repair strategy

The workspace keeps both `clippy::all` and `clippy::pedantic` enabled. The target errors were not hidden by weakening the workspace lint policy. Mechanical or correctness-relevant findings were fixed directly; narrowly scoped `allow` attributes are used only where the reported lint conflicts with an intentional data/API shape and changing that shape would be less clear or riskier.

### `nexus-context`

- Documentation identifiers are formatted correctly.
- The redundant `must_use` on a `Result`-returning API is removed.
- Path helper inputs use `Path` rather than `PathBuf` references; callers pass `as_deref()` so the change is type-correct rather than relying on nested coercion.
- Millisecond timestamps no longer truncate an `i128` nanosecond count into `i64`; they are assembled from seconds and millisecond remainder with saturating arithmetic.
- History errors are borrowed by the mapping helper.

### `nexus-ergonomics`

- `NextCommandState` derives `Default` with an explicit default variant.
- Next-command keeps its existing `f32` probability API; the intentional statistical `u32 -> f32` precision loss is isolated in one documented conversion helper instead of repeated at ranking call sites.
- The editor snapshot's independent boolean capability flags retain their shape under a local documented lint exception.
- Background PATH cache refresh borrows shared inputs at the call boundary and clones only for the spawned worker.
- History candidates borrow entries; boolean comparison and zero-sized map patterns are removed.
- Match-position indexes use checked/saturating `usize -> u32` conversion.
- Fuzzy-gap score conversion is bounded before conversion to `f32`.
- Option fallback and executable filtering use the current idioms requested by Clippy.

### `nexus-project-workspace`

- Documentation, boolean-to-integer conversion, timestamp conversion, Option fallback, clone assignment, and default-struct initialization findings are corrected.
- The activation probe remains a matrix of independent flags; only that specific struct keeps a documented `struct_excessive_bools` exception.

### `nexus-ai`

- OpenRouter documentation is formatted correctly.
- The structured-command parser no longer duplicates `Result`'s `must_use` contract.
- Markdown-fence fallback uses `map_or`.
- Credential-storage I/O error mapping borrows `std::io::Error`; the existing encrypted local credential format and permissions are unchanged.

### `nexus-ssh`

The supplied target log exposed the largest lint inventory here. The repair includes:

- readable duration constructors;
- borrowed host/forward/password-reference inputs where ownership is not required;
- checked packet/index/port conversions;
- boxed large service-command payload;
- explicit `must_use` for boolean result APIs whose return value matters;
- heap allocation for the 64 KiB transfer fingerprint buffer;
- set/Option/map idioms requested by Clippy;
- merged identical match arms and simplified connection filtering;
- direct hex formatting without `format!` collection;
- tri-state runtime rollback represented by a named enum instead of nested `Option<Option<_>>`;
- removal of an unused receiver from raw host-file parsing.

Thread entrypoints that intentionally take ownership and approximate transfer-rate telemetry use local documented lint exceptions instead of changing lifetime/concurrency semantics merely to satisfy style lints.

## 4. Important validation limitation

The supplied target Clippy run stopped while several crates still had hard errors. Therefore it cannot prove that every later crate in Cargo's graph, particularly `nexus-ui`, had reached its own Clippy phase. Iteration 86 repairs every diagnostic actually present in `it85compile.md` and adds a source contract for them, but a fresh full target-Mac `cargo clippy --workspace --all-targets --all-features -- -D warnings` is still authoritative for any diagnostics that were previously hidden behind those failures.

The Linux packaging host does not contain the pinned Rust toolchain, `cargo`, `rustfmt`, Clippy, `just`, `zsh`, or a macOS GPUI runtime. Native success is therefore not claimed here.

## 5. Target verification

Run from the repository root:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just run-ai-trace
```

If the first four gates pass, verify ordinary tab click, first→middle/middle→last/last→first drag, blank-titlebar window drag, and one Cactus request. If a fresh Clippy run exposes a crate that the supplied run never reached, preserve the complete output rather than truncating it so the next repair can be based on exact target evidence.
