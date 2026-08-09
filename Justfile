set dotenv-load := true

_default:
    @just --list

bootstrap:
    ./scripts/bootstrap-macos.sh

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
    cargo check --workspace --all-targets --all-features

test:
    cargo test --workspace --all-features

clippy:
    cargo clippy --workspace --all-targets --all-features -- -D warnings

qa:
    ./scripts/check.sh

# Safe default clean: removes only artifacts produced by Nexus workspace packages.
# Third-party dependency artifacts remain cached, so the next build is not a full rebuild.
clean: clean-recent

clean-recent:
    cargo clean --workspace

# Rare recovery clean: Cargo removes the complete target directory, including dependency
# artifacts. Source code, assets, config, Cactus models/cache outside target are untouched.
clean-full:
    cargo clean

# Optional isolated developer environment for training/benchmark tooling. Nexus runtime never
# depends on this venv.
intent-ml-setup:
    uv venv .venv-intent --python 3.11
    uv sync --project tools/intent-training

# Rebuild committed tiny pre-Cactus models from bundled curated corpora (offline).
intent-ml-train:
    python3 tools/intent-training/train_pipeline.py

# Fetch optional public CLI corpora, conservatively map them to the existing Nexus ontology,
# then rebuild and evaluate the committed release models. Developer/release task only.
intent-ml-train-external:
    python3 tools/intent-training/train_pipeline.py --sync-external

# Reproduce an already recorded external-data model build using the exact tracked source commits.
intent-ml-train-locked:
    python3 tools/intent-training/sync_datasets.py --locked
    python3 tools/intent-training/train_pipeline.py --use-cached-external

intent-ml-eval:
    python3 tools/intent-training/evaluate_router.py
    python3 tools/intent-training/evaluate_action_router.py
    python3 tools/intent-training/evaluate_tip_gate.py
    python3 tools/intent-training/evaluate_tip_policy.py

run:
    ./scripts/run-dev.sh

dev:
    ./scripts/dev-macos.sh

release:
    cargo build -p nexus-app --release

package-macos:
    ./scripts/package-macos.sh

icons:
    python3 scripts/generate-icons.py

stress mode="lines":
    ./scripts/stress.sh {{mode}}
