# ADR: Git CLI service

**Status:** Accepted.

## Decision

Use installed Git with argv, sanitized environment, no credentials/network, timeout and cache instead of libgit2.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
