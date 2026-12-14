# Working document: iteration 173 — block menu toggle, bottom inset, split chrome, SSH probe and build identity

> Document status: complete
> Started: 2026-12-14 · Last updated: 2026-12-14
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

The user reviewed the current build and supplied five findings. The Windows bench and the Linux
test server are available for measurements and the Windows package build, but no host names,
addresses or account names belong in tracked files. Each item gets a measurable acceptance
criterion; nothing may be reported as done without evidence.

| # | Task item | Acceptance criterion (verifiable) | State |
|---|---|---|---|
| 1 | The block header three-dot button re-opens the menu on the second click instead of closing it | Clicking ⋮ with the menu open leaves it closed; clicking again opens it | done — both block-header toggles consume the same-click dismissal; `tmp/visual-menu8`: open → closed → open across three clicks |
| 2 | In pixel scrolling the terminal viewport stops a few pixels above the composer instead of touching its edge | The last timeline row reaches the composer border; no blank `list_bottom_air` band remains in either scroll mode | done — `TIMELINE_BOTTOM_AIR_ROWS = 0.0`; measured 18 px line-mode row remainder, 6 px smooth-mode descender only (`tmp/measure_bottom.py`) |
| 3 | During a split/open animation the pane header recomputes ellipsized title/path text per frame, which stutters, and only at settle does it show the narrow (name-only) state | The header layout width and the displayed title/path state are fixed once per geometry motion; no text truncation runs in the per-frame render path; the settle state equals the state chosen for the motion | done — settled leaf width frozen; ellipsis gated off during motion; `tmp/split-trace6` shows `layout=461.5` on all 42 renders and identical header crops (AE=0) |
| 4 | Windows still shows “OpenSSH client not found” on the hosts screen although `ssh` works in the shell | The advisory probe reports the installed client on Windows and no “not found / install OpenSSH” toast appears when a working client exists | done — broker starts in direct mode, probe is independent of multiplexing, toast distinguishes missing client from broker failure; Windows tests pass |
| 5 | The About screen carries only Application/Version/UI runtime/VT engine | About shows build date, commit, profile, target, enabled modules and package form, produced by both manual packaging scripts and CI without a GitHub run | done — `nexus-ui/build.rs` + `build_info`; `tmp/visual-about1/about.png` shows Build/Built/Profile/Modules/Package rows |

## 2. Initial repository state

- Branch `main` at `8142409` (iteration 172 documentation follow-up).
- Working tree clean at the start; no untracked files apart from ignored `tmp/` evidence.
- Baseline gates from iteration 172: `tmp/check-172e.log` → `CHECK=0`, 1093 tests, 0 failed.
- User evidence for item 2: `tmp/nex_bottom1.png`.

## 3. Code map

| File / module | Responsibility | What changes | What to verify |
|---|---|---|---|
| `crates/nexus-ui/src/pane.rs` (`block-menu-toggle` click) | ⋮ opens/closes the per-block action menu | the dismiss layer closes the menu on mouse-down, then the hit-tested `on_click` re-opens it; the toggle must treat that click as a close | two clicks in one visual run |
| `crates/nexus-ui/src/pane.rs` (`list_bottom_air`, `render_legacy_timeline`) | blank band between the timeline and the composer | remove the air band, keep the whole-row remainder in line mode | pixel measurement of `tmp/*/after.png` |
| `crates/nexus-ui/src/workspace.rs` (`render_pane_header`, `freeze_pane_header_widths`, `render_pane_card`) | pane chrome during split/close motions | one width-driven state per motion; no per-frame `text_ellipsis` measurement | split animation capture + header render telemetry |
| `crates/nexus-ssh/src/openssh.rs` (`discover_openssh`, `ConnectionBroker::new`) | OpenSSH discovery and broker startup | discovery must not be gated by ControlMaster support; Windows without multiplexing must still report the client | `cargo test -p nexus-ssh` on the bench + advisory toast check |
| `crates/nexus-ssh/src/service.rs` (`Capabilities`) | advisory probe worker | return the client capabilities even when the broker is in direct mode | unit/integration test |
| `crates/nexus-ui/build.rs`, `crates/nexus-ui/src/build_info.rs` | compile-time build identity | emit timestamp/commit/target/profile/modules | unit tests + About capture |
| `crates/nexus-ui/src/workspace.rs` (About section) | settings About page | render the build identity rows | settings capture |
| `scripts/package-*.sh`, `.github/workflows/release.yml` | package builds | pass a single build timestamp into the compile | package log shows the stamped value |

