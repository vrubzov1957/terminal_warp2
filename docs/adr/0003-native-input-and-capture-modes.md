# ADR-0003: Native composer with explicit capture modes

- Status: Accepted

## Decision

Prompt editing is native and sends no bytes before execution. Interactive programs switch to inline or alternate-screen capture; missing integration switches to classic fallback.

## Consequences

Block UX is strong for ordinary commands without pretending all UNIX programs are non-interactive. Focus routing becomes a first-class state machine.
