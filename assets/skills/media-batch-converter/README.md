# Media Batch Converter

First-party trusted-local dogfood package for the generic Luau mini-app runtime.

It demonstrates:

- package structure: `skill.toml`, `main.lua`, `README.md`, and optional `compat.json`;
- SHA-256 verification of the entrypoint before discovery and every action;
- binaries declared entirely by the package manifest;
- version floor, tested-version warning, optional capability probe, and platform help;
- generic `host.process.run(binary, argv, options)` with no media-specific Rust code;
- read access in the active directory by default;
- an action-scoped prompt on the first write;
- bounded output, process count, runtime memory, and wall time.

The Rust runtime resolves and executes only binaries declared in the manifest. It
never installs them automatically. The exact conversion flags remain visible in
`main.lua`, so authors can change the workflow without adding Rust profiles.

MVP limitation: the host validates declared binaries, visible path arguments,
and explicit network intent, but it is not a kernel sandbox for the external
binary itself. Packages remain **trusted local** code.
