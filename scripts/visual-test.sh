#!/usr/bin/env bash
# Launch Nexus Terminal in an isolated HOME, drive it, screenshot the real window and write a
# machine-readable manifest. See scripts/visual_test.py for the full option list.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out_dir="${NEXUS_VISUAL_TEST_OUT:-/tmp/nexus-visual}"

# Visual tests must exercise the same binary the developer sees. The product build has no
# right-hand side panel; only an explicit opt-in turns the `side-panel` feature on for a run.
features="visual-test-capture"
side_panel_args=()
if [[ -n "${NEXUS_VISUAL_TEST_SIDE_PANEL:-}" ]]; then
  features="visual-test-capture,side-panel"
  side_panel_args+=(--side-panel)
fi
needs_cli=0
for arg in "$@"; do
  case "$arg" in
    --external|--external=*) needs_cli=1 ;;
  esac
done

if [[ -z "${NEXUS_VISUAL_TEST_SKIP_BUILD:-}" ]]; then
  (cd "$repo_root" && export PATH="$(dirname "$(rustup which cargo)"):$PATH" \
    && scripts/cargo-nexus.sh build -p nexus-app --features "$features" >/dev/null \
    && scripts/cargo-nexus.sh build -p nexus-daemon >/dev/null \
    && if [[ "$needs_cli" == 1 ]]; then scripts/cargo-nexus.sh build -p nexus-cli >/dev/null; fi)
fi

exec python3 "$repo_root/scripts/visual_test.py" --out "$out_dir" \
  ${side_panel_args[@]+"${side_panel_args[@]}"} "$@"
