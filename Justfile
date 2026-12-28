set dotenv-load := true

# Every recipe line runs through `sh` — and through `scripts/lib/just-shell.sh`, which is a
# `sh -cu` with the Rust toolchain put on PATH first (see `scripts/lib/toolchain.sh`). Without it
# `just check` fails with `cargo: command not found` on a Windows host whose `just` was started
# before `%USERPROFILE%\.cargo\bin` was on PATH; the wrapper changes nothing else, so recipe
# bodies stay plain POSIX sh on macOS and Linux.
set shell := ["sh", "scripts/lib/just-shell.sh"]

_default:
    @just --list

bootstrap:
    ./scripts/bootstrap-macos.sh

verify-gpui-patch:
    ./scripts/verify-gpui-base-resolution.sh

setup-cactus:
    ./scripts/prepare-cactus-needle.sh

static:
    python3 scripts/static-validate.py

fmt:
    cargo fmt --all

fmt-ci:
    cargo fmt --all --

fmt-check:
    cargo fmt --all -- --check

check:
    # cargo check --workspace --all-targets --all-features
    ./scripts/cargo-nexus.sh check --locked --workspace --all-targets --all-features

test:
    # cargo test --workspace --all-features
    ./scripts/cargo-nexus.sh test --locked --workspace --all-features

clippy:
    # cargo clippy --workspace --all-targets --all-features -- -D warnings
    ./scripts/cargo-nexus.sh clippy --locked --workspace --all-targets --all-features -- -D warnings

# Windows command-execution recipes (handbook 13.3). They exist on every host because the
# dependency-resolving wrapper is platform-neutral; the Windows-specific patches are only
# *applied* on the platform that compiles them.
windows-prepare:
    ./scripts/prepare-portable-pty-windows-patch.sh

windows-check:
    ./scripts/cargo-nexus.sh check --locked --workspace --all-targets --all-features

windows-test:
    ./scripts/cargo-nexus.sh test --locked --workspace --all-features

windows-clippy:
    ./scripts/cargo-nexus.sh clippy --locked --workspace --all-targets --all-features -- -D warnings

windows-release-build:
    ./scripts/cargo-nexus.sh build --locked -p nexus-app --release

# Thin alias: there is exactly one Windows packaging implementation, package-windows.sh.
windows-package:
    ./scripts/package-windows.sh

windows-ci:
    just fmt-check
    just windows-check
    just windows-test
    just windows-clippy
    just windows-release-build

qa:
    ./scripts/check.sh

# Canonical target-machine Rust gate set. Dependency-resolving commands must use the Nexus
# wrapper so they compile against the same exact patched gpui-component graph as runtime.
native-rust:
    ./scripts/native-rust-gates.sh

# Safe default clean: removes only artifacts produced by Nexus workspace packages.
# Third-party dependency artifacts remain cached, so the next build is not a full rebuild.
clean: clean-recent

clean-recent:
    cargo clean --workspace

# Rare recovery clean: Cargo removes the complete target directory, including dependency
# artifacts. Source code, assets, config, Cactus models/cache outside target are untouched.
clean-full:
    cargo clean

# The optional external-data cache `.intent-data/` is fully ignored and recreated on demand by
# `just intent-ml-train-external` / `intent-ml-train-locked`; see tools/intent-training/README.md
# ("Жизненный цикл `.intent-data/`") for the full command map and staging details.
# Isolated developer environment for training/benchmark tooling. `uv` creates exactly one venv
# under tools/intent-training/.venv; Nexus runtime never depends on Python or this environment.
intent-ml-setup:
    uv sync --project tools/intent-training --python 3.11

# Optional classical-ML benchmark dependencies (scikit-learn/numpy). Production training scripts
# remain stdlib-only, so this is needed only for research comparisons.
intent-ml-setup-benchmark:
    uv sync --project tools/intent-training --python 3.11 --extra benchmark

