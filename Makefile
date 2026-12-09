.PHONY: bootstrap setup-cactus static fmt check test clippy qa run release package-macos package-windows package-linux linux-helper icons icons-check icons-variants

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
package-windows:
	./scripts/package-windows.sh
package-linux:
	./scripts/package-linux.sh
linux-helper:
	./scripts/build-linux-helper.sh
icons:
	uv run --project tools/icons python tools/icons/generate_icons.py
icons-check:
	uv run --project tools/icons python tools/icons/generate_icons.py --check
icons-variants:
	uv run --project tools/icons python tools/icons/generate_icon_variants.py

