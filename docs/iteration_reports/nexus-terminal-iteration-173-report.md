# Iteration 173 report: block menu toggle, composer inset, split chrome, SSH probe and build identity

**Project:** Nexus Terminal · **Date:** 2026-12-14 · **Working document:**
`docs/working/nexus-terminal-iteration-173-working.md`

## Status

**SUCCESS**

All five findings are implemented and verified on macOS with a real visual run and on the Windows
bench with the Windows test suite and a freshly packaged portable build. macOS behaviour is kept;
the direct SSH path is selected by client capability, not by host OS. No GitHub Actions run was
used; the build identity is stamped by the same packaging scripts that CI calls.

## Findings and status

| # | Finding | Status | Evidence |
|---|---|---|---|
| 1 | The block header three-dot button re-opens the menu on the second click instead of closing it | done | both block-header toggles record the dismissing click (`block_menu_click_is_dismissal`, 2 pt tolerance, 400 ms) and consume it once in `block_menu_toggle_was_dismissal`; `tmp/visual-menu8`: three clicks on ⋮ produce open (`app-0010`) → closed (`app-0012`) → open (`app-0014`) |
| 2 | In pixel scrolling the terminal viewport stops a few pixels above the composer instead of touching its edge | done | `TIMELINE_BOTTOM_AIR_ROWS = 0.0`; `tmp/measure_bottom.py` on line mode (`tmp/visual-bottom-line/initial.png`) measures 18 px = the whole-row remainder (9 pt), and smooth mode (`tmp/visual-bottom-smooth/initial.png`) measures 6 px = the descender (3 pt), with no blank air band |
| 3 | During a split/open animation the pane header recomputes ellipsized title/path text per frame | done | `freeze_pane_header_widths` freezes the settled leaf width for every pane; `layout_width = frozen` during motion and ellipsis is gated off while frozen; `tmp/split-trace6` shows `layout=461.5` on all 42 header renders and header crops at 5.08/5.20/5.35/5.60/6.60 s are pixel-identical (`magick compare` AE=0); ADR-0094 |
| 4 | Windows still shows “OpenSSH client not found” on the hosts screen although `ssh` works in the shell | done | `ConnectionBroker` starts in direct mode (`multiplexed = false`), `Capabilities` probes the client even if broker startup fails, only `unable to locate` renders the install advice, and SFTP/remote-file errors say multiplexing is required; Windows bench `cargo-nexus.sh test -p nexus-ssh`: 31 passed, including `windows_broker_starts_without_control_master` and `windows_explicit_candidates_resolve_an_installed_openssh_client`; ADR-0092 |
| 5 | The About screen carries only Application/Version/UI runtime/VT engine | done | `nexus-ui/build.rs` emits commit, dirty marker, timestamp, form, profile, target and features; `build_info.rs` exposes them; About shows Build/Built/Profile/Modules/Package plus existing rows (`tmp/visual-about1/about.png`); all three packaging scripts stamp `NEXUS_BUILD_TIMESTAMP` and `NEXUS_BUILD_FORM`; ADR-0093 |

## What was done

1. **Block menu dismissal guard — done.** The deferred dismiss layer covers the block header and
   closes the menu on mouse-down, so the click that follows reached the ⋮ button with an empty
   `open_block_menu` and re-opened it. `dismiss_block_menu` now stores the closed block id, the
   pointer position and an `Instant`. `block_menu_click_is_dismissal` accepts the same block,
   position within 2 pt and time within 400 ms; `block_menu_toggle_was_dismissal` consumes the
   record once. Both renderers were fixed: the transcript header (`block-menu-toggle`) and the
   virtual Blocks timeline header (`virtual-block-menu-*`), which was the one active in the
   reproducing layout. Temporary trace logging was removed.
2. **Composer bottom inset — done.** `TIMELINE_BOTTOM_AIR_ROWS` is `0.0` (clamped with
   `max(0.0)`) instead of reserving a half-row band above the composer. Line mode keeps its
   whole-row remainder so glyphs stay on the terminal row grid; smooth mode leaves only the text
   descender above the composer border.
