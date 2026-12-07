# Iteration 60: terminal UX and session continuity

**Date:** 2026-08-07  
**Primary source:** `archive_v59.zip`  
**Architecture reference:** `ch_roadmap_1-11.md`  
**Diagnostic supplement:** `logs-59.md`  
**Visual references:** `current-59-1.png`, `warp-59-1.png`

## Goal

Iteration 60 fixes the concrete regressions and UX gaps reported against the iteration-59 terminal without replacing the existing GPUI timeline, PTY projection, SSH broker, session lineage, or output-target architecture.

The work follows the established product invariants: the PTY remains authoritative for terminal behavior, restored tabs start a new process rather than pretending to resurrect a dead one, semantic blocks remain a projection of terminal state, and local filesystem search must not masquerade as remote search.

## Implemented scope

### Warp-style chrome corrections

- Standard inactive tabs now use the darker application background while the selected tab uses the lighter surface. Custom-colored tabs keep the same relationship by dimming only inactive tabs.
- The restored-session notice is centered in both virtual and legacy timeline paths and no longer renders as a bordered card.
- The composer input surface no longer owns a rounded border or private background card. The surrounding composer remains the visual surface and retains its controls/status affordances.

### Timeline position and selection

- The virtual timeline again exposes an always-visible vertical scrollbar bound directly to the GPUI `ListState`, so its thumb reflects the actual heterogeneous list position.
- Pointer hit testing no longer trusts only the most recently requested/materialized virtual range. It falls back to a bounded window around the current logical list position, including a complete tail window when scrolled to the exact bottom. This keeps text selection and block hover active at the bottom of long histories.

### SSH tab continuity

- Reconnecting an SSH tab snapshots its bounded block history and draft, preserves the existing tab lineage, and seeds those artifacts into a new restored SSH pane before the new interactive channel is attached.
- This deliberately preserves history while maintaining honest session semantics: the old remote process is not claimed to be alive and the replacement connection receives a new session instance.

### Output decorations and semantic targets

- Rich semantic rendering now preserves terminal underline decoration instead of dropping it when Command-hover activates semantic target rendering.
- Existing Command-click output-target behavior remains active. The underline can therefore coexist with URL/path opening instead of disappearing merely because the semantic renderer is selected.

### PTY-driven `clear`

- CSI full-display erase (`2J` or `3J`) received from the PTY is treated as the terminal-side visual history clear signal outside alternate screen.
- The projection marks existing semantic blocks removed and advances the visual epoch. Pane-owned restored and mini-app synthetic blocks are retired when that epoch changes as well.
- This intentionally avoids parsing the submitted command string. Alternate-screen programs can erase their own screens without deleting shell block history.

### SSH workspace search safety

- Workspace quick-open/content search is disabled in SSH panes for now. The UI reports that remote search is unavailable instead of silently running the local filesystem search against a local CWD.
- A future remote-search implementation should be a separate typed remote service, for example remote `rg`/`grep` or an SFTP-backed search path, rather than reusing the local search branch.

## Architecture decisions carried forward

1. A remote reconnect preserves tab lineage and bounded archived context, but always creates a new session/process instance.
2. Terminal full-display erase sequences are a stronger `clear` integration boundary than command-string parsing.
3. Alternate-screen erases never clear shell block history.
4. A GPUI `ListState` remains the single list-position authority; the scrollbar uses the library adapter rather than a second scroll model.
5. Virtual pointer hit testing must remain correct when render-pipeline requested ranges lag behind the list state.
6. Semantic output mode must preserve terminal visual decorations that the direct terminal renderer already supports.
7. Remote search is disabled rather than producing plausible but local results in an SSH context.

## Dependency-free regression coverage

`python3 scripts/validate-iteration-60.py` checks the source-level contracts for all iteration-60 changes. Projection unit tests additionally cover PTY full-display erase and the alternate-screen exclusion, and pane tests cover the bottom-tail hit-test fallback.

## Required target-Mac validation

The packaging host cannot run the Rust/macOS toolchain. Before promotion to `current`, run:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=nexus=info ./target/release/nexus-terminal
```

Manual acceptance on macOS must verify:

- inactive/active standard and custom tab contrast;
- restored notice alignment and composer styling against the supplied Warp reference;
- visible scrollbar thumb from top to exact bottom of a long timeline;
- mouse text selection while the timeline is exactly at the bottom;
- SSH host exit/disconnect followed by reconnect with prior blocks and draft retained, but a new live process/session;
- underlined `eza`/OSC-style output before and during Command-hover, plus Command-click opening for recognized targets;
- `clear` removes semantic blocks, while `vim`/`htop`/other alternate-screen clears do not;
- Cmd+Shift+F in SSH shows the disabled-remote-search status and never scans the local filesystem.
