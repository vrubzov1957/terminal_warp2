# ADR: PTY worker boundaries

**Status:** Accepted.

## Decision

PTY read, write, resize and child wait are serialized outside the UI thread through bounded channels.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
