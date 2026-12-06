# ADR 0039 — libghostty-vt spike result, platform matrix and the engine-neutral seam

**Status:** Accepted for iteration 146
**Date:** 2026-12-07
**Related:** ADR 0037, `crates/nexus-vt-ghostty`, `crates/nexus-vt-engine`, `scripts/prepare-libghostty-vt.sh`

## Context

Iteration 145 scheduled a `libghostty-vt` spike for iteration 146: prove parsing/state parity behind
a feature flag, without migrating the UI, SSH, Windows or the durable output store. The spike had
to answer two questions:

1. Can the published 1.0.2 library be linked on the platforms Nexus targets, without a local Zig
   toolchain being mandatory for ordinary builds?
2. Does Ghostty parse the same VT corpus as the shipping `alacritty_terminal`-backed
   `TerminalSurfaceHandle`, and where does it differ?

A third question emerged during review: the application has no engine-selection layer at all.
`TerminalSurfaceHandle` is a concrete alacritty wrapper used directly everywhere. Adding a
platform/feature switch before a shared contract existed would repeat a known failure mode:
implement and test on Ghostty/macOS, then discover the alacritty/Linux path or a Windows detail was
never exercised. The spike therefore also had to establish the seam that makes that drift visible.

## Decision

### 1. Artifact strategy

`libghostty-vt` 1.0.2 is consumed exactly as published:

| Target | Artifact | How Nexus gets it |
|---|---|---|
| macOS arm64 + x86_64 | `ghostty-vt-1.0.2.xcframework.zip` (universal static archive + headers) | `scripts/prepare-libghostty-vt.sh`, SHA256-verified |
| Windows x86_64 / aarch64 | `ghostty-vt-1.0.2-<arch>-windows-gnu.zip` (`ghostty-vt-static.lib` + headers) | same script, SHA256-verified |
| Linux x86_64 / aarch64 | no prebuilt exists | source + deps tarballs, `zig build` with Zig 0.17.x |

`GHOSTTY_VT_LIB_DIR` overrides staging on any platform and is the CI hand-off point. The library is
linked only with the `libghostty-vt` feature; no normal workspace build downloads or links it.
The default 1.0.2 build bundles simdutf, so the static archive has no C++ runtime dependency; the
spike deliberately does not link `-lc++`. A future `-fsys=simdutf` build would need it.

### 2. FFI surface

`nexus-vt-ghostty` owns the only `unsafe` FFI in the workspace. It exposes create/write/resize,
plain text and viewport lines. The viewport is read through the render-state row iterator, not the
plain formatter: the formatter includes scrollback and trims trailing blanks, which makes exact
screen comparison meaningless. Wide-cell spacer tails/heads are skipped through
`ghostty_cell_get(WIDE)` so a wide glyph occupies one Rust string position, matching the shipping
surface's `StyledLine` text.

### 3. Engine-neutral seam

A new `nexus-vt-engine` crate defines the narrow contract and the one differential corpus:

```rust
pub trait VtEngine {
    type Error: std::error::Error + Send + Sync + 'static;
    fn write(&mut self, bytes: &[u8]);
    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), Self::Error>;
    fn columns(&self) -> u16;
    fn rows(&self) -> u16;
    fn viewport_lines(&self) -> Result<Vec<String>, Self::Error>;
}
```

- `GhosttyVt` implements it directly.
- `nexus_session::SurfaceVtEngine` adapts the shipping `TerminalSurfaceHandle` (including
  `frame_for_viewport`) to the same trait.
- `nexus_vt_engine::conformance` contains the single 8-case corpus: plain text, soft wrap, wide
  cells, `CR` progress, scroll, scroll region, cursor/erase and a growing resize.
- `crates/nexus-vt-ghostty/tests/conformance.rs` runs the corpus against both engines.

The trait stops at parsing/state. Rendering, selection, scrollback persistence, PTY ownership and
the application's engine selection stay outside it. The application continues to use alacritty
directly; the trait is a testable seam, not a runtime switch.

### 4. CI

No GitHub Actions job was added in this iteration. The repository still runs only the manual
macOS workflow even for the application, and the user asked to record the future job as a comment
first. The exact job is documented as a TODO in `.github/workflows/ci.yml`, `build.rs` and
`scripts/prepare-libghostty-vt.sh`: a per-OS matrix that stages the library (or sets
`GHOSTTY_VT_LIB_DIR`) and runs `cargo test -p nexus-vt-ghostty --features libghostty-vt`.

## Platform matrix

| Target | Build | Link | Rust conformance | Runtime |
|---|---|---|---|---|
| macOS arm64 | prebuilt + source | yes | **passed** | **passed** |
| macOS x86_64 | universal prebuilt | not separately run | not separately run | not separately run |
| Linux x86_64 | source (`-Dtarget=x86_64-linux-gnu`) | yes | not run (only aarch64) | **C hello passed** in Debian via qemu |
| Linux aarch64 | source (`-Dtarget=aarch64-linux-gnu`) | yes | **passed** in `rust:1.99.1-bookworm` | **C hello passed** in Debian |
| Windows x86_64 | prebuilt static archive | yes (`zig cc`, PE32+) | not run | not run |
| Windows aarch64 | same zip layout | not separately run | not run | not run |

The Windows C link needed `-DGHOSTTY_STATIC` for the header's `dllimport` declaration; Rust does
not include the header, so `build.rs` only needs `static=ghostty-vt-static`, which was verified.

## Known divergence

Shrinking the grid below an already-wrapped logical line keeps the cursor viewport in alacritty but
scrolls the tail into view in Ghostty. The corpus does not hide it: the parity test deliberately
does not shrink below a wrapped line, and `shrinking_resize_viewport_anchor_differs` pins the
difference. Nexus currently hides it from users by reflowing stored rows at read time
(ADR 0036). A migration must choose one viewport anchor and apply it in both engines; this ADR
does not decide that.

A second, smaller difference is trailing blank rows: Ghostty and the surface represent the empty
area below the cursor differently. The corpus normalizes only trailing empty rows, never interior
ones, so content and cursor-position differences still fail.

## Consequences

- The spike is a **go** for detailed migration planning on parsing/state, with one known viewport
  anchor decision.
- The shared corpus is the anti-drift gate. It is only a real gate once CI runs it on each target;
  until then it is a local check and must be run manually before touching either backend.
- Linux has no prebuilt and needs Zig 0.17.x at staging time; the produced archive is self-contained
  and links with the system C runtime. macOS/Windows consumers do not need Zig.
- The default static archive does not require the C++ runtime; do not copy old `-lc++` advice into
  the migration unless the build switches to system simdutf.
- Normal workspace builds, tests, clippy and the release app are unaffected by the feature.

## Open questions

1. Which viewport anchor should the migration preserve on shrinking resize?
2. When CI exists, should the Windows job use `windows-gnu` (matching the published prebuilt) or
   build from source for `windows-msvc`?
3. Should the final engine own scrollback, or keep the current external durable store and reflow?
