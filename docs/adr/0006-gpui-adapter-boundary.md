# ADR-0006: Isolate GPUI at the application boundary

- Status: Accepted

## Decision

Only `nexus-ui` and `nexus-app` depend on GPUI. Domain, parser and session crates expose ordinary Rust structures and channels.

## Consequences

Pre-1.0 GPUI changes are localized. Core tests can run without a graphics environment.
