#!/usr/bin/env bash
# Shared packaging helpers. Source this after ROOT is set.
#
# The Linux helper is part of every desktop artifact: `nexus server install ssh://...` uploads it
# to a remote host. Release jobs download a prebuilt `dist/linux-helper`; a developer host may
# point NEXUS_LINUX_HELPER_DIR at one or let this helper build the x86_64 artifact.

# Optional product features whose payloads live in `assets/`. The default package build only
# enables `vt-ghostty`, so `skills` and `mascot` are neither built nor staged. Set
# `NEXUS_BUNDLE_EXTRA_FEATURES=skills,mascot` to opt in; the same value is passed to cargo and to
# `verify-package.py`, so the build, the staged folder and the verifier cannot drift apart.
bundle_feature_enabled() {
  local needle="$1"
  local normalized="${NEXUS_BUNDLE_EXTRA_FEATURES:-}"
  normalized="${normalized//,/ }"
  local feature
  for feature in $normalized; do
    [[ "$feature" == "$needle" ]] && return 0
  done
  return 1
}


# Replace a previously staged folder even when a running shell or daemon has it as its working
# directory. Windows refuses to delete a directory with an open handle; renaming it frees the
# original path for the new package, and the old tree is removed once the handle closes.
reset_stage() {
  local stage="$1"
  [[ -e "$stage" ]] || return 0
  if rm -rf "$stage" 2>/dev/null; then
    return 0
  fi
  local old="${stage}.old-$(date +%s)"
  if mv "$stage" "$old" 2>/dev/null; then
    echo "[package] previous stage is in use; moved it to $old" >&2
    rm -rf "$old" 2>/dev/null || true
    return 0
  fi
  # Windows also refuses the rename when the folder is a shell's working directory. Its
  # children can still be removed, so empty the directory in place and reuse it.
  if [[ -d "$stage" ]]; then
    find "$stage" -mindepth 1 -maxdepth 1 -exec rm -rf {} + 2>/dev/null || true
    if [[ -z "$(ls -A "$stage" 2>/dev/null)" ]]; then
      echo "[package] previous stage is a working directory; cleared it in place" >&2
      return 0
    fi
  fi
  echo "[package] FAIL: cannot replace $stage; a process is using the folder" >&2
  echo "[package] Fix: close the shell/terminal whose working directory is inside it and rerun" >&2
  return 1
}

stage_linux_helper() {
  local destination="$1"
  local source="${NEXUS_LINUX_HELPER_DIR:-$ROOT/dist/linux-helper}"

  if [[ ! -d "$source" ]]; then
    echo "[package] Linux helper is not staged; building the x86_64 helper" >&2
    "$ROOT/scripts/build-linux-helper.sh"
    source="$ROOT/dist/linux-helper"
  fi

  if [[ ! -d "$source" ]]; then
    echo "[package] FAIL: no Linux helper directory at $source" >&2
    echo "[package] Fix: run scripts/build-linux-helper.sh or set NEXUS_LINUX_HELPER_DIR" >&2
    return 1
  fi

  mkdir -p "$destination"
  cp -R "$source/." "$destination/"
  # actions/download-artifact@v4 unpacks without Unix mode bits, so the helper copied from a
  # release job's downloaded artifact arrives non-executable. Restore the bit on every staged
  # helper binary; verify-package.py checks it on all desktop targets.
  find "$destination" -type f -name 'nexus-daemon' -exec chmod 755 {} +
}
