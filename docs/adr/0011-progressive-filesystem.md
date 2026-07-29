# ADR: Progressive filesystem intelligence

**Status:** Accepted.

## Decision

Use ignore-aware bounded scans with shallow-first batches, cancellation and shell-aware path quoting.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
