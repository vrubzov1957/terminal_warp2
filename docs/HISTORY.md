# Project history

Engineering history of Nexus Terminal, written on 2026-12-13 from the git log, ADRs,
iteration reports and the maintainer's account. This is a record of what was built and
what broke, not a roadmap.

## At a glance

- **First commit:** 2026-07-29, `feat: initial alpha release of nexus terminal`.
- **Current version:** `0.1.159`, iteration 171, 393 commits.
- **Two concepts:** a Warp-style block terminal (July–November) and a Rex-style
  terminal multiplexer with a persistent daemon (December).
- **Current shape:** Warp-style command blocks and composer on top of a real PTY,
  plus a local daemon, a `nexus` CLI and remote sessions over SSH.
- **Platform:** macOS 14+ / Apple Silicon is the reference target; macOS and Windows builds
  are packaged and exercised on real hardware, including a Windows test bench. Linux
  packaging is still a draft.

## Timeline

| Date | Event | Evidence |
|---|---|---|
| 2026-04-28 | Warp open-sources its client under AGPL-3.0 | Warp repository |
| 2026-07-29 | First Nexus commit; Superlogical announces its company the same day | git log |
| 2026-07-29 → 2026-12-06 | Warp-style block terminal: PTY, command blocks, composer, history, Git Review, SSH | iterations 1–155 |
| 2026-11-26 | Memory budget ADR after a 2.4 GiB footprint (3.1 GiB peak) | ADR-0034 |
| 2026-12-03 | Rex reaches general availability (free, closed source) | Rex changelog |
| 2026-12-07 | "Rex-style chrome" adopted for the window, tabs and palette | ADR-0044 |
| 2026-12-08 | Rex-grade line scrolling, themes and Settings surface | ADR-0047 |
| 2026-12-08 | Local daemon owns PTYs; the GUI becomes an attach client | ADR-0048 |
| 2026-12-08 | `nexus` CLI becomes a thin client of the daemon | ADR-0049 |
| 2026-12-09 | Daemon-owned layout, remote sessions over `ssh -L`, helper updates | ADR-0050, 0051, 0055 |
| 2026-12-09 | Rex 1.0.1 measured during the remote-transport research | ADR-0051 |
| 2026-12-12 | Durable-store memory regression found and fixed: 1 694 MB → 169 MB | iteration 168 |
| 2026-12-13 | Line-mode scroll grid and alternate-screen edges; README rewritten; this history added | iterations 169–171 |

## Phase 1 — a Warp-style block terminal

Nexus started because the maintainer liked Warp's composer, tabs and speed, and did not
see an alternative that combined them. The first version was therefore a Warp-like
block terminal, not a multiplexer:

- a real PTY, with `alacritty_terminal` as the authoritative terminal state;
- semantic command blocks: command, output, exit code, duration, CWD and lifecycle;
- a native composer with multiline input, session history, fuzzy `Ctrl+R`, a path
  picker, completion and ghost suggestions;
- semantic highlighting for commands, aliases, subcommands and existing paths;
- SQLite/WAL/FTS5 history, workspace search and a read-only Git Review;
- SSH through the system OpenSSH client with a ControlMaster broker;
- optional Cactus command tips, MCP and Luau Skills.

The Warp source tree was used as an **architectural reference** (visible-range seek,
scene emission, glyph reuse, summarized block heights). The project states that no
AGPL code was copied; the reference copy lives in `_agent/.warp` and is not tracked by
git.

The maintainer used the build as a daily driver while developing it. That dogfooding
surfaced the defects that unit tests missed.

## Defects found by dogfooding

| Defect | What happened | Fix |
|---|---|---|
| Duplicate rows | `brew upgrade` at roughly 10 lines/s left every scrolled row stored more than once | Patched `alacritty_terminal`; `advance_observing_scroll` consumes the exact rows leaving the primary screen (iteration 145) |
| Memory footprint | A live process reached 2.4 GiB physical footprint (3.1 GiB peak) while RSS stayed at 40–90 MiB; 84% of live heap was the alacritty grid | Capacity-aware scrollback, 10 000 lines / 64 MiB defaults, a global cell budget, block eviction and a footprint probe (ADR-0034) |
| Memory again | A normal session still reached ~1.7 GB because the durable store was disabled on an older archive, so completed blocks kept full output in memory (7 panes × 128 MiB) | Legacy-store migration plus bounded previews; the same workload measured 169 MB (iteration 168) |
| Render edge cases | Line-mode rows, alternate-screen edges, wheel deltas and reflow produced inconsistent geometry | Whole-row scroll grid and explicit alternate-screen rules (ADR-0086/0087, iterations 169–171) |

The lesson is blunt: a terminal can pass its unit tests and still be unusable after a
few hours. Long-soak runs, physical-footprint measurements and real shell workloads are
part of the product, not a later optimization.

