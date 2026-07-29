# ADR: Completion broker

**Status:** Accepted.

## Decision

Providers return typed candidates with replacement ranges. Merge, dedupe, rank, generation and cancellation are independent stages.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
