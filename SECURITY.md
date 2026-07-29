# Security policy

Nexus Terminal executes commands with the privileges of the current user. Treat terminal output, OSC payloads, file paths, hyperlinks and copied text as untrusted data.

## Reporting

Do not open a public issue for a vulnerability. Send a minimal reproduction and impact statement to the project security contact configured by the repository owner.

## Design controls

- No telemetry or network account is required.
- Shell integration is opt-in, delimited and reversible.
- RC files are backed up before first modification.
- PTY and UI queues are bounded.
- OSC 52 clipboard writes are policy-gated.
- Commands and output are not persisted unless the corresponding setting is enabled.
- Environment values and terminal output should not be emitted to logs.