## Phase 2 — the Rex pivot

Rex reached GA on 2026-12-03. Its model was a direct answer to the problem Nexus still
had: sessions that live in a server, not in a window. Within a week Nexus adopted the
same split:

| Decision | What changed |
|---|---|
| ADR-0048 | `nexus-daemon` owns PTYs, the authoritative VT model, projection snapshots and the output archive; the GUI attaches by `pane_key` and paints immutable frames |
| ADR-0049 | `nexus` CLI speaks the same protocol: list, attach, capture, send, wait |
| ADR-0050 | Layout mutation moves toward the daemon, so the CLI can create sessions without a GUI |
| ADR-0051 | Remote sessions use the user's `ssh -L` socket forward plus a copied static helper; no custom SSH cryptography |
| ADR-0055 | Daemon and helper updates are versioned so an app update does not leave a stale daemon behind |

The implementation added `nexus-ipc` (a CBOR protocol with a versioned handshake),
`nexus-client`, `nexus-cli` and `nexus-daemon`. Closing the window or quitting the app
detaches the client; the PTYs keep running. Relaunching attaches to the same panes.
`Quit & Kill Background Sessions` is the explicit way to stop them.

Two constraints kept the split safe:

- the in-process path remains a first-class fallback for debug builds, unsupported
  platforms and protocol mismatches;
- the wire contract was designed to survive a future `stdio-bridge` without a second
  protocol.

Terminology matters here. Rex calls a pane a **block**. Nexus keeps Warp's **command
block** at the transcript layer and uses Rex's session/window/pane model at the
multiplexer layer. The two uses of "block" are not the same thing.

## Phase 3 — parity and agent-assisted acceleration

The December work was much faster than the autumn work: 4 commits in November versus
251 in December. The maintainer reports that the acceleration was agent-assisted, using
DeepSeek 4.1-class models rather than frontier models. The commit log is consistent with
that account; it does not by itself prove which model wrote which change.

The same period added Rex-parity work (palette, tab strip, Settings, themes, line
scrolling, optional `init.lua`), macOS and Windows packaging, a first Linux packaging
draft, remote proxy support and the line-mode scroll grid. macOS and Windows builds are
exercised on real hardware; Windows also has a dedicated bench machine and a
`scripts/windows-check.sh` path for corpus, app and package verification. It also
exposed the cost of speed: the 1.7 GB memory regression was still present on
2026-12-12, after the daemon pivot.

## Positioning lag

Until 2026-12-13 the README still described a Warp-like block terminal. It did not
mention the daemon, sessions, the CLI or remote access; those appeared only in the
packaging section. The product had moved; the public description had not. This history
and the README rewrite close that gap.

## Current architecture

```text
GPUI app ── nexus-client ── nexus-ipc (CBOR) ── nexus-daemon
   │                                              ├─ PTY + authoritative VT model
   └── nexus CLI (same protocol)                   ├─ projection / command blocks
                                                  └─ output store (SQLite, paged)

SSH: system OpenSSH + ControlMaster; remote daemon over `ssh -L` + static helper.
```

- `nexus-domain` has no GPUI, PTY or SQLite dependency.
- `nexus-terminal` has no GPUI dependency.
- `nexus-session` has no GPUI dependency.
- `nexus-history`, `nexus-intelligence`, `nexus-ergonomics` and `nexus-picker` do not
  mutate terminal state.
- `nexus-ui` is adapters, presentation and input routing only.

## Lessons

1. **Performance bugs are product bugs.** Duplicate rows and a 2.4 GiB footprint are
   worse than a missing feature; they make the terminal untrustworthy.
2. **Unit tests do not replace soak tests.** Both memory regressions passed the unit
   suite and were found by using the app.
3. **A daemon split is a one-way door.** Once PTYs live outside the GUI, protocol
   versioning, helper updates and fallback paths become part of the product.
4. **Keep the public description honest.** Architecture can move in a week; a stale
   README can mislead users for months.
5. **Agent velocity needs gates.** Fast commits are useful only when perf, memory and
   packaging checks keep up.
6. **Do not own cryptography without a reason.** Delegating SSH to system OpenSSH keeps
   the security surface small and the behavior familiar.

## Sources

- Git history and tags in this repository.
- `docs/adr/0034`, `0044`, `0047`, `0048`, `0049`, `0050`, `0051`, `0055`, `0086`, `0087`.
- Iteration reports 145, 155, 156, 168 and 169–171.
- `docs/ARCHITECTURE.md`, `docs/IMPLEMENTATION_STATUS.md`, `docs/SECURITY_PRIVACY.md`.
- Rex documentation and changelog: `https://www.superlogical.com/rex/docs`, `https://www.superlogical.com/rex/changelog`.
