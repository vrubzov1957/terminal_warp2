.PHONY: bootstrap setup-cactus static fmt check test clippy qa run release package-macos icons

bootstrap:
	./scripts/bootstrap-macos.sh
setup-cactus:
	NEXUS_ACCEPT_CACTUS_LICENSE=1 ./scripts/setup-cactus-needle.sh
static:
	python3 scripts/static-validate.py
fmt:
	cargo fmt --all
check:
	cargo check --workspace --all-targets
test:
	cargo test --workspace
clippy:
	cargo clippy --workspace --all-targets -- -D warnings
qa:
	./scripts/check.sh
run:
	cargo run -p nexus-app
release:
	cargo build -p nexus-app --release
package-macos:
	./scripts/package-macos.sh
icons:
	python3 scripts/generate-icons.py

