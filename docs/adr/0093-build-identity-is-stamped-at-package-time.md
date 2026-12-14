# ADR-0093: Build identity is compiled in and stamped by packaging

**Status:** accepted
**Date:** 2026-12-14
**Iteration:** 173
**Working document:** `docs/working/nexus-terminal-iteration-173-working.md`

## Context

The About screen showed Application, Version, UI runtime and the VT engine. Version alone cannot
answer the questions a bug report starts with: which commit, when was it compiled, was it a release
or a debug profile, for which target, which optional modules were compiled in, and how was it
packaged. Manual `just`/`scripts/package-*.sh` runs and a CI release run must produce the same
fields, and neither may depend on the machine having a particular environment variable set.

## Decision

1. **A build script in `nexus-ui` emits the identity.** `crates/nexus-ui/build.rs` writes
   `NEXUS_BUILD_COMMIT`, `NEXUS_BUILD_DIRTY`, `NEXUS_BUILD_TIMESTAMP`, `NEXUS_BUILD_FORM`,
   `NEXUS_BUILD_PROFILE`, `NEXUS_BUILD_TARGET` and `NEXUS_BUILD_FEATURES` as `rustc-env` values;
   `nexus-ui/src/build_info.rs` exposes them and the About screen renders them.
2. **Packaging scripts own the timestamp and the form.** `package-macos.sh`,
   `package-windows.sh` and `package-linux.sh` export `NEXUS_BUILD_TIMESTAMP` (UTC) and
   `NEXUS_BUILD_FORM` before invoking cargo. They honour values already present in the environment,
   so a CI job can pin a release timestamp. The release workflow calls those scripts, so it inherits
   the same stamp without a second code path.
3. **The build script reruns when a stamp changes.** `cargo:rerun-if-env-changed` is emitted for
   the four overridable values. This is what makes a reused target directory show the current
   package time instead of the previous compilation time.
4. **The commit and the dirty marker come from the checkout.** `git rev-parse` and
   `git status --porcelain --untracked-files=no` run in the workspace root; outside a checkout the
   commit reads `unknown`. Packaging can override both for source tarballs.
5. **Modules are the package's enabled cargo features.** The build script lists
   `CARGO_FEATURE_*` and the UI maps the known ones to labels (`libghostty-vt`, `side panel`,
   `Luau skills`, `mascot`, `Cactus tips`, `init.lua`, `visual test capture`); unknown features keep
   their cargo name and an empty list reads `core`.

## Alternatives

- **Read `/proc`, the executable path or the file mtime at runtime.** Rejected: it does not work
  across platforms, it reports the file copy time rather than the build time, and it cannot list
  compiled-in modules.
- **Build a date string in the UI with `chrono`/`time`.** Rejected: the compile time is only known
  during the build; formatting there and shipping a string keeps the UI dependency-free.
- **A dedicated crate for the values.** Rejected for now: one build script in the crate that owns
  the About screen is smaller, and the workspace already compiles `time` for it.

## Consequences

- About shows build date, commit (with a `modified` marker), profile and target, modules and the
  package form.
- A package build recompiles `nexus-ui` once because its stamp changed; the final link is the only
  other step. This is acceptable for packaging and invisible to a developer rebuild.
- The values are evidence, not a security control: anyone can rebuild a binary with a different
  timestamp.
