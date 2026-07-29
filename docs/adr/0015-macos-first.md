# ADR: macOS-first delivery

**Status:** Accepted.

## Decision

macOS/Apple Silicon is the blocking target. Other platforms retain abstractions but are not release gates.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
