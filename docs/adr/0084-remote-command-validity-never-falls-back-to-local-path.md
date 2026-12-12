# ADR-0084 — Remote command validity never falls back to the local PATH

- Status: accepted
- Date: 2026-12-12
- Iteration: 169

## Context

The composer paints a command token green when its prefix resolves to an executable, red when an
exact command is missing, and neutral when the answer is unknown. `command_decorations_for_environment`
consulted the local process PATH and the local static command specs before the environment-specific
branch. SSH panes have no `workspace_context` and therefore no `environment_digest`, so they fell
into the local `path_cache` path.

On a Linux host the result was visibly wrong: `hto` was green because the developer's local machine
happens to have `hto`, while `htop` was neutral because no local static spec matched it. Neither
claim was about the remote machine.

## Decision

1. A remote snapshot may use the remote shell catalog only: aliases, functions and builtins that
   the verified environment probe reported. The local executable list and local static specs are
   not evidence about a remote host.
2. When a remote snapshot has no verified environment catalog, prefix claims are `Unknown` rather
   than `KnownPrefix`. Unknown is neutral; a remote command is never painted red on the strength of
   the local machine's inventory.
3. Verified remote entries still produce the same green/red semantics as local entries, so a
   reported remote alias keeps its decoration.
4. The gate is `local_catalog_authoritative`: it is true for local panes and for remote panes whose
   environment digest matches a verified catalog.

## Consequences

- An SSH pane no longer lies about a command because the local machine has it. A missing remote
  entry is neutral until the remote catalog says otherwise.
- Local panes are unchanged: the local PATH and static specs remain their catalog.
- Tests: `remote_prefix_never_uses_the_local_executable_path` pins local `hto` = `KnownPrefix`,
  remote `hto`/`htop` = `Unknown`, and a verified remote catalog = `KnownPrefix`. A live SSH run
  (`tmp/visual-169-ssh5`) keeps `hto` neutral in the composer.
