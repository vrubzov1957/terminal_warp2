# ADR 0024 — Context Omnibox, session identity and read-only MCP

**Status:** Accepted for iteration 27 MVP foundation
**Date:** 2026-08-01

## Context

Nexus already has an authoritative PTY/terminal core, native command editor, command history, Project Workspaces, Git Review and a native AI foundation. Addendum F requires one coherent context layer without turning terminal blocks into a universal object or allowing external integrations to bypass trust and permission boundaries.

## Decisions

1. The lower composer uses explicit modes. Shell remains default. Workspace Search and Quick Open are entered through dedicated actions and preserve a separate search draft. Arbitrary text, `/`, and command syntax do not trigger implicit intent classification.
2. `Up`/`Down` and `Ctrl+P`/`Ctrl+N` navigate only user commands from the current live `SessionInstanceId`. Wider history remains an explicit `Ctrl+R` operation.
3. Closed tabs are represented as bounded metadata. Reopen creates a new process and a new session ID, preserves tab lineage, uses current workspace/SSH configuration, and shows a read-only context marker. It does not claim PTY, PID, socket or process continuity.
4. Activity composition is reference-based. `TerminalBlock`, search, Git Review, AI, jobs and archive markers keep specialized domain models and renderers.
5. Workspace search works before indexing through a bounded `ripgrep --json` adapter with an `ignore`-based Rust fallback. FTS5 remains a deferred accelerator, not a source of truth.
6. UI, AI, MCP and future plugins consume bounded immutable context through `ContextGateway`, never through raw GPUI entities, PTY locks or direct database access.
7. Permission contracts move to `nexus-policy` and are actor-neutral. AI, MCP and future platform plugins share capability classes, access levels, resource scopes and approval semantics.
8. MCP 1.0 is a disabled-by-default local read-only server. An stdio helper forwards to the running application over authenticated local IPC. No mutating tool is exposed.

## Consequences

- Terminal input and alternate-screen behavior remain authoritative and isolated.
- Search text cannot be executed as a shell command.
- Cross-tab history contamination is removed from arrow navigation.
- Reopen is honest about creating a new process.
- External integrations receive bounded, provenance-carrying data and cannot escalate from read to write/execute.
- The MVP does not yet include FTS5 workspace indexing, persistent cross-restart archives, a complete heterogeneous activity UI, MCP client support or mutating tools.