# Rebuild committed tiny pre-Cactus models from bundled curated corpora (offline). `uv run` forces
# the same project Python instead of silently using Homebrew/system Python.
intent-ml-train:
    uv run --project tools/intent-training --python 3.11 python tools/intent-training/train_pipeline.py

# Fetch optional public CLI corpora, conservatively map/balance them against the existing Nexus
# ontology, then train transactionally. A weak-data candidate that misses quality gates is rejected
# and the previous accepted release bundle is restored rather than left half-written.
intent-ml-train-external:
    uv run --project tools/intent-training --python 3.11 python tools/intent-training/train_pipeline.py --sync-external

# Strict CI/release variant: unlike the safe developer command above, rejection is non-zero.
intent-ml-train-external-strict:
    uv run --project tools/intent-training --python 3.11 python tools/intent-training/train_pipeline.py --sync-external --strict-external

# Reproduce an already recorded external-data model build using exact tracked source commits.
intent-ml-train-locked:
    uv run --project tools/intent-training --python 3.11 python tools/intent-training/sync_datasets.py --locked
    uv run --project tools/intent-training --python 3.11 python tools/intent-training/train_pipeline.py --use-cached-external

intent-ml-eval:
    uv run --project tools/intent-training --python 3.11 python tools/intent-training/evaluate_router.py
    uv run --project tools/intent-training --python 3.11 python tools/intent-training/evaluate_action_router.py
    uv run --project tools/intent-training --python 3.11 python tools/intent-training/evaluate_tip_gate.py
    uv run --project tools/intent-training --python 3.11 python tools/intent-training/evaluate_tip_policy.py
    uv run --project tools/intent-training --python 3.11 python tools/intent-training/validate_model_bundle.py

run:
    ./scripts/run-dev.sh

# Verbose Cactus/LLM fallback diagnostics. Logs request/prompt/structured response, never API keys.
run-ai-trace:
    NEXUS_AI_TRACE=1 NEXUS_SEMANTIC_TRACE=1 ./scripts/run-dev.sh

# Composer semantic DEBUG: change-driven input snapshot -> classification -> byte ranges.
# Per-frame GPUI paint evidence is intentionally excluded so diagnostics do not skew typing latency.
run-semantic-trace:
    NEXUS_SEMANTIC_TRACE=1 ./scripts/run-dev.sh

dev:
    ./scripts/dev-macos.sh

release:
    ./scripts/cargo-nexus.sh build --locked -p nexus-app --release

package-macos:
    ./scripts/package-macos.sh

# Static Linux helper copied to remote servers by `nexus server install ssh://...`.
linux-helper:
    ./scripts/build-linux-helper.sh

# Windows counterpart of package-macos: builds the app, daemon and CLI, stages a runnable
# portable folder under dist/ and zips it. Guards itself against running on the wrong OS.
package-windows:
    ./scripts/package-windows.sh

# Linux counterpart: builds the app, daemon and CLI with the static Ghostty engine, stages a
# runnable portable folder plus desktop entry/icon and creates a .tar.gz.
package-linux:
    ./scripts/package-linux.sh

# Build all desktop archives on GitHub Actions and publish the v<version> Release page.
release-publish version="0.1.178":
    gh workflow run release.yml --ref main -f version={{version}}

# Regenerate deterministic app icons into assets/icons via the repo-local
# tools/icons uv environment (never global site-packages).
icons:
    uv run --project tools/icons python tools/icons/generate_icons.py

# Fail when committed icons drift from deterministic regeneration.
icons-check:
    uv run --project tools/icons python tools/icons/generate_icons.py --check

# Generate bright OKLCH gradient candidates next to the shipping icon (does not replace it).
icons-variants:
    uv run --project tools/icons python tools/icons/generate_icon_variants.py

# Verify all tracked files against MANIFEST.sha256 (the manifest excludes itself).
manifest-verify:
    shasum -a 256 -c MANIFEST.sha256

# Regenerate MANIFEST.sha256 from the tracked tree after changing committed files.
manifest-refresh:
    python3 scripts/refresh-manifest.py

stress mode="lines":
    ./scripts/stress.sh {{mode}}
