# ADR-0008: Local TOML configuration

- Status: Accepted

## Decision

Store configuration in the platform application-config directory as TOML, using serde defaults for forward-compatible additions. The settings UI writes atomically.

## Consequences

Configuration remains inspectable and version-control friendly. Schema migrations must preserve unknown-user intent in future revisions.
