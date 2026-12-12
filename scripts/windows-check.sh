#!/usr/bin/env bash
set -euo pipefail

# Run the Windows build/test bench over SSH from macOS.
#
# The repository on the Windows machine is a *test bench*, not a second source of truth: this
# script moves it to the exact commit you ask for, runs the requested jobs there and streams the
# log back. Windows never pushes to `main`; experiments use a short-lived `win/<topic>` branch.
#
# Usage:
#   scripts/windows-check.sh [--mode corpus|app|package|all] [--ref REF] [--force] [--no-sync]
#
#   --mode corpus   differential conformance corpus + nexus-vt-ghostty unit tests (default)
#   --mode app      build nexus-app with the Ghostty backend
#   --mode package  run scripts/package-windows.sh and stage ghostty-vt.dll next to the exe
#   --mode all      corpus, then the app build
#   --ref REF       commit/branch to test (default origin/main)
#   --force         discard tracked changes on the bench before switching
#   --no-sync       skip fetch/switch; run at whatever the bench has checked out
#
# Environment (or an untracked scripts/dev-env.local.sh):
#   NEXUS_WIN_HOST   required; SSH host or IP of the Windows bench
#   NEXUS_WIN_USER   required; SSH user on the bench
#   NEXUS_WIN_REPO   Git Bash path of the checkout (default /d/dev/terminal_warp2)
#   NEXUS_WIN_BASH   Git Bash executable on the bench

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEV_ENV="${NEXUS_DEV_ENV:-$ROOT/scripts/dev-env.local.sh}"
if [[ -f "$DEV_ENV" ]]; then
  # shellcheck disable=SC1090
  . "$DEV_ENV"
fi
HOST="${NEXUS_WIN_HOST:-}"
WIN_USER="${NEXUS_WIN_USER:-}"
REPO="${NEXUS_WIN_REPO:-/d/dev/terminal_warp2}"
WIN_BASH="${NEXUS_WIN_BASH:-C:/Program Files/Git/bin/bash.exe}"

MODE="corpus"
REF="origin/main"
FORCE=0
SYNC=1

while [[ $# -gt 0 ]]; do
  case "$1" in
    --mode) MODE="${2:?--mode needs a value}"; shift 2 ;;
    --ref) REF="${2:?--ref needs a value}"; shift 2 ;;
    --force) FORCE=1; shift ;;
    --no-sync) SYNC=0; shift ;;
    -h | --help) sed -n '2,30p' "$0"; exit 0 ;;
    *) echo "[windows-check] unknown argument: $1" >&2; exit 2 ;;
  esac
done

case "$MODE" in
  corpus | app | package | all) ;;
  *) echo "[windows-check] --mode must be corpus, app or all" >&2; exit 2 ;;
esac
if [[ -z "$HOST" || -z "$WIN_USER" ]]; then
  echo "[windows-check] FAIL: set NEXUS_WIN_HOST and NEXUS_WIN_USER" >&2
  echo "[windows-check] Copy scripts/dev-env.example.sh to scripts/dev-env.local.sh and fill it in," >&2
  echo "[windows-check] or export both variables for this run." >&2
  exit 2
fi

cd "$ROOT"
SHA="$(git rev-parse --verify "$REF^{commit}")"
HEAD_SHA="$(git rev-parse HEAD)"
if [[ "$SHA" != "$HEAD_SHA" ]]; then
  echo "[windows-check] note: local HEAD is ${HEAD_SHA:0:9}, running ${SHA:0:9} (${REF})" >&2
fi

jobs=()
case "$MODE" in
  corpus) jobs+=("corpus") ;;
  app) jobs+=("app") ;;
  package) jobs+=("package") ;;
  all) jobs+=("corpus" "app") ;;
esac

run_script="set -euo pipefail
echo \"[windows-check] host: \$(hostname)\"
echo \"[windows-check] repo: $REPO\"
cd '$REPO'
if [ '$SYNC' = 1 ]; then
  if [ -n \"\$(git status --porcelain)\" ] && [ '$FORCE' != 1 ]; then
    echo '[windows-check] bench has tracked changes; rerun with --force to discard them' >&2
    git status --short >&2
    exit 3
  fi
  git fetch --prune origin
  git switch --detach --force '$SHA'
fi
echo \"[windows-check] head: \$(git log --oneline -1)\"
"
for job in "${jobs[@]}"; do
  case "$job" in
    corpus)
      run_script+="
echo '[windows-check] corpus: nexus-vt-ghostty tests + shared conformance'
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt
"
      ;;
    app)
      run_script+="
echo '[windows-check] app: nexus-app with the Ghostty backend'
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh build -p nexus-app --features visual-test-capture,vt-ghostty
"
      ;;
    package)
      run_script+="
echo '[windows-check] package: portable Windows folder with ghostty-vt.dll'
scripts/package-windows.sh
ls -la 'dist/Nexus Terminal/ghostty-vt.dll'
"
      ;;
  esac
done
run_script+="
echo '[windows-check] done'
"

PAYLOAD="$(printf '%s' "$run_script" | base64 | tr -d '\n')"
REMOTE_CMD="chcp 65001 >nul & \"${WIN_BASH}\" -lc \"echo ${PAYLOAD} | base64 -d | bash -s\""

echo "[windows-check] ${WIN_USER}@${HOST} ${MODE} ${SHA:0:9} $(date '+%H:%M:%S')"
started=$SECONDS
status=0
ssh -o BatchMode=yes -o ConnectTimeout=8 \
  -o ServerAliveInterval=30 -o ServerAliveCountMax=120 \
  "${WIN_USER}@${HOST}" "$REMOTE_CMD" || status=$?
echo "[windows-check] exit=${status} elapsed=$((SECONDS - started))s"
exit "$status"