3. **Split header freeze — done.** `freeze_pane_header_widths` reads `layout_leaf_rects` from the
   post-mutation split tree (live `pane_bounds` only as fallback), so every pane freezes the width
   it will have after the motion. During the motion `layout_width` is the frozen width, not
   `max(frozen, live)`, and `text_ellipsis` / `text_ellipsis_start` are disabled while frozen so
   GPUI does not re-measure text on every frame. At settle the same width drives the normal
   truncated layout, so the state chosen for the motion equals the settle state.
4. **Direct OpenSSH sessions and advisory probe — done.** `ConnectionBroker::new` no longer aborts
   when `capabilities.control_master` is false; it records `multiplexed = false` and serves panes
   through `direct_terminal_spec`: `ssh -tt`, no `-S`, no `BatchMode`, with port, identity, jump
   host, host-key policy and timeout options repeated from the config (`direct_client_args`).
   `ServiceCommand::Capabilities` probes `discover_openssh` directly if the broker failed, and the
   UI toast only suggests installing OpenSSH for `unable to locate`. Remote-file requests on a
   direct-only client return `missing_connection_error` explaining that multiplexing is required.
   Multiplexed macOS/Linux behaviour is unchanged.
5. **Build identity — done.** `crates/nexus-ui/build.rs` emits `NEXUS_BUILD_COMMIT`,
   `NEXUS_BUILD_DIRTY`, `NEXUS_BUILD_TIMESTAMP`, `NEXUS_BUILD_FORM`, `NEXUS_BUILD_PROFILE`,
   `NEXUS_BUILD_TARGET` and `NEXUS_BUILD_FEATURES`, and re-runs when packaging overrides change.
   `build_info.rs` formats the commit (with `· modified`), profile + target, readable module list
   (`core` when none) and package form. The About page renders Build, Built, Profile, Modules and
   Package rows and the settings search finds them. `package-macos.sh`, `package-windows.sh` and
   `package-linux.sh` export the UTC timestamp and package form before building; the release
   workflow calls those scripts, so CI produces the same fields without a separate code path.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ui/src/pane.rs` | modified | same-click menu dismissal guard on both ⋮ toggles; `TIMELINE_BOTTOM_AIR_ROWS = 0.0` |
| `crates/nexus-ui/src/workspace.rs` | modified | settled-width header freeze, frozen-layout truncation gating, OpenSSH toast split, About rows and search entries |
| `crates/nexus-ui/build.rs` | new | compile-time build identity env emission |
| `crates/nexus-ui/src/build_info.rs` | new | `BuildInfo`, labels, package-form fallback and unit tests |
| `crates/nexus-ui/Cargo.toml` | modified | `time` build dependency |
| `crates/nexus-ui/src/lib.rs` | modified | expose `build_info` |
| `crates/nexus-ssh/src/openssh.rs` | modified | direct `terminal_spec_for`, `direct_client_args`, `multiplexed()`, `direct_terminal_spec`, broker start without ControlMaster, tests |
| `crates/nexus-ssh/src/service.rs` | modified | direct `OpenTerminal`, independent capability probe, `missing_connection_error` |
| `scripts/package-macos.sh`, `scripts/package-linux.sh`, `scripts/package-windows.sh` | modified | export `NEXUS_BUILD_TIMESTAMP` and `NEXUS_BUILD_FORM` |
| `scripts/static-validate.py` | modified | iteration-173 contract markers (both toggles, bottom air, header freeze, SSH paths, build info) |
| `CHANGELOG.md` | modified | iteration-173 entry |
| `docs/adr/0092-direct-openssh-sessions-without-controlmaster.md` | new | direct SSH session decision |
| `docs/adr/0093-build-identity-is-stamped-at-package-time.md` | new | build identity decision |
| `docs/adr/0094-pane-header-freezes-one-state-per-motion.md` | new | pane header motion decision |
| `docs/working/nexus-terminal-iteration-173-working.md` | new | iteration memory and evidence |
| `docs/iteration_reports/nexus-terminal-iteration-173-report.md` | new | this report |

## Key decisions

- **Dismissal is attributed to its click, not to a cooldown.** The record stores block id, position
  within sub-pixel tolerance and a 400 ms window, and is single-use; a real later click at the same
  pixel still opens the menu. Both header renderers share the guard.
- **Simultaneous motion and text truncation do not mix.** The header picks its state from the
  settled width once and clips during the motion; truncation runs only after settle (ADR-0094).
- **Multiplexing is an optimisation, not a prerequisite.** Any OpenSSH client can open a direct
  terminal; only features that need a shared master (SFTP, remote edit, forwards) require it
  (ADR-0092).
- **Packaging owns the time and form, cargo owns the rest.** Commit, profile, target and features
  come from the build environment; the timestamp and package form are stamped by the packaging
  scripts so reused target directories do not show stale build dates (ADR-0093).
- The approved 6 pt block-header band and its insets were not changed in this iteration.

## Verification

| Check | Result | Details |
|---|---|---|
| `./scripts/check.sh` | passed | `tmp/check-173b.log` → `CHECK=0`; 1099 tests passed across 87 suites, 0 failed; includes fmt, workspace check, clippy `-D warnings`, workspace tests and static validation |
| `cargo test -p nexus-ssh` (macOS) | passed | 31 tests |
| `cargo-nexus.sh test -p nexus-ssh` (Windows bench) | passed | 31 passed, 0 failed, including `windows_broker_starts_without_control_master`; `tmp/nexus-ssh-win-173.log` |
| Block menu toggle visual | passed | `tmp/visual-menu8`: open → closed → open on three ⋮ clicks |
| Composer inset measurement | passed | line 18 px (row remainder), smooth 6 px (descender only) |
| Split header freeze | passed | `tmp/split-trace6`: `layout=461.5` on 42 renders; header crops pixel-identical (AE=0) |
| About page capture | passed | `tmp/visual-about1/about.png`: Build `bc84767d54a2 · modified`, Built `2026-12-14 14:46 UTC`, Profile `debug · aarch64-apple-darwin`, Modules `core`, Package `development binary` |
| macOS package | passed | `scripts/package-macos.sh` + verification: `MACPKG=0`, 22 checks, `dist/Nexus-Terminal-macos-unsigned.zip` = 43,141,214 bytes, SHA-256 `69185472…b2a53` (`tmp/package-mac-173.log`); packaged binary embeds `2026-12-14 15:31 UTC` and `macOS app bundle`; bundled `nexus --version` → `nexus 0.1.159` |
| Windows package | passed | `scripts/package-windows.sh` + verification on the bench: 19 checks, `dist/Nexus-Terminal-windows-portable.zip` = 42,368,929 bytes, SHA-256 `2d125049…917391` (`tmp/package-win-173.log`); packaged binary embeds `2026-12-14 15:25 UTC` and `Windows portable folder`; `nexus.exe --version` → `nexus 0.1.159`, `nexus.exe hosts list` works |

**Pre-existing errors:** none. The first gate run (`tmp/check-173.log`) stopped at clippy in new
`nexus-ssh` code (doc-markdown on `ControlMaster`, needless pass-by-value of the connection welcome
bytes); fixed by backticking the doc mentions and taking `&[u8]`, then the gate was rerun.

**Regression tests added or extended:**

- `direct_session_has_no_control_socket_and_keeps_password_auth`
- `multiplexed_session_attaches_to_the_master_socket`
- `windows_broker_starts_without_control_master` (Windows only)
- `build_info` unit tests: `modules_are_readable_sorted_and_never_empty`,
  `commit_label_marks_a_modified_checkout`, `profile_label_joins_the_target_when_known`,
  `stamped_package_form_wins_and_blank_falls_back`

## Limits and notes

- Remote file browsing, remote edit and forwards on a direct-only OpenSSH client (Windows) report
  that a ControlMaster-capable client is required; terminal sessions work directly.
- The Windows package was built on the bench from the local working tree (including the unpushed
  licence commit and iteration-173 changes) with the same packaging script CI calls; no GitHub
  Actions run was triggered.
- Visual evidence lives under ignored `tmp/` directories and is not committed.
