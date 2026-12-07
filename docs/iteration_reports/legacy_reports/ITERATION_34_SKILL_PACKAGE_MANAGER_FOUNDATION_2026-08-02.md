# Iteration 34 — Skill package resolution and local package-manager foundation

## Scope

This iteration fixes the compile regressions reported after iteration 33 and adds the directory-first package workflow required for trusted-local Luau mini-app dogfooding.

## Command surface

```text
/skill [name-or-directory]
/skill update
/skill upgrade [name]
/skill install <name-or-directory>
/skill uninstall <name>
/skill tap <repository>
/skill-dev <directory>
/skill-dev-init <directory>
/skill-dev-hash <directory>
```

`ununstall` remains accepted as a temporary typo-compatible alias for `uninstall`.

## Resolution model

A normal `/skill <reference>` resolves in this order:

1. explicit absolute or relative package directory;
2. a package folder with the supplied name in the active local terminal CWD;
3. the in-memory installed package index;
4. the local catalog mirror produced by `/skill update`;
5. bounded fuzzy suggestions from installed packages and the mirror.

Installed package discovery is manifest-driven. Stable IDs are primary keys; folder names, display names and triggers are aliases in a B-tree lookup. The service does not linearly scan every package for exact launches. Package roots are refreshed when the active workspace changes and after package/catalog mutations.

Managed packages live under the same platform data-local root as the application databases, in `skills/<package-id>/`. A managed install is a verified copy, not a development link.

## Development workflow

`/skill-dev-init` creates:

```text
<directory>/
├── skill.toml
├── main.lua
├── README.md
└── compat.json
```

The directory name is converted to a conservative kebab-case package ID and a display name. Both remain editable in `skill.toml`.

`/skill-dev` bypasses only the entrypoint digest mismatch. Manifest validation, permission ceilings, declared-binary enforcement, path checks, runtime budgets and action-time package-content checks remain enabled.

`/skill-dev-hash` computes SHA-256 for the declared entrypoint and updates only `[integrity].entrypoint_sha256`. It reports the declared binaries and permission ceiling so the author can review them before normal execution.

## Catalog and taps

`[skills].catalog_url` selects the primary catalog source. A local directory or `file://` source containing `index.json` works now. Custom sources registered with `/skill tap` are stored in the local mirror directory.

The local index distinguishes `mini_app` and `agent_skill`. Agent metadata is discoverable/installable but is never executed in the Luau runtime; Agent Runtime activation is a separate future integration.

HTTP/Git repository synchronization and remote artifact installation are deliberately not simulated. The commands retain the local mirror and emit structured logs identifying the source that a later transport layer must update.

## Security invariants retained

- package source is never executed during discovery or catalog update;
- normal mini-app execution requires the manifest entrypoint hash;
- undeclared binaries are rejected;
- permissions cannot exceed the manifest ceiling;
- catalog entries are metadata and cannot execute until installed or explicitly selected as a local directory;
- package symlinks are rejected during managed installation;
- agent skills cannot enter the Luau mini-app execution path;
- remote package install/update remains disabled rather than partially trusted.

## Deferred work

- Git/HTTP catalog synchronization;
- immutable remote artifact download and hash verification;
- catalog signatures/revocation;
- qualified tap/package names and explicit tap trust UI;
- package lock database and rollback UI;
- Agent Runtime skill activation;
- positional argument schema passed into Luau actions.
