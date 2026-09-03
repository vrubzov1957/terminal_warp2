# ADR 0026 — Native submit and byte-ordered output boundaries

**Status:** Accepted for iteration 130
**Date:** 2026-09-04

## Context

Two intermittent failures exposed the same ownership problem at the native-editor / PTY boundary.

First, Nexus cleared its GPUI composer after queueing a native command, but did not prove that the shell's own ZLE/Readline buffer was empty. After foreground passthrough, cancellation or history navigation, stale shell-editor bytes could therefore be concatenated with the next composer submission. The Warp reference explicitly clears the shell line buffer before injecting command bytes; copying Warp's architecture is out of scope, but that transport invariant is applicable.

Second, the terminal model consumes released PTY bytes before semantic projection. Re-anchoring block output later from a semantic `Submitted -> Running` transition used a cursor that could already have moved past short output when the trusted command-start marker and output arrived in one PTY batch. The semantic layer was therefore mutating terminal-cell coordinates with delayed information.

## Decisions

1. Native composer submissions may clear the shell line editor only through an explicitly negotiated Nexus integration capability, `line-clear`.
2. Bash and zsh integrations bind a Nexus-private key sequence (`ESC [ 99 ; 78 ~`) to their native whole-line clear operation. Nexus prepends that sequence to submitted command bytes only when the session-matched integration is `NexusVerified`, advertises `line-clear`, and identifies a supported shell. Classic/third-party/older integrations receive no private sequence.
3. Terminal-surface coordinate boundaries derived from trusted PTY lifecycle markers are applied by the terminal-model worker in PTY byte order. A small streaming scanner recognizes only session-matched Nexus v2 private `event=C` OSC frames and confirms the active block's output boundary before subsequent bytes in the same released frame are applied.
4. Semantic projection remains the lifecycle/metadata authority, but it does not move terminal-cell anchors after observing delayed lifecycle state. If a trusted command-start marker never arrives, Nexus keeps the conservative pre-submit boundary rather than re-anchoring to a future cursor.
5. The prepaint-applied terminal dimensions remain the geometry authority for both PTY resize and completed-output reflow. Legacy bounds-derived dimensions are fallback-only so fullscreen/layout-only transitions cannot leave historical output at stale columns.

## Consequences

- A native submission cannot append to a stale verified bash/zsh line buffer merely because the GPUI composer was already cleared.
- Existing custom Ctrl-P/Ctrl-U bindings are not stolen or assumed.
- Short SSH output following `OSC 133;C` in the same read/coalesced frame remains inside the active block.
- Terminal bytes are still consumed exactly once by the authoritative emulator; the lifecycle scanner observes offsets only and does not emulate terminal state.
- Older or third-party shell integrations fail open to their previous behavior instead of receiving an unknown control sequence.
- Missing trusted `C` metadata may retain a slightly conservative output boundary, but Nexus no longer risks deleting real output by anchoring after it.
- Fullscreen reflow follows the same applied column count as the PTY instead of waiting for a separate platform-bounds callback.
