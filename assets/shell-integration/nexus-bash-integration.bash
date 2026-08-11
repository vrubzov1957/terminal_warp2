# Nexus Terminal shell integration for Bash 4.4+.
# Installed by explicit user consent and sourced only for Nexus Terminal.

[[ -n "${__NEXUS_BASH_INTEGRATION_LOADED:-}" ]] && return 0
[[ "${TERM_PROGRAM:-}" != "NexusTerminal" ]] && return 0
[[ $- == *i* ]] || return 0

__NEXUS_BASH_INTEGRATION_LOADED=1
__NEXUS_COMMAND_ACTIVE=0
__NEXUS_IN_PROMPT_COMMAND=0
__NEXUS_CATALOG_SENT=0
NEXUS_SHELL_INTEGRATION_VERSION=2
: "${NEXUS_SESSION_ID:=unknown}"

# Native private submissions are sent with one leading space. Preserve the
# user's other HISTCONTROL values while ensuring Bash omits those commands.
case ":${HISTCONTROL:-}:" in
  *:ignorespace:*|*:ignoreboth:*) ;;
  *) HISTCONTROL="${HISTCONTROL:+${HISTCONTROL}:}ignorespace" ;;
esac

__nexus_osc() {
  printf '\e]%s\e\\' "$1"
}

__nexus_private_event() {
  __nexus_osc "633;Nexus;session=${NEXUS_SESSION_ID};version=2;shell=bash;event=$1;caps=osc133,osc7,catalog"
}

__nexus_emit_marker() {
  __nexus_private_event "$1"
  __nexus_osc "133;$1${2:+;$2}"
}

__nexus_uri_escape() {
  local value="$1"
  value="${value//'%'/'%25'}"
  value="${value//' '/'%20'}"
  value="${value//'#'/'%23'}"
  value="${value//'?'/'%3F'}"
  value="${value//'['/'%5B'}"
  value="${value//']'/'%5D'}"
  value="${value//';'/'%3B'}"
  printf '%s' "$value"
}

__nexus_emit_cwd() {
  local host="${HOSTNAME:-localhost}"
  __nexus_osc "7;file://${host}$(__nexus_uri_escape "$PWD")"
}


__nexus_emit_catalog_kind() {
  local kind="$1" max_items="$2" batch_final="$3" item result="" count=0 total=0 mode="replace"
  shift 3
  while IFS= read -r item; do
    (( total >= max_items )) && break
    [[ -z "$item" || ${#item} -gt 128 ]] && continue
    [[ "$item" == *$'\n'* || "$item" == *';'* || "$item" == *','* || "$item" == *'='* ]] && continue
    result+="${result:+,}${item}"
    (( count++ ))
    (( total++ ))
    if (( count >= 128 )); then
      __nexus_osc "633;Nexus;session=${NEXUS_SESSION_ID};version=2;shell=bash;catalog=${kind};mode=${mode};final=0;batch=1;batch_final=0;values=${result}"
      mode="append"
      result=""
      count=0
    fi
  done < <(compgen "$@")
  __nexus_osc "633;Nexus;session=${NEXUS_SESSION_ID};version=2;shell=bash;catalog=${kind};mode=${mode};final=1;batch=1;batch_final=${batch_final};values=${result}"
}

__nexus_schedule_catalog_once() {
  (( __NEXUS_CATALOG_SENT )) && return 0
  __NEXUS_CATALOG_SENT=1
  # Catalog discovery can be expensive with large frameworks. Run it in a
  # disowned subshell so OSC 133/CWD and the interactive prompt stay on the
  # startup critical path while completion metadata arrives incrementally.
  (
    # Keep catalog transport atomic from the UI perspective. Legacy readers still
    # understand each frame; Nexus v2 commits only the final env frame as a batch.
    __nexus_emit_catalog_kind aliases 4096 0 -a
    __nexus_emit_catalog_kind functions 4096 0 -A function
    __nexus_emit_catalog_kind builtins 1024 0 -b
    __nexus_emit_catalog_kind env 2048 1 -e
  ) &
  local catalog_pid=$!
  disown "$catalog_pid" 2>/dev/null || true
}

__nexus_preexec() {
  [[ "$__NEXUS_IN_PROMPT_COMMAND" == 1 ]] && return 0
  [[ "$BASH_COMMAND" == __nexus_* ]] && return 0
  [[ "$__NEXUS_COMMAND_ACTIVE" == 1 ]] && return 0
  __NEXUS_COMMAND_ACTIVE=1
  __nexus_emit_marker C
}

__nexus_prompt_command() {
  local exit_code=$?
  __NEXUS_IN_PROMPT_COMMAND=1
  if [[ "$__NEXUS_COMMAND_ACTIVE" == 1 ]]; then
    __nexus_emit_marker D "$exit_code"
  fi
  __NEXUS_COMMAND_ACTIVE=0
  __nexus_emit_marker A
  __nexus_emit_cwd
  __nexus_schedule_catalog_once
  __NEXUS_IN_PROMPT_COMMAND=0
  return "$exit_code"
}

# Preserve the user's PROMPT_COMMAND in both array and string forms.
if declare -p PROMPT_COMMAND 2>/dev/null | grep -q 'declare -a'; then
  PROMPT_COMMAND=(__nexus_prompt_command "${PROMPT_COMMAND[@]}")
else
  __nexus_previous_prompt_command="${PROMPT_COMMAND:-}"
  PROMPT_COMMAND='__nexus_prompt_command'
  [[ -n "$__nexus_previous_prompt_command" ]] && \
    PROMPT_COMMAND+=";${__nexus_previous_prompt_command}"
fi

# B must be emitted after the visible prompt. These static values are safe
# because each PTY owns one immutable session identifier.
if [[ "${PS1:-}" != *'633;Nexus;'* ]]; then
  PS1="${PS1}"$'\[\e]633;Nexus;session='"${NEXUS_SESSION_ID}"$';version=2;shell=bash;event=bootstrap-prompt-ready;caps=bootstrap\e\\\e]633;Nexus;session='"${NEXUS_SESSION_ID}"$';version=2;shell=bash;event=B;caps=osc133,osc7,catalog\e\\\e]133;B\e\\\]'
fi

# Bash offers no fully composable DEBUG trap API. Install our trap only when
# no existing trap is present; otherwise the projection safely falls back to
# RunningUnconfirmed while preserving the user's framework.
if [[ -z "$(trap -p DEBUG)" ]]; then
  trap '__nexus_preexec' DEBUG
else
  __NEXUS_BASH_DEBUG_TRAP_CONFLICT=1
fi

