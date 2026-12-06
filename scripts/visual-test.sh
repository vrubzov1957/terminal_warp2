#!/usr/bin/env bash
# Launch Nexus Terminal in an isolated HOME, drive it, screenshot the real window and write a
# machine-readable manifest. See scripts/visual_test.py for the full option list.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out_dir="${NEXUS_VISUAL_TEST_OUT:-/tmp/nexus-visual}"

# Visual tests must exercise the same binary the developer sees. Build through the mandatory
# wrapper unless the caller explicitly supplies an already-built binary.
if [[ -z "${NEXUS_VISUAL_TEST_SKIP_BUILD:-}" ]]; then
  (cd "$repo_root" && export PATH="$(dirname "$(rustup which cargo)"):$PATH" \
    && scripts/cargo-nexus.sh build -p nexus-app --features visual-test-capture >/dev/null)
fi

exec python3 "$repo_root/scripts/visual_test.py" --out "$out_dir" "$@"
