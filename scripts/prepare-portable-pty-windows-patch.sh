#!/usr/bin/env bash
# Materialize the exact locked portable-pty 0.9.0 source and apply the Nexus Windows patch.
#
# Mirrors scripts/prepare-gpui-base-semantic-patch.sh: it only *consumes* registry sources and
# never edits the cargo registry cache. stdout contains exactly one line — the prepared source path
# — so scripts/cargo-nexus.sh can capture it.
#
# The canonical patch is patches/portable-pty-0.9.0-nexus-windows.patch and it is applied with
# POSIX `patch -p1`. scripts/patch-portable-pty-windows.py is the *generator* used to author and
# rebase that patch; when Python is available the script also proves that regenerating produces a
# byte-identical tree, so the two artifacts cannot drift apart unnoticed.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
. "$ROOT/scripts/lib/toolchain.sh"
REAL_CARGO="${NEXUS_REAL_CARGO:-$(command -v cargo || true)}"
if [[ -z "$REAL_CARGO" ]]; then
  echo "[nexus-pty-patch] cargo: command not found" >&2
  exit 127
fi

# The exact locked identity. Both the version and the crate-archive checksum are part of the
# contract (handbook §7.1); a mismatch is a hard failure, never a silent rebase.
EXPECTED_VERSION="0.9.0"
EXPECTED_CHECKSUM="b4a596a2b3d2752d94f51fac2d4a96737b8705dddd311a32b9af47211f08671e"

PATCH_FILE="$ROOT/patches/portable-pty-0.9.0-nexus-windows.patch"
GENERATOR="$ROOT/scripts/patch-portable-pty-windows.py"

# Files the patch is allowed to touch, used both for the stamp and for the drift guard.
PATCHED_FILES="Cargo.toml src/cmdbuilder.rs src/win/mod.rs src/win/procthreadattr.rs src/win/psuedocon.rs"

# Upstream symbols the patch context depends on. If any of these disappears the patch would either
# fail to apply or — worse, with fuzzy matching — apply to the wrong place, so the check is explicit
# and happens before anything is written.
expected_symbols() {
  printf '%s\n' \
    "src/win/psuedocon.rs:fn load_conpty" \
    "src/win/psuedocon.rs:CreatePseudoConsole" \
    "src/win/procthreadattr.rs:PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE" \
    "src/win/mod.rs:WinChildKiller" \
    "src/win/mod.rs:fn do_kill" \
    "src/cmdbuilder.rs:impl CommandBuilder"
}

if [[ ! -f "$PATCH_FILE" ]]; then
  echo "[nexus-pty-patch] canonical patch is missing: $PATCH_FILE" >&2
  exit 2
fi

CARGO_HOME_DIR="${CARGO_HOME:-${HOME}/.cargo}"
find_source() {
  local candidate
  for candidate in "$CARGO_HOME_DIR"/registry/src/*/portable-pty-"$EXPECTED_VERSION"; do
    [[ -d "$candidate" ]] || continue
    if grep -q '^name = "portable-pty"$' "$candidate/Cargo.toml" \
      && grep -q "^version = \"$EXPECTED_VERSION\"$" "$candidate/Cargo.toml"; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  return 1
}

SOURCE="$(find_source || true)"
if [[ -z "$SOURCE" ]]; then
  echo "[nexus-pty-patch] fetching locked dependencies to obtain portable-pty $EXPECTED_VERSION" >&2
  FETCH_CWD="${TMPDIR:-/tmp}"
  (
    cd "$FETCH_CWD"
    "$REAL_CARGO" fetch --locked --manifest-path "$ROOT/Cargo.toml"
  )
  SOURCE="$(find_source || true)"
fi
if [[ -z "$SOURCE" ]]; then
  echo "[nexus-pty-patch] exact portable-pty $EXPECTED_VERSION source was not found after fetch" >&2
  exit 2
fi

# Verify the crate archive checksum when the cached .crate is available. The extracted src/ tree
# alone cannot be checksummed the same way, so a missing archive degrades to a warning rather than
# a false pass.
ARCHIVE=""
for candidate in "$CARGO_HOME_DIR"/registry/cache/*/portable-pty-"$EXPECTED_VERSION".crate; do
  [[ -f "$candidate" ]] || continue
  ARCHIVE="$candidate"
  break
done
if [[ -n "$ARCHIVE" ]]; then
  if command -v sha256sum >/dev/null 2>&1; then
    ACTUAL="$(sha256sum "$ARCHIVE" | awk '{print $1}')"
  elif command -v shasum >/dev/null 2>&1; then
    ACTUAL="$(shasum -a 256 "$ARCHIVE" | awk '{print $1}')"
  else
    ACTUAL=""
  fi
  # Git Bash can prefix a binary-mode backslash and keep a CR; normalize before comparing.
  ACTUAL="${ACTUAL#\\}"
  ACTUAL="${ACTUAL%$'\r'}"
  if [[ -n "$ACTUAL" && "$ACTUAL" != "$EXPECTED_CHECKSUM" ]]; then
    echo "[nexus-pty-patch] portable-pty $EXPECTED_VERSION archive checksum mismatch" >&2
    echo "[nexus-pty-patch]   expected $EXPECTED_CHECKSUM" >&2
    echo "[nexus-pty-patch]   actual   $ACTUAL" >&2
    echo "[nexus-pty-patch] refusing to patch an unexpected source" >&2
    exit 2
  fi
else
  echo "[nexus-pty-patch] WARNING: cached portable-pty-$EXPECTED_VERSION.crate not found; skipping archive checksum verification" >&2
fi

# The upstream license must be present and non-empty: the prepared copy is redistributed through
# the effective lockfile, so a missing license is a packaging failure we catch here.
if [[ ! -s "$SOURCE/LICENSE.md" ]]; then
  echo "[nexus-pty-patch] upstream LICENSE.md is missing or empty in $SOURCE" >&2
  exit 2
fi

missing_symbol=""
while IFS= read -r entry; do
  file="${entry%%:*}"
  symbol="${entry#*:}"
  if ! grep -qF "$symbol" "$SOURCE/$file"; then
    missing_symbol="$file:$symbol"
    break
  fi
done < <(expected_symbols)
if [[ -n "$missing_symbol" ]]; then
  echo "[nexus-pty-patch] expected upstream symbol not found: $missing_symbol" >&2
  echo "[nexus-pty-patch] the locked source is not the revision this patch targets; rebase the patch" >&2
  exit 2
fi

DEST_ROOT="$ROOT/target/nexus-third-party"
DEST="$DEST_ROOT/portable-pty-$EXPECTED_VERSION"
STAMP="$DEST/.nexus-pty-patch-source"

hash_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    cksum "$1" | awk '{print $1":"$2}'
  fi
}

