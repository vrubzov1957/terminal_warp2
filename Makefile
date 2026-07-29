.PHONY: bootstrap fmt check test clippy run release package-macos icons
bootstrap: ; ./scripts/bootstrap-macos.sh
fmt: ; cargo fmt --all
check: ; cargo check --workspace --all-targets
test: ; cargo test --workspace
clippy: ; cargo clippy --workspace --all-targets -- -D warnings
run: ; cargo run -p nexus-app
release: ; cargo build -p nexus-app --release
package-macos: ; ./scripts/package-macos.sh
icons: ; python3 scripts/generate-icons.py
