# ADR-0002: Dedicated bounded PTY workers

- Status: Accepted

## Decision

Blocking PTY read, write, resize and child wait operations run outside the GPUI event loop. All communication uses bounded queues; render snapshots use capacity one and latest-wins replacement.

## Consequences

UI stalls caused by kernel I/O are avoided and memory growth is bounded. Shutdown and error propagation require explicit state transitions.