# The stamp depends on the upstream revision *and* on the canonical patch text, so editing either
# invalidates an old target/ copy.
SOURCE_FINGERPRINT="$(cd "$SOURCE" && cksum $PATCHED_FILES | cksum | awk '{print $1":"$2}')"
PATCH_FINGERPRINT="$(hash_file "$PATCH_FILE")"
if [[ -f "$GENERATOR" ]]; then
  PATCH_FINGERPRINT="$PATCH_FINGERPRINT|$(hash_file "$GENERATOR")"
fi
EXPECTED_STAMP="$SOURCE_FINGERPRINT|$PATCH_FINGERPRINT"

if [[ ! -f "$STAMP" ]] || [[ "$(cat "$STAMP" 2>/dev/null || true)" != "$EXPECTED_STAMP" ]]; then
  rm -rf "$DEST"
  mkdir -p "$DEST_ROOT"
  cp -R "$SOURCE" "$DEST"
  chmod -R u+w "$DEST"
  # A rejected patch must not leave a half-applied tree behind for the wrapper to consume.
  reject_patched_tree() {
    rm -rf "$DEST"
    printf '[nexus-pty-patch] %s\n' "$1" >&2
    exit 2
  }
  # `--batch` keeps `patch` non-interactive; `--forward` refuses to apply a hunk that is already
  # present instead of silently reversing it.
  ( cd "$DEST" && patch -p1 --batch --forward --silent < "$PATCH_FILE" ) \
    || reject_patched_tree "the canonical patch did not apply cleanly to portable-pty $EXPECTED_VERSION"
  # The patched tree must actually contain the Nexus markers we depend on.
  for marker in "set_managed_job_handle" "TerminateJobObject" "PROC_THREAD_ATTRIBUTE_JOB_LIST" "jobapi2"; do
    if ! grep -rqF "$marker" "$DEST/src" "$DEST/Cargo.toml"; then
      reject_patched_tree "patch did not produce expected marker: $marker"
    fi
  done

  # Drift guard: regenerating with the Python generator must produce a byte-identical tree.
  PYTHON="$(command -v python3 || command -v python || true)"
  if [[ -n "$PYTHON" ]]; then
    VERIFY_DIR="$(mktemp -d)"
    cp -R "$SOURCE" "$VERIFY_DIR/generated"
    chmod -R u+w "$VERIFY_DIR/generated"
    if ! "$PYTHON" "$GENERATOR" "$VERIFY_DIR/generated" >&2; then
      rm -rf "$VERIFY_DIR"
      reject_patched_tree "generator failed; the patch and the generator have diverged"
    fi
    for file in $PATCHED_FILES; do
      if ! cmp -s "$VERIFY_DIR/generated/$file" "$DEST/$file"; then
        rm -rf "$VERIFY_DIR"
        reject_patched_tree "generator output differs from the applied patch for $file; regenerate patches/portable-pty-0.9.0-nexus-windows.patch"
      fi
    done
    rm -rf "$VERIFY_DIR"
  else
    echo "[nexus-pty-patch] WARNING: no python interpreter; skipped the patch/generator drift check" >&2
  fi

  printf '%s\n' "$EXPECTED_STAMP" > "$STAMP"
fi

# stdout must contain only the prepared path (machine-readable for cargo-nexus.sh).
printf '%s\n' "$DEST"
