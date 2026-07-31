# Iteration 17 — Infra-as-Files and Project Workspace foundation

This iteration introduces a pragmatic, production-oriented slice of the fourth and fifth Nexus specifications without claiming their multi-month full scope.

## Infrastructure host ownership

- SSH host definitions are now ordinary `*.host.toml` files under an Infrastructure Workspace.
- The default workspace is created under the Nexus application data directory; `NEXUS_INFRA_WORKSPACE` may point to another user-owned folder.
- Runtime SQLite stores only usage metadata and migration state.
- Credential references remain device-local in `workspace-bindings/<workspace-id>.toml`; no credential reference is serialized into a host file.
- Host edits use temporary-file write, `sync_all`, atomic rename and directory sync.
- External edits are detected by a bounded polling fingerprint and published through the existing SSH event stream.
- Existing SQLite hosts are exported once, without deleting the legacy source records.

## Project Workspace foundation

- Project definitions live at `<root>/.nexus/workspace.toml` and carry a stable UUID.
- A rebuildable SQLite registry stores known paths, cached labels and local trust state only.
- Workspace environment construction is immutable per spawned session and supports bounded explicit placeholder expansion, unset values and an environment digest.
- `direnv`, `mise` and `asdf` conventions are detected but never installed, allowed or executed by Nexus.
- Executable workspace configuration requires a local trust decision. Restricted mode opens a plain shell without workspace environment or startup.
- Startup steps wait for a verified native prompt and use the standard `SubmitCommand`/block lifecycle. Hidden `eval` and synthetic key typing are not used.
- Command history is tagged and filtered by stable project workspace ID; bootstrap commands are excluded by default.
- `Cmd+Shift+N` opens a unified launcher for known Project Workspaces and SSH hosts.

## Deliberate limits of this iteration

The complete Infrastructure Workspace and Project Workspace specifications remain larger stages. This iteration does not claim fleet execution, runbooks, Remote Edit, full workspace file watchers, device-local project secret resolution, two-level Workspace Strip/session navigation, task/SSH template activation, split layouts or crash-safe layout restore.
