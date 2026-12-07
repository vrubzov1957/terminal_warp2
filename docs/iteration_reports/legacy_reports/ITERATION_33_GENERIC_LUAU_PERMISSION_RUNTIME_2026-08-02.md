# Iteration 33 — Generic Luau permission runtime

## Decision

The host no longer contains binary-specific workflows or command profile IDs. It knows only generic enforcement primitives:

1. parse and validate `skill.toml`;
2. verify the declared SHA-256 of the Lua entrypoint;
3. resolve only manifest-declared executable names to exact paths;
4. run bounded fixed version/capability probes from the manifest;
5. enforce the manifest filesystem and network ceiling;
6. ask the user at the first actual write, eligible outside-path access, or network use;
7. execute direct argv without a shell;
8. recheck package and executable identity before action.

All business logic and command arguments remain in `main.lua`. Adding a new utility does not require a Rust change.

## Package contract

Required files:

- `skill.toml`;
- `main.lua` or another package-relative `.lua` entrypoint;
- `README.md`.

Optional:

- `compat.json`.

The manifest contains metadata, `[permissions]`, `[limits]`, `[integrity]`, and zero or more generic `[[binaries]]` entries. Legacy `[[commands]]` and `capabilities.process_profiles` are rejected deterministically so old hardcoded-profile packages cannot appear to work under the new model.

## Permission semantics

`fs_scope` and `max_level` are ceilings, not pre-granted broad authority.

- `cwd_recursive` starts with read access to the active CWD tree.
- `explicit_paths` permits an action-scoped prompt for a resolved outside path.
- `write` allows the runtime to ask for writes; it does not silently grant them.
- `network` requires both the network flag and a sufficient maximum level.
- `full` is retained only for compatibility with the experimental specification and is visibly elevated; runtime requests still remain explicit.

The UI receives a typed request containing package identity, operation, resolved resource, binary and argv. Closing the prompt fails closed.

## Binary compatibility

For every declared executable the runtime can:

- check presence in PATH without spawning it;
- reject workspace-shadowed executables;
- record path and file identity;
- run a fixed bounded version probe;
- extract a version through package-provided `version_regex`;
- hard-block below `min_version`;
- soft-warn above `tested_version`;
- optionally hard-block above `max_version`;
- run an optional capability probe;
- show manifest installation/help guidance;
- consult optional `compat.json` evidence.

The current cache is process-local and keyed by resolved path, file identity and probe declaration. Persistent SQLite caching remains follow-up work.

## Lua compatibility surface

Canonical API: `host.*`.

Compatibility alias: `nexus.*`.

Available MVP surfaces include:

- context, bounded output and minimal UI;
- typed file operations;
- generic declared-binary execution;
- restricted `io.open`, `io.lines`, `io.popen`;
- restricted `os.execute`, `os.rename`, `os.remove`, time/date/environment helpers;
- `lfs.dir`, `lfs.attributes`;
- JSON encode/decode.

No native modules, dynamic code loading, background runtime, raw PTY, SQLite, Keychain, SSH handle, or direct GPUI access is exposed.

## Compile-log corrections

The supplied compile failure was addressed by:

- adding `OverlayKind::Skills` to the shared picker enum;
- replacing the unsupported plain-Div `overflow_y_scroll()` call with the available scrollbar extension;
- removing the unconstructed worker error variant.

## Security boundary and remaining limitations

This release is suitable only for explicit trusted-local dogfooding. Rust constrains host API calls, but an allowed external executable is not kernel-confined and can have behavior that cannot be inferred from argv alone. The filesystem adapter rejects traversal and symlink escapes and validates non-existing outputs through their parent, but directory-handle/openat confinement and race-focused hardening remain required before stronger claims.

The package manager currently supports local discovery, verified managed copy installation and uninstall. Catalog update/upgrade/taps/pins, persistent binary-probe caching, native outside-path pickers, process-group descendant cleanup, fuzzing and independent review remain later gates.
