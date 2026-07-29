# Nexus Terminal shell integration for Bash 4.4+.
# The DEBUG trap is guarded so a compound command emits OSC 133;C only once.

[[ -n "${__NEXUS_BASH_INTEGRATION_LOADED:-}" ]] && return 0
[[ "${TERM_PROGRAM:-}" != "NexusTerminal" ]] && return 0
__NEXUS_BASH_INTEGRATION_LOADED=1
__NEXUS_COMMAND_ACTIVE=0
__NEXUS_IN_PROMPT_COMMAND=0
NEXUS_SHELL_INTEGRATION_VERSION=1

__nexus_osc() {
  printf '\e]%s\e\\' "$1"
}

__nexus_uri_escape() {
  local value="$1"
  value="${value//'%'/'%25'}"
  value="${value//' '/'%20'}"
  value="${value//'#'/'%23'}"
  value="${value//'?'/'%3F'}"
  value="${value//'['/'%5B'}"
  value="${value//']'/'%5D'}"
  printf '%s' "$value"
}

__nexus_emit_cwd() {
  local host="${HOSTNAME:-localhost}"
  __nexus_osc "7;file://${host}$(__nexus_uri_escape "$PWD")"
}

__nexus_preexec() {
  [[ "$__NEXUS_IN_PROMPT_COMMAND" == 1 ]] && return 0
  [[ "$BASH_COMMAND" == __nexus_* ]] && return 0
  [[ "$__NEXUS_COMMAND_ACTIVE" == 1 ]] && return 0
  __NEXUS_COMMAND_ACTIVE=1
  __nexus_osc '133;C'
}

__nexus_prompt_command() {
  local exit_code=$?
  __NEXUS_IN_PROMPT_COMMAND=1
  if [[ "$__NEXUS_COMMAND_ACTIVE" == 1 ]]; then
    __nexus_osc "133;D;${exit_code}"
  fi
  __NEXUS_COMMAND_ACTIVE=0
  __nexus_osc '133;A'
  __nexus_emit_cwd
  __NEXUS_IN_PROMPT_COMMAND=0
  return "$exit_code"
}

# Bash 5 supports PROMPT_COMMAND arrays. Fall back to a composed string for
# older versions while preserving the user's existing hook.
if declare -p PROMPT_COMMAND 2>/dev/null | grep -q 'declare -a'; then
  PROMPT_COMMAND=(__nexus_prompt_command "${PROMPT_COMMAND[@]}")
else
  __nexus_previous_prompt_command="${PROMPT_COMMAND:-}"
  PROMPT_COMMAND='__nexus_prompt_command;'
  [[ -n "$__nexus_previous_prompt_command" ]] && \
    PROMPT_COMMAND+="$__nexus_previous_prompt_command"
fi

if [[ "${PS1:-}" != *'133;B'* ]]; then
  PS1="${PS1}"$'\[\e]133;B\e\\\]'
fi

# Do not overwrite user/framework DEBUG traps. Native submissions already open
# a provisional block, so completion metadata remains correct even when C must
# be inferred by the application. Users can opt into explicit trap composition
# in a future integration version.
if [[ -z "$(trap -p DEBUG)" ]]; then
  trap '__nexus_preexec' DEBUG
else
  __NEXUS_BASH_DEBUG_TRAP_CONFLICT=1
fi
