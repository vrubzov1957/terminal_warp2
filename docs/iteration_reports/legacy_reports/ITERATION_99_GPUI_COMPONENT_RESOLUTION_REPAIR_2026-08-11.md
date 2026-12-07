# Iteration 99 — gpui-component resolution repair

Date: 2026-08-11

## Inputs

Authoritative repository snapshot:

- `archive_v98.zip`
- SHA-256: `4199c698660018b5f70cefe0f648761338f8b7b46818ce84dbaf3a0a9613c2d6`

Target-Mac compile evidence:

- `it98compile(1).md`
- SHA-256: `b9e2501c034226fc0d32e795b1182b31e1599315cab9e3828306bc44a96e3c89`

The authoritative archive already contains formatting and other-developer changes. Iteration 99 intentionally starts from that archive and does not restore an older generated result over it.

## Failure diagnosis

The target log contains nine `E0599` failures in `nexus-ui`:

- `set_custom_highlights`
- `nexus_visual_rows`
- `nexus_wrapped_visual_rows`
- `nexus_set_auto_grow_max_rows`

The source patcher in the same archive still defines all of these methods for exact `gpui-component 0.5.1`, and `run-dev.sh` still launches through `scripts/cargo-nexus.sh`. The patch preparation step also reports that both patched input files are already present.

The actual regression is dependency resolution. In `archive_v98.zip`, `.cargo/config.toml` no longer contained the `[patch.crates-io]` / target-local resolver sections, while the wrapper had been changed in iteration 98 to rely on that checked-in configuration. Therefore:

1. `prepare-gpui-component-semantic-patch.sh` correctly materialized and patched `target/nexus-third-party/gpui-component-0.5.1`;
2. `cargo-nexus.sh` verified only that the prepared directory existed;
3. Cargo was invoked without an explicit patch override;
4. Cargo resolved the ordinary crates.io `gpui-component 0.5.1`;
5. `nexus-ui` compiled against an `InputState` that naturally lacked Nexus' extension API.

`patch ready` was therefore a source-materialization statement, not proof that the compiler selected that source.

## Repair

### 1. Raw Cargo path

`.cargo/config.toml` again contains an exact crates.io patch for `gpui-component 0.5.1` pointing to the generated target-local source.

The path conventions are intentionally different for the two config entries:

- `[patch.crates-io]` path: `../target/nexus-third-party/gpui-component-0.5.1` because Cargo resolves patch paths relative to the config file;
- `resolver.lockfile-path`: `target/nexus-third-party/Cargo.lock` because ordinary config path values are workspace/config-root relative.

This supports ordinary `cargo check/clippy/test/run/build` after preparation.

### 2. Canonical wrapper path

`scripts/cargo-nexus.sh` no longer depends solely on checked-in config. It:

1. materializes the exact patched source;
2. verifies the returned source path and target-local lockfile;
3. writes `target/nexus-third-party/cargo-semantic-input-patch.toml` with absolute source and lockfile paths;
4. invokes Cargo with `--config <generated-file>`.

This restores the target-Mac-proven iteration-96/97 resolution mechanism while keeping iteration-98 raw-Cargo support.

### 3. Resolution proof rather than existence proof

Added:

- `scripts/verify-gpui-component-resolution.py`
- `scripts/verify-gpui-component-resolution.sh`
- `just verify-gpui-patch`

The preflight executes Cargo metadata through both supported entry paths:

- ordinary Cargo from the repository root;
- `scripts/cargo-nexus.sh`.

For each graph it requires exactly one `gpui-component 0.5.1`, requires its manifest to be the prepared target-local `Cargo.toml`, and requires Cargo metadata to classify it as a path source.

Bootstrap and `scripts/native-rust-gates.sh` run this preflight before the native compile gates. A future configuration merge can therefore no longer silently produce the same nine-method failure after printing `patch ready`.

### 4. No runtime rollback

The compile repair does not:

- add no-op compatibility traits;
- move semantic rendering back to dynamic Tree-sitter literals;
- remove custom byte-range semantic highlights;
- remove native composer AutoGrow;
- remove wrapped-row navigation;
- remove the half-window cap;
- change path-validation caching;
- change UTF-8 command/history transport.

The production callers continue to require the real patched `InputState` implementation.

## Additional cleanup from authoritative archive

The current archive had also lost ignore rules used by iteration-79/80 training contracts. Restored ignore entries for local intent corpora, virtualenvs and transactional model staging. Release model assets remain tracked.

Historical dependency-free validators 91–97 were adjusted only where they encoded an older source archive name, candidate iteration, or exact rustfmt line break. Their behavioral invariants remain unchanged.

## Target-Mac acceptance

From a clean extracted candidate:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
just native-rust
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
just run-semantic-paint-trace
```

Expected preflight output must identify:

```text
.../target/nexus-third-party/gpui-component-0.5.1
```

for both metadata invocations.

Then compilation must no longer report any missing `set_custom_highlights` / `nexus_*` methods.

After native gates, repeat the iteration-97 live acceptance matrix for semantic colors, multiline AutoGrow/internal scrolling, resize/font reflow and exact UTF-8 command/history behavior.

## Packaging-host limitation

This packaging host has no `cargo`, `rustc`, `rustfmt`, `clippy`, `just` or `zsh`, and it is not macOS. Native proof is therefore intentionally not claimed here. Dependency-free source contracts, model checks, Python/TOML/Bash syntax validation and archive integrity are the available local gates.
