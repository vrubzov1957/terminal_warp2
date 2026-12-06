# Iteration 146 report: libghostty-vt spike, engine seam and wrap-aware chunks

**Project:** Nexus Terminal · **Date:** 2026-12-07 · **Working document:** `docs/working/nexus-terminal-iteration-146-working.md`

## Status

**PARTIAL**

The `libghostty-vt` spike is a **go** for parsing/state: the 1.0.2 library links on macOS, builds
and runs on Linux, and the Windows static archive cross-links. Both engines now run one shared
conformance corpus, so the old "tested on Ghostty/macOS, broken on alacritty/Linux" failure mode is
visible instead of implicit. Remaining gaps: no Windows runtime, no x86_64 Linux Rust run (only
aarch64), no CI matrix yet (recorded as a follow-up comment), and no decision on the shrinking-resize viewport
anchor. The application still uses alacritty; nothing in the UI, SSH, Windows or store path was
migrated.

## What was done

1. `libghostty-vt` spike behind `libghostty-vt` — **done (spike)**. `crates/nexus-vt-ghostty`
   owns the only `unsafe` FFI: create/write/resize, plain text and exact viewport rows through the
   render-state iterator. The pinned 1.0.2 release is SHA256-verified; `scripts/prepare-libghostty-vt.sh`
   stages the macOS xcframework, the Windows `windows-gnu` static archive, or builds Linux from
   signed source with Zig 0.17.x. Ordinary builds never download or link it.
2. One canvas for the visible terminal — **verified already present**. Iteration 145's
   `render_terminal_viewport_scene_overlay` paints all visible prepared chunks in one pane-level
   paint pass; per-chunk views contribute layout only. Iteration 146 records the baseline and does
   not rewrite `pane.rs` geometry.
3. Hard breaks at 24-row chunk boundaries — **done for resident completed blocks**. `TimelineVirtualBlock`
   now stores optional logical ranges; completed blocks ≤4096 source rows pack whole wrap-chains
   (target 24 rows, max 96) and reflow joins a unit across the old row-24 boundary. Running, paged
   and large blocks keep the bounded uniform 24-row layout so paint never scans an unbounded store.
   Evidence: `pane.rs::logical_output_chunks`; tests `logical_chunks_do_not_split_a_soft_wrapped_line`
   and `large_or_running_output_keeps_uniform_chunk_ranges`.
4. Semantic actions instead of pointer clicks — **done**. `nexus_ui::dispatch_named_action` maps
   stable names to real actions (new/close/next/previous tab, duplicate, settings, side panel, AI,
   session launcher, cwd/repository filters, interrupt); `install_visual_test_actions` schedules
   them and `scripts/visual_test.py --action` exposes them. `--action new-tab` was verified on the
   real window.
5. Engine-neutral seam — **done**. `nexus-vt-engine` defines the narrow `VtEngine` trait and the
   one 8-case differential corpus. `GhosttyVt` and `nexus_session::SurfaceVtEngine` (over the
   shipping alacritty surface) implement it; `crates/nexus-vt-ghostty/tests/conformance.rs` runs
   the same cases against both. macOS and Linux aarch64 pass.
6. Cross-platform build readiness — **done as far as this host allows**. Verified: macOS prebuilt
   and source build; Linux x86_64 and aarch64 source builds, C link and container runtime; Windows
   x86_64 static link (PE32+). Not verified: Windows runtime, macOS x86_64 separately, Linux
   x86_64 Rust suite.
