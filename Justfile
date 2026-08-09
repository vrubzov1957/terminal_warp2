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
