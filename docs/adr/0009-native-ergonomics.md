# ADR: Native ergonomics layer

**Status:** Accepted.

## Decision

Keep NativeInputEditor authoritative and implement history, completion, suggestion, path and Git features as prompt-only services.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
