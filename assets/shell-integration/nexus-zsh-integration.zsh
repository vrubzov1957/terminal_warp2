# Nexus Terminal shell integration for zsh.
# This file is sourced only when TERM_PROGRAM=NexusTerminal.

[[ -n "${__NEXUS_ZSH_INTEGRATION_LOADED:-}" ]] && return 0
[[ "${TERM_PROGRAM:-}" != "NexusTerminal" ]] && return 0
typeset -g __NEXUS_ZSH_INTEGRATION_LOADED=1
typeset -g __NEXUS_COMMAND_ACTIVE=0
typeset -g NEXUS_SHELL_INTEGRATION_VERSION="1"

autoload -Uz add-zsh-hook

__nexus_osc() {
  printf '\e]%s\e\\' "$1"
}

__nexus_uri_escape() {
  local value="$1"
  value="${value//\%/%25}"
  value="${value// /%20}"
  value="${value//#/%23}"
  value="${value//\?/%3F}"
  value="${value//\[/%5B}"
  value="${value//\]/%5D}"
  printf '%s' "$value"
}

__nexus_emit_cwd() {
  local host="${HOST:-localhost}"
  local path="$(__nexus_uri_escape "$PWD")"
  __nexus_osc "7;file://${host}${path}"
}

__nexus_preexec() {
  [[ "$__NEXUS_COMMAND_ACTIVE" == 1 ]] && return 0
  typeset -g __NEXUS_COMMAND_ACTIVE=1
  __nexus_osc '133;C'
}

__nexus_precmd() {
  local exit_code=$?
  if [[ "$__NEXUS_COMMAND_ACTIVE" == 1 ]]; then
    __nexus_osc "133;D;${exit_code}"
  fi
  typeset -g __NEXUS_COMMAND_ACTIVE=0
  __nexus_osc '133;A'
  __nexus_emit_cwd
}

add-zsh-hook preexec __nexus_preexec
add-zsh-hook precmd __nexus_precmd

# Emit Command Start after the visible prompt. %G is not used because the OSC
# sequence is wrapped in zsh's non-printing prompt markers.
if [[ "${PROMPT:-}" != *'133;B'* ]]; then
  PROMPT="${PROMPT}"$'%{\e]133;B\e\\%}'
fi
if [[ -n "${RPROMPT:-}" && "${RPROMPT}" != *'133;B'* ]]; then
  : # Keep RPROMPT untouched; B belongs at the end of the primary prompt.
fi
