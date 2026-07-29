# ADR: Shell integration

**Status:** Accepted.

## Decision

Use interoperable OSC 7/133 plus a session-bound OSC 633 capability marker and an explicit reversible installer.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
