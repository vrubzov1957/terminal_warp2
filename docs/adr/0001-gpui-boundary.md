# ADR: GPUI boundary

**Status:** Accepted.

## Decision

GPUI is accepted for presentation, pinned by exact version, and excluded from domain/session/terminal crates.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