## 4. Hypotheses and checks

| # | Question | Method | Result | Conclusion |
|---|---|---|---|---|
| H1 | Why does the second ⋮ click open again? | Read the toggle handler and the deferred dismiss layer | the layer closes the menu on mouse-down; the following click reaches the toggle, whose `open_block_menu` is already `None`, so it opens | the toggle needs a same-click dismissal guard |
| H2 | Where does the bottom gap come from? | Read the timeline container padding and measure `tmp/nex_bottom1.png` | `pb(list_bottom_air)` reserves half a row (min 4 pt) above the composer in both modes | remove the band, keep row quantisation in line mode |
| H3 | Which header width drives the per-frame text layout? | Read `render_pane_header` + `freeze_pane_header_widths` and instrumented a split with `NEXUS_SPLIT_TRACE` | `tmp/split-trace3/application.log`: the shrinking pane froze at its **pre-motion** width (938) while its live card fell to 467, so the fit kept the wide chip/path state and snapped to the narrow one at settle; the new pane froze at its settled width | the frozen width must come from the settled leaf rect, and the motion must not truncate text per frame |
| H4 | Why does the Windows advisory still fail after the candidate fix? | Trace `SshService::capabilities` → `ConnectionBroker::new` | the broker bails with “does not support ControlMaster” on Windows (`cfg!(unix)` gate), so the worker answers “SSH runtime is unavailable”; the toast formats that as “install OpenSSH” | probe the client independently of the broker and support a direct (non-multiplexed) connection on Windows |
| H6 | Why does the second ⋮ click not close the menu? | Read the toggle + deferred dismiss layer | the layer closes on mouse-down; the following click reaches the toggle, whose state is already empty, so it opens again | keep the dismissal of the current click and consume it in the toggle |
| H7 | Where exactly does the split header change state? | `tmp/split-trace4`: the fit was already settled (461.5) but `layout` still tracked the live card (938 → 461) | the title/path flex row reflowed on every frame and the ellipsis re-ran per frame | lay the header out at the frozen width and skip truncation during the motion |
| H5 | What data can the About page show in any build? | Check available build inputs | only `CARGO_PKG_VERSION` today; a build script can emit timestamp, commit, target, profile and the enabled feature set | add `nexus-ui/build.rs` + `build_info` module |

## 5. Work plan

- [x] Step 1 — Reproduce the ⋮ toggle regression in a visual run; keep the menu closed on the second click.
- [x] Step 2 — Remove the blank band above the composer; verify both scroll modes.
- [x] Step 3 — Make the pane header a single width state per motion with no per-frame text measurement.
- [x] Step 4 — Fix the Windows OpenSSH advisory (independent probe, direct connection path).
- [x] Step 5 — Add the build identity module and extend the About page.
- [x] Step 6 — Gates, docs, packages and report.

## 6. Decisions, risks, must-not-break

- macOS behaviour must not regress: platform branches stay explicit; the direct SSH path is chosen by
  capability, not by the host OS name.
- The user approved the current 6 pt block-header band; do not touch block insets in this iteration.
- The split motion contract from ADR-0090/Rex (content reflows once, chrome settles once) stays; the
  fix removes per-frame text work without reintroducing per-frame chip popping.

## 7. Open questions

- None yet.

## 8. Verification log

