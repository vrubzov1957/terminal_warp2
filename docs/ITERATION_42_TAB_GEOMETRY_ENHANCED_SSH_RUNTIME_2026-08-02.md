# Iteration 42 — tab geometry, Enhanced SSH runtime presentation and sidebar truth

Date: 2026-08-02

## Scope

This iteration starts from the complete iteration-41 repository. It fixes the remaining title-bar regression and aligns Enhanced SSH presentation with the block lifecycle already emitted by the ephemeral Bash integration.

## Tab strip

The tab strip is now one ordinary GPUI flex row. Tabs, the persistent Settings tab, the new-tab button and the free double-click gap remain direct sequential children. The GPUI scrollbar wrapper is deliberately not used on this surface because the pinned revision converted the flex owner into an overlapping scrollable layout. Tab widths are computed from the remaining title-bar width and shrink deterministically while fixed controls remain reserved.

The existing right-click actions and drag reorder state are retained. They become reachable once tabs no longer occupy the same origin:

- New session tab;
- Close session tab;
- Close other tabs;
- Close tabs to the right;
- drag to reorder.

## Enhanced SSH presentation

Classic SSH still owns the full terminal capture. Enhanced SSH is different: ordinary commands now use the same pinned/Warp-style running presentation as local integrated shells. `InlinePassthrough` no longer implies a full capture merely because the pane is SSH. Full terminal capture remains reserved for:

- Classic SSH;
- real alternate-screen applications;
- an explicit user expansion to terminal capture.

The remote Bash integration now emits a bounded platform identifier derived from `/etc/os-release` or `uname`. The projection validates it and exposes a remote prompt label such as `Ubuntu remote prompt`. Startup output received before the first trusted prompt is shown as a remote server welcome card.

Private mode continues to prefix the submitted PTY command with a space. The remote rcfile now enforces Bash `HISTCONTROL=ignorespace`, so the same gesture suppresses both Nexus history and ordinary remote Bash history.

## Mascot

Mascot activity no longer follows the lifetime of an SSH client process. Classic SSH is neutral. Enhanced SSH reports working activity only when trusted shell integration is active and a real command block is running.

## SSH host cards

Host cards distinguish the authenticated reusable OpenSSH master from a live interactive channel:

- `Open` appears only when a live tab exists;
- `New` creates a new interactive session and remains available offline/disconnected;
- `Files` and `Disconnect` appear only for a live connected channel;
- an ended channel is shown as neutral `disconnected`;
- the reason is hidden behind an accent information control; hover shows it and click copies it.

Connection details are no longer rendered as a persistent yellow line inside the card.

## Overlay layering

Pane-local block menus receive the right-side panel width and clamp their horizontal placement to the actual terminal area. This prevents the menu from being visually covered by the SSH/Workspace/AI panel without introducing a second global menu implementation.

## CWD navigation

The folder browser still submits an ordinary visible shell command. For an immediate child or parent it now prefers compact quoted commands such as:

```text
cd 'config'
cd '..'
```

Unrelated destinations fall back to a quoted absolute path. A leading-dash path retains `cd --` for option safety. PowerShell keeps `Set-Location` and its native quoter.

## Command validity color

The primary command token is now recognized by its actual source range rather than only when it contains `/`. Known executable, builtin, alias or function states therefore activate the positive input color for ordinary names such as `cargo`; missing/unknown commands stay at the normal foreground color and do not create an underline or hover diagnostic.

## Validation

Dependency-free validation:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-33.py
python3 scripts/validate-iteration-34.py
python3 scripts/validate-iteration-35.py
python3 scripts/validate-iteration-36.py
python3 scripts/validate-iteration-37.py
python3 scripts/validate-iteration-38.py
python3 scripts/validate-iteration-39.py
python3 scripts/validate-iteration-40.py
python3 scripts/validate-iteration-41.py
python3 scripts/validate-iteration-42.py
```

Target macOS validation remains:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```
