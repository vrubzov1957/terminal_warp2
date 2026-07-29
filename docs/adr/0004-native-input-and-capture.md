# ADR: Native input and capture

**Status:** Accepted.

## Decision

The native editor owns drafts only in NativePrompt. Foreground commands and alternate screen receive terminal input directly.

## Consequences

The implementation and tests must preserve this boundary. A reversal requires a dedicated migration ADR, compatibility evidence and rollback plan.
