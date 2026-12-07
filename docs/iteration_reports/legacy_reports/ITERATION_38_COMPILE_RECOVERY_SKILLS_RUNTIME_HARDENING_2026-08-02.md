# Iteration 38 — compile recovery and Skills/Mini-Apps runtime hardening

Date: 2026-08-02

## Scope

This iteration starts from the iteration-37 candidate and has two gates:

1. repair every Rust/GPUI compiler diagnostic reported by the target macOS build;
2. audit the complete trusted-local Skills/Mini-Apps path instead of treating the launcher, package manager, Luau runtime, filesystem adapter and host GUI as separate features.

The terminal core, PTY ownership, SSH transport, Git domain model and Agent Runtime are not redesigned.

## Compiler recovery

The target build exposed five direct iteration-37 regressions in `nexus-ui`:

- two calls to a private `clear_input` helper from another module;
- an unsupported `overflow_x_scroll()` call;
- `track_scroll` applied after conversion from `Div` to `Scrollable`;
- a `String` borrowed after it had been moved into `Arc<str>`.

The same unsupported horizontal-scroll call also existed in the workspace tab strip and would have been the next GPUI compiler failure. Both review surfaces and the tab strip now use the supported scrollbar extension, with `track_scroll` applied while the value is still a `Div`.

## Package identity and lifecycle

A package ID is now a conservative lowercase identifier:

- 1–160 ASCII characters;
- starts and ends with an alphanumeric character;
- internal `-`, `_` and `.` are allowed;
- `..`, leading/trailing separators, uppercase IDs and the reserved `catalog` ID are rejected.

The rule is enforced in manifests, catalog entries, managed install paths and uninstall paths. This closes path traversal and metadata-directory collision cases instead of relying on a later `PathBuf::join` check.

`/skill-dev-init` is staged in a sibling temporary directory. It refuses symlink and non-empty destinations and publishes the complete four-file package only after the generated package validates. `/skill-dev-hash` validates the package in development mode, rejects symlinked or oversized source paths, changes only the entrypoint digest and replaces `skill.toml` through a backup/rollback transaction.

Managed installation is serialized within the process and uses a non-discoverable `.transactions` directory. The copied package is loaded and hash-checked before activation, the previous version is retained until the new copy is activated and validated, and rollback is attempted on every activation failure. Catalog artifacts must match the catalog ID, version and package kind exactly.

## Integrity boundary

The package root and `skill.toml` are checked with `symlink_metadata` before canonicalization or reading. The entrypoint path is validated component by component, so a regular final file cannot hide behind a symlinked intermediate directory. All non-ignored package files participate in the deterministic package content hash.

The following runtime-only directories are ignored consistently by hashing, managed copy and module loading:

- `.git`;
- `.DS_Store`;
- `cache`;
- `logs`.

Every Lua source is bounded to 1 MiB and must be UTF-8. The complete package remains bounded to 256 files and 8 MiB. The runtime reloads the package before the action, reads the entrypoint and package-local modules, then reloads it again before execution. A mutation during preparation or module loading therefore fails with `PackageChanged`.

## Lua/Luau compatibility surface

The runtime remains a fresh bounded Luau VM per action. It does not require a system Lua installation.

Portable scripts receive the safe Lua/Luau core plus controlled compatibility facades:

- `io.open`, `io.lines`, read-only `io.popen`;
- file handles with `read`, `write`, `seek`, `lines`, `flush`, `setvbuf` and `close`;
- `os.execute`, `os.rename`, `os.remove`, `os.time`, `os.clock`, safe `os.date`/`os.difftime` and allowlisted `os.getenv`;
- `lfs.dir`, `lfs.attributes`;
- `json.encode`, `json.decode`;
- bounded `print`;
- global positional `arg` and `host.context.arguments()`.

A bounded package-local `require` supports `module.lua` and `module/init.lua` inside the already validated package. `require("json")` and `require("lfs")` return the host facades. LuaRocks paths, native modules, `package.loadlib`, outside-package paths, dynamic loaders and ignored runtime directories remain unavailable.

`io.open("...", "r+")` now requires an existing file and never creates it. Update handles can seek and iterate lines. `os.getenv` exposes only benign compatibility variables (`PATH`, locale, terminal, home/user and temporary-directory names); credential/provider variables and `SSH_AUTH_SOCK` are not ambient authority.

## Permission and filesystem hardening

Manifest permissions remain ceilings, not grants. Read access is scoped to the active CWD policy; write, eligible outside-path access and network use are requested at the first actual operation and live only for the action.

Path-like external-binary arguments now fail closed. Each such argument must resolve as an existing path, an output with an existing parent, or a nested create path. A symlink or otherwise unclassifiable path blocks the process before spawn instead of being silently passed through.

Host file replacement, copy and overwrite-move now use temporary files plus backup/rollback activation. Same-path moves are no-ops, copy-to-self is rejected, and destination directories or symlinks are never recursively removed as an overwrite side effect.

The current path adapter still uses canonicalization and symlink rejection rather than directory-handle/openat confinement. It is appropriate only for the documented trusted-local/curated stage and is not a public-untrusted kernel sandbox.

## Binary execution and compatibility

Rust remains binary-agnostic. Every direct executable must be declared in `skill.toml`; it is resolved to an exact non-workspace path and is invoked directly without a shell.

Compatibility probes are bounded. `version_regex` must contain a capture group, probe argv and required capability lists are bounded, minimum versions block, tested versions soft-warn and an explicit maximum blocks only known breaking versions.

The process-local compatibility cache is bounded to 256 records. Binary identity includes path, platform file identity where available, size, modification time and a bounded SHA-256 fingerprint of the first/last 64 KiB. The identity is recomputed immediately before spawn.

An allowed external executable is not kernel-confined and may spawn helpers or use facilities not inferable from argv. The current runner kills the direct child on timeout but does not yet guarantee process-group descendant cleanup. These limits remain explicit release blockers for arbitrary public packages.

## Host-rendered Mini-App UI

Every executable Mini-App has a host-owned launcher. The default form supports native file/folder pickers, drag-and-drop, a contained scrollable path list, removable additional-argument tags and an explicit Run action.

A package can customize the safe declarative surface through `[ui]` and `[[args]]`:

- title and instructions;
- accepted files/directories and multiplicity;
- drop-zone and Run labels;
- ordered typed arguments (`string`, `path`, `file`, `directory`, `integer`, `boolean`), descriptions, defaults, required and variadic rules;
- result headings, Markdown, progress and structured logs through `host.ui`/`host.log`.

Packages cannot create arbitrary GPUI widgets, retain callbacks/entities, run a background VM or bypass host validation. A richer interactive declarative form/event schema is a separate future API and must reuse the same permission and lifecycle services.

## Package-manager limits retained intentionally

Local-folder install, local mirrors, local-artifact upgrade, uninstall, fuzzy suggestions and tap registration are implemented. Remote HTTP/Git synchronization is not simulated: immutable artifact metadata, transport validation, signatures/revocation, cross-process locking, pins, qualified tap names and rollback UI remain later work.

Agent Skills share catalog/package metadata but are never executed by the Luau runtime.

## Validation

Dependency-free checks:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-33.py
python3 scripts/validate-iteration-34.py
python3 scripts/validate-iteration-35.py
python3 scripts/validate-iteration-36.py
python3 scripts/validate-iteration-37.py
python3 scripts/validate-iteration-38.py
```

Required target-macOS gates:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info,nexus_skills=debug} cargo run -p nexus-app
```
