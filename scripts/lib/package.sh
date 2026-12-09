#!/usr/bin/env bash
# Shared packaging helpers. Source this after ROOT is set.
#
# The Linux helper is part of every desktop artifact: `nexus server install ssh://...` uploads it
# to a remote host. Release jobs download a prebuilt `dist/linux-helper`; a developer host may
# point NEXUS_LINUX_HELPER_DIR at one or let this helper build the x86_64 artifact.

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
}