7. CI — **not added, recorded as a follow-up comment**. The repository still has only the manual macOS workflow
   even for the app. The per-OS staging and `cargo test -p nexus-vt-ghostty --features libghostty-vt`
   commands are comments in `.github/workflows/ci.yml`, `build.rs` and the prepare script.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-vt-ghostty/` | new | FFI bindings, `GhosttyVt` safe wrapper, `VtEngine` impl, pinned divergence test, conformance integration test |
| `crates/nexus-vt-ghostty/build.rs` | new | Feature-only linking; `ghostty-vt` on Unix, `ghostty-vt-static` on Windows; no C++ runtime |
| `crates/nexus-vt-engine/` | new | Neutral `VtEngine` trait and the single differential corpus |
| `crates/nexus-session/src/vt_engine.rs` | new | `SurfaceVtEngine` adapts the shipping alacritty surface to `VtEngine` |
| `crates/nexus-session/Cargo.toml`, `src/lib.rs` | modified | Export the adapter and depend on `nexus-vt-engine` |
| `scripts/prepare-libghostty-vt.sh` | new | macOS/Windows prebuilt staging, Linux Zig source build, `GHOSTTY_VT_LIB_DIR` override, safe build directory |
| `scripts/cargo-nexus.sh` | modified | `NEXUS_LIBGHOSTTY_VT=1` stages the library and exports `GHOSTTY_VT_LIB_DIR` |
| `crates/nexus-ui/src/actions.rs` | new code | `dispatch_named_action` for the harness |
| `crates/nexus-app/src/main.rs` | modified | `install_visual_test_actions` schedules named actions |
| `scripts/visual_test.py` | modified | `--action`, env wiring and manifest entries |
| `crates/nexus-ui/src/pane.rs` | modified | Logical chunk ranges, cached ranges, wrap-aware item mapping, tests |
| `.github/workflows/ci.yml`, `crates/nexus-vt-ghostty/build.rs`, `scripts/prepare-libghostty-vt.sh` | comments | Future per-OS CI job is documented, not enabled |
| `docs/adr/0039-libghostty-vt-spike-result-and-engine-seam.md` | new | Spike result, platform matrix, divergence and seam decision |
| `docs/working/nexus-terminal-iteration-146-working.md` | new | Iteration memory, decisions, evidence, cleanup |
| `CHANGELOG.md` | modified | Iteration-146 user-visible summary |

## Key decisions

- Use the signed 1.0.2 release artifacts; Linux has no prebuilt and is built from source with Zig 0.17.x — ADR-0039: `docs/adr/0039-libghostty-vt-spike-result-and-engine-seam.md`.
- Put the shared contract and corpus in `nexus-vt-engine`, implement it for both engines, and keep the application on alacritty — ADR-0039.
- Do not link `-lc++`: the default archive bundles simdutf and its static pkg-config has an empty `Libs.private`; verified with a static C hello on macOS and Linux.
- Keep logical chunk packing limited to resident completed blocks ≤4096 rows; running/paged/large blocks retain the bounded uniform layout — ADR-0036 and the iteration working document.
- Drive the visual harness through real actions, never synthetic pointer coordinates — ADR-0038.
- Do not add GitHub Actions in this iteration; record the exact future job as a comment — ADR-0039.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `cargo fmt --all -- --check` | passed | No formatting drift |
| `scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` | passed | Workspace clean |
| `scripts/cargo-nexus.sh clippy -p nexus-app --all-targets --features visual-test-capture -- -D warnings` | passed | Harness feature clean |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh clippy -p nexus-vt-ghostty --all-targets --features libghostty-vt -- -D warnings` | passed | FFI crate clean |
| `scripts/cargo-nexus.sh test --workspace` | passed | 66 test binaries/suites, 0 failures (231 `nexus-ui` tests included) |
| `python3 scripts/static-validate.py` | passed | 105707 files, workspace manifest `da5247481c1a` |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt` | passed | 1 divergence + shared 8-case conformance, 0 failures on macOS |
| `zig build --prefix /usr --system <deps> -Doptimize=ReleaseFast -Dcpu=baseline [-Dtarget=…]` (macOS, x86_64 Linux, aarch64 Linux) | passed | Static archive + headers produced; macOS needed a non-symlinked build path |
| Linux x86_64 C hello in Debian via Docker/qemu | passed | Printed `ghostty hello ok` |
| Linux aarch64 Rust tests in `rust:1.99.1-bookworm` | passed | Divergence + shared conformance, 0 failures |
| Windows x86_64 cross-link with `zig cc -target x86_64-windows-gnu -DGHOSTTY_STATIC` | passed | PE32+ executable from `ghostty-vt-static.lib` |
| `scripts/visual-test.sh --out /tmp/nexus-visual-146-actions --action new-tab` | passed | Real window shows two tabs |
| `scripts/visual-test.sh --out /tmp/nexus-visual-146-wrap-final --command 'yes WRAP \| head -c 3000' --resize 640x480 --resize-after 10` | passed | Wrapped block visible after resize at `/tmp/nexus-visual-146-wrap-final/resized.png` |

**Fixed errors and their regression tests** (test failed before the fix):
- Chunk boundaries split a soft-wrapped unit — `pane::tests::logical_chunks_do_not_split_a_soft_wrapped_line` now asserts the reflowed owning chunk contains `line-22line-23line-24line-25`; the old row-24 layout fails it.
- Cached chunk ranges went stale in the anchor tests after direct test-only output replacement — the two tests now call `rebuild_output_chunks()`, matching the production update path.

## Commands

```bash
# normal gates
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py

# Ghostty spike (macOS/Linux; stages the library first)
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt

# engine conformance only
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt \
  --test conformance

# visual harness
scripts/visual-test.sh --out /tmp/nexus-visual --action new-tab
scripts/visual-test.sh --out /tmp/nexus-visual --command 'yes WRAP | head -c 3000' \
  --resize 640x480 --resize-after 10
```

**Manual verification:**
1. `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt` passes on macOS.
2. The same suite passes in an aarch64 Linux container with `GHOSTTY_VT_LIB_DIR` pointing at a Zig-built archive.
3. Run a long soft-wrapped line in a completed block, then resize narrower; the block reflows without a hard break at the old 24-row boundary.
4. `--action new-tab` opens a second tab in the captured frame; no pointer coordinates are used.
5. A normal build with no `NEXUS_LIBGHOSTTY_VT` and no feature never touches the Ghostty library.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Windows runtime test | No Windows host; only the static link was cross-verified | `docs/adr/0039-...md` platform matrix |
| Linux x86_64 Rust conformance | The available container was aarch64; x86_64 was validated by the C link/runtime only | same |
| CI matrix for the spike | The repository has no GitHub Actions for the app yet; user asked for a follow-up comment first | `.github/workflows/ci.yml` comment |
| Engine selection switch | Deliberately out of scope; the app still uses alacritty directly | `crates/nexus-session/src/vt_engine.rs` |
| Shrinking-resize viewport anchor | Ghostty and alacritty differ; the test pins it, the choice belongs to the migration | `shrinking_resize_viewport_anchor_differs`, ADR 0039 |
| Logical chunk packing >4096 rows / paged blocks | Paint must not scan an unbounded store; these keep 24-row ranges | `pane.rs::logical_output_chunks` |
| Full UI/render/selection/scrollback migration to Ghostty | Not a spike goal | ADR 0039 |

## Notes for the next iteration

- Decide the shrinking-resize viewport anchor before any renderer work; it changes what the user sees.
- When CI is introduced, add the per-OS matrix and run the shared corpus on macOS, Linux x86_64 and Windows; the corpus is the gate, not the presence of a successful build.
- Consider persisting wrap-chain metadata per stored chunk so logical packing can be extended beyond resident ≤4096-row blocks without a paint-time scan.
- Keep the trait narrow until a migration design exists; expanding it early will recreate the coupling the seam is meant to prevent.
