# ADR-0009: macOS-first MVP

- Status: Accepted

## Decision

Apple Silicon macOS is the blocking product target. Portable interfaces remain in core crates, while Linux/Windows packaging and conformance are post-MVP.

## Consequences

A small team can polish one native experience instead of diluting effort across three windowing and PTY stacks.
