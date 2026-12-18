# Nexus Terminal — Iteration 176 Report

## Status

**PARTIAL**

All six task items have been implemented and verified: the OSC 52 dialog, horizontal scrolling and Git Review focus, `+N`/`-N` counters in file headers, the remote daemon session, and Tab suggestions on the remote side. The status is PARTIAL because the user observed slight jitter during Git Review scrolling that was neither reproduced nor fixed in this iteration, and the full gates (`scripts/check.sh`: clippy and full run) were not executed — only builds and targeted tests were run.

## What was done

1. **OSC 52.** The confirmation dialog was rewritten as a true modal: its own background, buttons with backgrounds, preview truncation, a `clipboard_focus` focus handle, `occlude`, key interception (Escape — deny, Enter — allow, all other keys swallowed), and focus return to the terminal.
2. **Git Review — scrolling.** A single wheel handler controls both axes: horizontal offset via a custom `ScrollHandle`, vertical via the list's `base_handle`. The gesture is locked to one axis, so there is no diagonal scrolling and no tick is applied twice. The `overflow_x_scrollbar()` container from gpui-component was replaced because it did not scroll at all.
3. **Git Review — focus.** A transparent surface over the list captures clicks and focuses the review panel; Escape closes the review and returns focus to the terminal.
4. **Git Review — counters.** Green `+N` and red `-N` for the file itself are placed immediately after the file name (previously they were pushed outside the visible area by the `flex_1` spacer).
5. **Remote daemon session.** The remoteness flag is taken from the backend (`is_remote()`), not from `PaneKind::Ssh`; a new remote session starts in the server's home directory (the `/` cwd cause was fixed); the tab, pane title, and session switcher show the host, and remote sessions are grouped under their host.
6. **Tab on remote sessions.** With verified integration, the host-side protocol (`line-clear`/`line-report`) works with buffer mirroring; otherwise a raw Tab is forwarded to the remote PTY. The local file-system selector no longer opens on a remote pane. Standard bash/zsh integrations bind `\e\C-_` and report `platform=`.

## Changed and new files

- `crates/nexus-ui/src/pane.rs` — OSC 52 dialog; Git Review (wheel axis locking, event surface, header counters, focus); remote pane identity; Tab routing; `session_start_cwd_override`; new tests.
- `crates/nexus-ui/src/workspace.rs` — `tab_remote_identity`, pane title, grouping of remote sessions in the switcher.
- `assets/shell-integration/nexus-bash-integration.bash`, `nexus-zsh-integration.zsh` — `line-report` binding, platform, updated capability strings.
- `crates/nexus-session/src/bootstrap.rs` — updated PS1/caps test expectations.
- `docs/adr/0098-git-review-wheel-is-axis-locked.md`, `docs/adr/0099-remote-daemon-sessions-are-remote-identity.md` — new ADRs.
- `docs/working/nexus-terminal-iteration-176-working.md` — iteration working document.
- `CHANGELOG.md` — iteration 176 section.
- `dist/linux-helper/x86_64/nexus-daemon` — rebuilt helper, uploaded to `root@95.182.114.99:/root/.local/bin/nexus-daemon`, `nexus-daemon.service` restarted.

## Key decisions

- The source of truth for remoteness is the pane backend; the wire `PaneKind` was not changed, and the new capability strings are additive.
- The Git Review wheel is handled manually in O(1) per event; the list's native listener is disabled by overlaying its hitbox, and the native horizontal container listener applies nothing (overflow is not `Scroll`).
- The gesture axis is locked: a new gesture takes the dominant axis; a switch happens only if the other axis is larger, at least 1.9× stronger, and at least 6 px.
- Scroll speed is left at 1:1 to the platform delta.

## Verification

- Build of `nexus-app` with `visual-test-capture,vt-ghostty` — successful.
- Tests for `nexus-ui`, `nexus-session`, `nexus-terminal` — all green, including the new `git_review_wheel_gesture_locks_to_one_axis`, `clipboard_dialog_swallows_every_key_and_maps_escape_and_enter`, `git_review_file_header_stats_are_per_file`, `host_completion_requires_enhanced_verified_line_report`, `bash_ps1_osc_sequences_end_with_bel_not_st`.
- Visual stand (ghostty): the OSC 52 dialog opens with focus, keys do not reach the terminal, Escape closes it; `+N -N` counters are visible in headers; horizontal scrolling shifts the content and moves the thumb; clicking the diff and pressing Escape close the review.
- Live check on `root@95.182.114.99`: the switcher shows host `nexus157` in the Remote section; the opened session has tab and title `root /root`, the shell starts in `/root`, Tab completes `cd /ro` → `cd /root/`.

## Commands

- `./scripts/cargo-nexus.sh build -p nexus-app --features visual-test-capture,vt-ghostty`
- `./scripts/cargo-nexus.sh test -p nexus-ui -p nexus-session -p nexus-terminal`
- `scripts/visual-test.sh --out … --seed-config tmp/it176-config.toml --action open-git-review …`
- `scripts/visual-test.sh … --seed-remote-host nexus157=ssh://root@95.182.114.99 --seed-ssh <dir>`
- `./scripts/build-linux-helper.sh` and copying the helper to the host with `systemctl --user restart nexus-daemon`

## Not done and limitations

- The Git Review scrolling jitter reported by the user was not reproduced or fixed; the axis hysteresis (28 ms, 1.9×, 6 px) may need tuning.
- Vertical scrolling was confirmed indirectly: in the small fixture the content fits in the window (nothing to scroll), in the large fixture frames change after a vertical gesture.
- The full gates of `scripts/check.sh` (clippy, full test run, formatting) were not executed.
- Testing on a real Magic Mouse was performed by the user only for the horizontal axis; the automated stand uses synthetic deltas.
- The `repo/` directory at the root of the working tree is a test fixture for the visual stand, and was removed.

## Notes for the next iteration

- Reproduce the jitter on a real gesture (Magic Mouse/trackpad) and, if needed, increase `SEPARATION`/axis unlock thresholds in `GitReviewScrollGesture`.
- Run `scripts/check.sh` in full and clear clippy warnings for the new files.
- Verify integration updates on other remote hosts (zsh, older bash < 4).
