# ADR: SQLite history

**Status:** Accepted.

## Decision

Use bundled SQLite, WAL and FTS5 for command metadata. Output persistence remains disabled.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
