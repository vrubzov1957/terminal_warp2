# ADR-0004: OSC 133 and OSC 7 shell integration

- Status: Accepted

## Decision

Use OSC 133 A/B/C/D for prompt and command lifecycle and OSC 7 for CWD. Unknown or malformed metadata must not mutate process state or execute host actions.

## Consequences

zsh/Bash boundaries are precise when integration is loaded. Nested shells and multiplexers may suspend block semantics and degrade to capture mode.