| Command | Result | Note |
|---|---|---|
| `git status` at start | passed | clean at `8142409` |
| `cargo test -p nexus-ssh` (macOS) | passed | 31 tests, including direct/multiplexed spec tests |
| `cargo fmt --all -- --check` | passed | |
| `python3 scripts/static-validate.py` | passed | iteration-173 contract markers include both block-menu toggles |
| `tmp/visual-menu8` | passed | three ⋮ clicks: menu open (frame `app-0010`), closed (`app-0012`), open again (`app-0014`) |
| `tmp/visual-about1` | passed | About page shows Application/Version/Build/Built/Profile/Modules/Package/UI runtime/VT engine |
| `tmp/check-173.log` | failed | clippy doc-markdown + needless-pass-by-value in `openssh.rs`; fixed (`&[u8]` welcome, backticks) |
| `cargo-nexus.sh test -p nexus-ssh` (Windows bench) | passed | 31 passed, 0 failed, including `windows_explicit_candidates_resolve_an_installed_openssh_client` and `windows_broker_starts_without_control_master`; log `tmp/nexus-ssh-win-173.log` |
| `scripts/check.sh` (final) | passed | `tmp/check-173b.log`: `CHECK=0`, 87 test suites, 1099 passed, 0 failed; static validation passed (93064 files) |
| `scripts/package-macos.sh` | passed | `MACPKG=0`, 22 checks, `dist/Nexus-Terminal-macos-unsigned.zip` 43,141,214 bytes, SHA-256 `69185472…b2a53`; binary embeds `2026-12-14 15:31 UTC` + `macOS app bundle` (`tmp/package-mac-173.log`) |
| `scripts/package-windows.sh` (bench) | passed | `[verify-package] OK`, 19 checks, `dist/Nexus-Terminal-windows-portable.zip` 42,368,929 bytes, SHA-256 `2d125049…917391`; binary embeds `2026-12-14 15:25 UTC` + `Windows portable folder`, `nexus.exe --version` 0.1.159 (`tmp/package-win-173.log`) |
| `python3 scripts/static-validate.py` (post-gate) | passed | Static validation passed: 121367 files; workspace manifest b9ab51609678 |

## 9. Step log

| Date | Step | Result | Next |
|---|---|---|---|
| 2026-12-14 | Intake and code map | done | instrument the header motion (H3) |
| 2026-12-14 | Reproduced the split header width sequence | `tmp/split-trace3`: 44 header renders, fit frozen from pre-motion width | change the freeze source and gate truncation |
| 2026-12-14 | Block menu guard, composer-air removal, direct SSH session, build identity | code written, unit tests pending | build and capture |
| 2026-12-14 | Split header freeze verified | `tmp/split-trace6`: `layout=461.5` on all 42 renders; header crops at 5.08/5.20/5.35/5.60/6.60 s are pixel-identical (AE=0) | write ADR-0094 |
| 2026-12-14 | Bottom inset measured | line mode: last glyph 18 px above the border (row remainder); smooth: 6 px (descender only), `tmp/visual-bottom-line`, `tmp/visual-bottom-smooth` | capture with the settings run |
| 2026-12-14 | Block menu click evidence | `tmp/visual-menu3`: second click logs `dismiss open=true` then no re-open; the visual harness window went stale afterwards (failed CGWindow probe, occluded self-captures) | repeat with an activated window |
| 2026-12-14 | Second block header toggle found | The Blocks timeline uses `render_timeline_virtual_block_header`; its ⋮ (`virtual-block-menu-*`) also needed the dismissal guard | guard both toggles, remove temporary trace |
| 2026-12-14 | Block menu verified | `tmp/visual-menu8` activated run: frames show menu open after click 1, closed after click 2, open after click 3 | evidence recorded |
| 2026-12-14 | About capture | `tmp/visual-about1/about.png`: Build `bc84767d54a2 · modified`, Built `2026-12-14 14:46 UTC`, Profile `debug · aarch64-apple-darwin`, Modules `core`, Package `development binary` | package builds stamp form/timestamp |
| 2026-12-14 | Clippy fixes | `openssh.rs`: backticked `ControlMaster`, `terminal_spec_for` takes `connection_welcome: &[u8]` | rerun gate |
