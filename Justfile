set dotenv-load := true

_default:
    @just --list

bootstrap:
    ./scripts/bootstrap-macos.sh

setup-cactus:
    NEXUS_ACCEPT_CACTUS_LICENSE=1 ./scripts/setup-cactus-needle.sh

static:
    python3 scripts/static-validate.py

fmt:
    cargo fmt --all

fmt-ci:
    cargo fmt --all --

fmt-check:
    cargo fmt --all -- --check

check:
    cargo check --workspace --all-targets

test:
    cargo test --workspace

clippy:
    cargo clippy --workspace --all-targets -- -D warnings

qa:
    ./scripts/check.sh

run:
    RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app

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
