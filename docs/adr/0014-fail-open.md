# ADR: Fail-open degradation

**Status:** Accepted.

## Decision

History, Git, completion, filesystem and shell integration failures must leave the base PTY terminal operational.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
