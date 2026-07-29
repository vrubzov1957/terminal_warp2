# ADR: Native overlay framework

**Status:** Accepted.

## Decision

History, completion and file navigation share bounded picker infrastructure while retaining typed domain payloads.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
