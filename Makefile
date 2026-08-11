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
	./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
test:
	./scripts/cargo-nexus.sh test --workspace --all-features
clippy:
	./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
qa:
	./scripts/check.sh
run:
	./scripts/cargo-nexus.sh run -p nexus-app
release:
	./scripts/cargo-nexus.sh build -p nexus-app --release
package-macos:
	./scripts/package-macos.sh
icons:
	python3 scripts/generate-icons.py

