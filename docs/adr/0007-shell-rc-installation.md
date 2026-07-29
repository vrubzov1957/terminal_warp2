# ADR-0007: Explicit and reversible RC installation

- Status: Accepted

## Decision

Never modify shell startup files silently. An explicit UI action inserts one delimited source block, creates a backup and stores the versioned integration script under `~/.nexus-terminal/shell`.

## Consequences

Onboarding has one additional step, but corporate and security-conscious users retain control and can uninstall cleanly.
