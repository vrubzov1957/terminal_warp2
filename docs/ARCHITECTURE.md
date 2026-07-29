# Nexus Terminal architecture

## Runtime topology

Each tab owns one `PaneView`, one long-lived shell process and one authoritative terminal surface. The PTY stream is fanned out into two consumers:

```text
portable-pty master
   ├── lossless bounded byte channel ──> gpui-terminal / alacritty terminal state
   └── lossless bounded byte channel ──> semantic OSC projection ──> latest-only UI snapshot

UI composer ──> bounded CoreCommand queue ──> projection worker ──> bounded PTY writer
UI resize   ──> coalescing resize queue ──> MasterPty::resize
```

The UI never reads or writes the PTY file descriptor directly. Blocking reads, writes, child waits and resizes are isolated from the GPUI event loop.

## Crates

- `nexus-domain`: framework-independent IDs, configuration, block records and snapshots.
- `nexus-terminal`: rewrite-capable transcript plus a `vte::Perform` semantic projection for OSC 133, OSC 7 and terminal mode changes.
- `nexus-session`: PTY lifecycle, process ownership, bounded queues, shutdown and shell-integration installation.
- `nexus-ui`: custom title/tab bar, semantic block timeline, native composer, capture surface and settings.
- `nexus-app`: logging and GPUI composition root.
- `nexus-testkit`: deterministic VT fixtures and stress streams.

## Interaction state machine

```text
Starting
  ├─ OSC 133;B ──────────────> NativePrompt
  └─ no semantic integration ─> ClassicTerminalFallback

NativePrompt
  └─ submit command ─────────> InlinePassthrough / Running block

Running block
  ├─ DECSET 1049 ────────────> AlternateScreenCapture
  ├─ foreground input needed ─> InlinePassthrough
  └─ OSC 133;D + 133;B ──────> NativePrompt

AlternateScreenCapture
  └─ DECRST 1049 ────────────> Running block / NativePrompt
```

A block is a semantic projection of the continuous terminal session. It is not a separate terminal grid. This preserves terminal modes, primary/alternate screen semantics, cursor state and compatibility with real programs.

## Backpressure

PTY bytes are never intentionally dropped. Reader fan-out blocks when either bounded consumer is saturated, which keeps memory bounded and applies kernel-level backpressure. Render snapshots are replaceable: the UI only needs the newest coherent projection, so the snapshot channel is capacity one and follows latest-wins semantics.

## Security boundaries

- No shell RC file is modified without an explicit UI action.
- Integration uses a delimited, reversible block and writes a separately versioned script.
- OSC metadata is treated as untrusted terminal input.
- OSC 52 is denied/asked/allowed according to local configuration; the semantic parser does not execute OSC payloads.
- File links are resolved relative to the block CWD and must pass local policy before opening.
- Logs avoid serializing the complete environment or command output by default.

## Performance model

The authoritative terminal renderer handles high-frequency cell mutation. Semantic projection snapshots are coarse-grained and coalesced. Completed blocks retain styled lines while limiting live mutable transcript rows. The current UI caps immediate rendering to the newest 300 lines per block; the domain retains older lines for future full virtual-list integration.
