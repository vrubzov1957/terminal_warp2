# ADR-0068: One product version, a separate protocol revision

**Status:** accepted
**Date:** 2026-12-10
**Iteration:** 156K
**Working document:** `docs/working/nexus-terminal-iteration-156K-working.md`

## Context

The product version used to be written in several places: `Cargo.toml`, the two macOS
`Info.plist` files and a few test fixtures. The values drifted (the CLI reported `0.3.0` while the
workspace manifests had already moved), and the plist build number was maintained by hand.

Rex separates the product version from the API/protocol revision: the product has a normal semver
version, while the wire protocol has its own integer revision that changes only when the contract
changes. Nexus already had `PROTOCOL_VERSION` (currently 4) and compatibility checks based on it.

## Decision

1. `Cargo.toml` `[workspace.package].version` is the only place the product version is written.
   Every crate uses `version.workspace = true`.
2. The product version is `0.1.<iteration>`. Pre-1.0 the patch component is the highest delivered
   product iteration; 156K is a follow-up slice of 156, so the version stays `0.1.159`.
3. The wire protocol stays `nexus_ipc::PROTOCOL_VERSION`, independent of the product version. A
   compatible daemon may be a different product build; the protocol revision decides whether the
   client can talk to it, and the semver comparison decides whether a same-protocol daemon is old
   enough to replace.
4. The macOS plists contain `__NEXUS_VERSION__` and `__NEXUS_BUILD__` placeholders. Both the dev
   bundle and the package stamp them from `Cargo.toml` and `git rev-list --count HEAD`.
   `scripts/verify-package.py` rejects a bundle whose stamped version differs from `Cargo.toml`.
5. `scripts/validate-current.py` rejects a crate that hardcodes its version or a plist that loses
   the placeholders.

## Alternatives

- **Use `0.1.0` and bump only on protocol changes.** Rejected: it loses the trace from a running
  binary back to the iteration that produced it, which is the main value of the number today.
- **Use `0.159.0`.** Rejected: the iteration is a patch-level increment for a pre-1.0 product; the
  Rex-style split already gives the wire contract its own number.
- **Let each package write its own version.** Rejected: that is the drift this ADR removes.

## Consequences

- `nexus version --json`, the daemon status and the packaged plists report the same value.
- A product release changes one line in `Cargo.toml`; the build number follows the commit history.
- Protocol compatibility remains a separate decision and does not force a product version bump.
