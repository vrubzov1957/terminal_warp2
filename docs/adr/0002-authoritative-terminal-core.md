# ADR: Authoritative terminal core

**Status:** Accepted.

## Decision

One continuous terminal core exists per pane. Blocks are semantic projections, never independent VT grids.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
