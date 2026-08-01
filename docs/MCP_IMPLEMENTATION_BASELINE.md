# Nexus MCP implementation baseline

**Iteration:** 27
**Protocol baseline:** `2025-11-25`
**Status:** MVP implementation contract

## Supported architecture

Nexus exposes a local, read-only MCP server through the `nexus-mcp-stdio` helper. The helper owns MCP standard input/output and forwards requests to the running Nexus application through an authenticated Unix-domain socket. The application owns the `ContextGateway`; the bridge never opens SQLite, reads GPUI entities, or accesses PTY handles directly.

The capability secret is stored under the configured MCP profile in the OS credential store. The runtime directory and socket are user-only. A profile is disabled by default and grants each data class separately.

## Supported MCP surface

The server declares only:

- Resources:
  - `nexus://context/active`
  - `nexus://context/history/recent` when command-history access is granted
- Read-only tools:
  - `nexus_get_active_context`
  - `nexus_get_recent_history`
  - `nexus_search_history`
  - `nexus_search_workspace`
  - `nexus_get_last_failure`

Each operation is bounded by item, byte and time limits. Workspace search is forced to the active Project Workspace root. External results include provenance, freshness, redaction and truncation metadata.

## Permission boundary

AI agents, MCP integrations and future platform plugins use `nexus-policy` contracts:

- actor identity;
- capability class;
- resource scope;
- access level (`deny`, `read`, `write`, `execute`, `admin`);
- optional approval requirement;
- action digest for side-effect approvals.

Read-only MCP grants never imply write or execution access. Execute access does not implicitly grant write access. Process execution, file writes, network access, credentials and destructive effects require an explicit approval path for non-user actors.

## Explicitly unsupported in this MVP

- Streamable HTTP and legacy HTTP+SSE transports;
- network listeners;
- Prompts, Sampling, Roots, Logging, Elicitation and Tasks;
- command execution;
- file writes or patch application;
- Git mutation;
- SSH execution or connection control;
- secrets and Keychain reads;
- arbitrary paths outside the active workspace;
- MCP client/server process registration;
- repository-declared executable MCP servers;
- protocol revision `2026-07-28`.

## Compatibility and failure behavior

- JSON-RPC version, method and tool arguments are validated locally.
- Notifications produce no stdout response.
- MCP stdout contains protocol messages only; diagnostics use stderr.
- Stdio and IPC frames are size bounded before unbounded allocation.
- Unsupported methods return structured errors.
- Revoked or missing capabilities deny access.
- If the Nexus application is not running, the bridge returns `NEXUS_APP_UNAVAILABLE`.
- MCP failure does not affect terminal, SSH or workspace operation.

## Deferred hardening

Before public MCP release, add peer-UID verification, persistent integration-profile/audit storage, expiry and revocation UI, protocol conformance fixtures against an external MCP host, and a macOS end-to-end Keychain/stdio test.
