# ADR: Local typed configuration

**Status:** Accepted.

## Decision

Use validated TOML, preserve a last-good backup, apply prompt/UI settings live, and apply shell profiles only to new sessions.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
