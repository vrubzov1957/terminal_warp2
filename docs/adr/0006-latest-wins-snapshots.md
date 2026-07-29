# ADR: Latest-wins snapshots

**Status:** Accepted.

## Decision

PTY bytes are never dropped. UI projection snapshots have capacity one and may be replaced by a newer generation.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
