# Requirements traceability

Legend: **Implemented** means the source path exists; **Core delegated** means behavior is provided by the pinned terminal component and exercised by the compatibility gate; **Optional** is Should/Post-MVP; **Excluded** is explicitly outside scope. Runtime acceptance remains subject to `VALIDATION_REPORT.md`.

## Base block architecture

| Requirement group | Status | Primary implementation |
|---|---|---|
| FR-WIN-001..005 | Implemented; runtime acceptance pending | Native transparent GPUI titlebar, OS-owned macOS controls/resizing, `nexus-ui/workspace.rs`, independent `PaneView` sessions, close confirmation, tab title/CWD |
| FR-IN-001..004,009,010 | Implemented | GPUI input state, multiline editor, per-pane draft, history actions, IME-aware suppression |
| FR-TERM-001..011 | Core delegated + adapters | pinned `gpui-terminal`/`alacritty_terminal`, session input/resize, projection mode tracking |
| FR-TERM-012..014 | Partial/Core delegated | OSC title/hyperlink core capability; OSC 52 policy and synchronized-output state/caps |
| FR-BLK-001..009 | Implemented | `nexus-terminal`, `nexus-domain/block.rs`, `nexus-ui/pane.rs` |
| FR-BLK-010 | Implemented as bounded application-topology archive; native acceptance pending | SQLite history plus user-private topology snapshots with bounded block projections; full raw VT replay remains disabled |
| FR-SH-001..008 | Implemented | shell scripts, installer plan/confirm/uninstall, OSC 7/133/633, version diagnostics |
| PTY bounded I/O/backpressure | Implemented | reader, writer, projection, resize and wait workers; capacity-one snapshots |
| `RunningUnconfirmed` watchdog | Implemented | session timer and projection transition; no false completion by inactivity |
| Native/inline/alternate/fallback | Implemented | projection state machine and pane routing |
| Security caps/private marker trust | Implemented | OSC cap, session-bound OSC 633, redacted logs/history, policy settings |

## Ergonomics addendum

| IDs | Status | Primary implementation |
|---|---|---|
| FR-ERG-001..010 | Implemented | immutable `EditorSnapshot`, generation, suppression, ghost acceptance, per-pane controller |
| FR-HIST-001..011 | Implemented | `nexus-history`: SQLite/FTS5/WAL plus read-only bash/zsh file providers, cache, cyclic visible picker navigation, fuzzy search, dedup, redaction, pause/incognito/clear, quarantine recovery |
| FR-COMP-001..009 | Implemented | typed candidates, replacement ranges, multiple providers, merge/dedup/rank, streaming picker, asynchronously refreshed PATH executable cache |
| FR-COMP-010 | Optional gate | sidecar disabled; first release is useful without it |
| FR-PATH-001..005,007..010 | Implemented | progressive `ignore::WalkBuilder`, token roots, POSIX quoting, safe validation, timeouts, remote guard |
| FR-PATH-006 | Implemented as bounded single/multiple insertion model; default UI single-select | picker model and shell quoter support multiple values; multi-select UX remains non-blocking Should refinement |
| FR-GIT-001..005,008 | Implemented | Git CLI service, cache/TTL, timeout, sanitized environment, no network/credentials |
| FR-GIT-006 | Implemented | Git ref completion provider |
| FR-OVR-001..007 | Implemented | shared picker model, focus/key capture, draft restore, bounded materialization, GPUI accessibility roles |
| FR-OVR-008 | Implemented | reduced-motion configuration; no required picker animation |
| Tab metadata/isolation | Implemented | independent pane/controller/draft/overlay/history, branch/running/failure/unread/pin indicators |
| Performance/reliability budgets | Instrumentation and tests present; measurement pending | bounded pools/caches, stress/fuzz fixtures; release gate on reference Mac |
| Privacy/observability | Implemented | pre-write redaction, incognito/pause/clear, no raw command telemetry |

## Explicitly excluded or post-MVP

AI, cloud sync, output persistence, plugin marketplace, JavaScript specs, full shell grammar, arbitrary previews, shell-owned buffer, Git fetch/pull, split panes, process restoration and terminal image protocols remain excluded or deferred by the base and ergonomics specifications.

Remote filesystem browsing is no longer an excluded item: the Stage 3 source includes a structured SFTP implementation and sidebar browser. Deep remote/tmux semantics and complete Enhanced Remote integration remain subsequent work.

## Iteration 28 runtime continuity and resource-panel correction

| Requirement | Status | Primary implementation |
|---|---|---|
| Workspace Search/Quick Open opens selected target | Implemented; native acceptance pending | `nexus-intelligence/open_target.rs`, `nexus-ui/pane.rs` row click/accept path |
| Empty Backspace exits Search/Quick Open | Implemented | `PaneView::handle_composer_key_down`, preserved separate Shell/Search drafts |
| Open tabs survive application restart | Implemented as bounded topology MVP; crash durability/native acceptance pending | `nexus-activity::SessionTopologyStore`, dormant `PaneView`, `WorkspaceView` lazy activation |
| Restored history does not claim process continuity | Implemented | archived `ProjectionSnapshot`, new local/Project/SSH session on explicit activation |
| Remote Edit save uploads through SFTP | Implemented; real editor/server acceptance pending | `nexus-ssh/service.rs` file stamp, SHA-256 confirmation, conflict-aware upload |
| Finder drop uploads to visible remote directory | Implemented; AppKit acceptance pending | full remote-browser `ExternalPaths` drop target and bounded transfer enqueue |
| SSH loss visible without next action | Implemented at broker-probe granularity | periodic `ConnectionBroker::poll_connections`, `ConnectionStatus::Offline` event |
| Compact SSH/Workspace panel grammar | Implemented | hidden search toggles, full-width cards, inline pencil, add back/check states |
| AI panel is chat-focused; provider/prompt in Settings | Implemented | `WorkspaceView` AI panel and Git Review & AI settings section |

The topology repository is an atomic bounded JSON MVP store rather than the final SQLite topology model described by the central roadmap. It persists product-level block projections, not raw VT state, PID, PTY descriptor, socket or authentication state.
