# ADR-0010: Command history is opt-in by data class

- Status: Accepted

## Decision

Command text and output persistence are separate settings. Output is disabled by default. Sensitive terminal data is not included in logs or cloud services.

## Consequences

Future history storage must support retention limits, deletion and redaction. The current alpha reserves configuration but intentionally omits persistence implementation.
