# ADR-0017: System OpenSSH connection broker

## Status

Accepted for SSH Manager 1.0 on macOS and Linux.

## Context

Interactive remote terminals, SFTP operations and port forwarding must share one authenticated connection. Re-authenticating every background operation is slow and cannot safely handle password, passphrase or OTP prompts without a UI bridge. Implementing SSH cryptography inside Nexus would materially increase security and compatibility risk.

## Decision

Nexus delegates transport, host configuration, authentication and cryptography to the system OpenSSH client.

A dedicated broker owns ControlMaster processes keyed by all security-relevant connection options. It:

- uses short hashed `ControlPath` sockets under the Nexus data directory;
- probes OpenSSH and multiplexing capability at runtime;
- opens terminal channels, SFTP subsystem channels and forwarding clients through the master;
- routes interactive prompts through a one-shot native askpass Unix socket;
- keeps `StrictHostKeyChecking` enabled and blocks changed host keys;
- disables agent forwarding and X11 forwarding unless explicitly configured;
- uses `BatchMode=yes` for background clients so they cannot wait on hidden prompts;
- reference-counts connection users independently from terminal panes.

Imported `~/.ssh/config` aliases remain references. Nexus does not attempt to reproduce the full OpenSSH configuration language.

## Consequences

Nexus gains mature OpenSSH behavior without owning protocol cryptography. macOS/Linux multiplexing is a release requirement. Platforms without a compatible ControlMaster implementation require a separate capability strategy rather than silent insecure degradation.
