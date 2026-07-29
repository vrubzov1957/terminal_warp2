# Architecture

## Authoritative runtime

Each pane owns one shell process and one PTY session. The PTY byte stream is duplicated only at a controlled fan-out boundary: one path feeds the authoritative terminal renderer, while a second ordered path feeds semantic projection. Blocks are a semantic view of the same continuous session, not independent terminal emulators.

```text
GPUI UI
  ├─ PaneView / NativeInputEditor / overlays
  └─ bounded control commands
          ↓
Pane session runtime
  ├─ PTY reader thread ── raw bytes ──> terminal surface
  │                              └────> semantic ProjectionEngine
  ├─ PTY writer thread <── FIFO writes/replies/input
  ├─ resize worker
  └─ child waiter
```

The UI never owns a PTY descriptor and never locks terminal state. Runtime snapshots are immutable, capacity-one, latest-wins projections; raw PTY queues are bounded and lossless by backpressure.

## Interaction state

- `NativePrompt`: native editor owns the draft; no draft bytes reach PTY.
- `InlinePassthrough`: an active primary-screen foreground command owns terminal keys.
- `AlternateScreenCapture`: full terminal surface owns keyboard/mouse and geometry.
- `ClassicTerminalFallback`: ordinary terminal behavior when semantic integration is absent or disabled.

Prompt ergonomics only operate in `NativePrompt`. A mode transition closes overlays, cancels providers, hides ghost text and routes focus to the appropriate surface.

## Semantic protocol

`ProjectionEngine` parses OSC 7, OSC 133 A/B/C/D, title sequences and a private versioned OSC 633 capability/catalog marker. The private marker is accepted only when it contains the current `NEXUS_SESSION_ID`; remote or nested mismatches are ignored. Standard OSC 133 remains interoperable and is validated by a lifecycle state machine.

A 350 ms submit watchdog marks a block `RunningUnconfirmed` when no `OSC 133;C` arrives. It does not infer command completion from silence.

## Ergonomics

`NativeInputEditor` remains the sole draft owner. Each pane has an `ErgonomicsController` with generation-bound state. Services are bulkheaded:

- history writer/readers;
- filesystem scanners;
- Git workers;
- completion ranking;
- path validation and syntax analysis.

Responses are applied only when session, request and generation still match. Provider failure degrades the feature without blocking the prompt or PTY.

## Storage

SQLite stores command metadata only. WAL and FTS5 are enabled, writes are short and serialized, and corruption is quarantined before creating a fresh database. Full block output persistence remains disabled by design.

## Framework boundaries

- `nexus-domain`: no GPUI, PTY or SQLite.
- `nexus-terminal`: no GPUI.
- `nexus-session`: no GPUI.
- `nexus-history`, `nexus-intelligence`, `nexus-ergonomics`, `nexus-picker`: no mutable terminal access.
- `nexus-ui`: adapters, presentation and input routing only.
