# Nexus Terminal shell integration for zsh.
# Installed by explicit user consent and sourced only for Nexus Terminal.

[[ -n "${__NEXUS_ZSH_INTEGRATION_LOADED:-}" ]] && return 0
[[ "${TERM_PROGRAM:-}" != "NexusTerminal" ]] && return 0
[[ -o interactive ]] || return 0

typeset -g __NEXUS_ZSH_INTEGRATION_LOADED=1
typeset -g __NEXUS_COMMAND_ACTIVE=0
typeset -g __NEXUS_CATALOG_SENT=0
typeset -g NEXUS_SHELL_INTEGRATION_VERSION=2

# Native private submissions are sent with one leading space. Keep the standard
# zsh policy enabled so those commands are not persisted by the shell itself.
setopt HIST_IGNORE_SPACE

: "${NEXUS_SESSION_ID:=unknown}"
autoload -Uz add-zsh-hook
if (( $+functions[add-zle-hook-widget] == 0 )); then
  autoload -Uz add-zle-hook-widget 2>/dev/null || true
fi

__nexus_osc() {
  printf '\e]%s\e\\' "$1"
}

__nexus_private_event() {
  __nexus_osc "633;Nexus;session=${NEXUS_SESSION_ID};version=2;shell=zsh;event=$1;caps=osc133,osc7,catalog"
}

__nexus_emit_marker() {
  __nexus_private_event "$1"
  __nexus_osc "133;$1${2:+;$2}"
}

__nexus_uri_escape() {
  local value="$1"
  value="${value//\%/%25}"
  value="${value// /%20}"
  value="${value//#/%23}"
  value="${value//\?/%3F}"
  value="${value//\[/%5B}"
  value="${value//\]/%5D}"
  value="${value//\;/%3B}"
  printf '%s' "$value"
}

__nexus_emit_cwd() {
  local host="${HOST:-localhost}"
  local path="$(__nexus_uri_escape "$PWD")"
  __nexus_osc "7;file://${host}${path}"
}


__nexus_catalog_values() {
  local kind="$1"
  shift
  local item result="" count=0
  for item in "$@"; do
    (( count >= 500 )) && break
    [[ -z "$item" || ${#item} -gt 128 ]] && continue
    [[ "$item" == *$'\n'* || "$item" == *';'* || "$item" == *','* || "$item" == *'='* ]] && continue
    result+="${result:+,}${item}"
    (( count++ ))
  done
  [[ -n "$result" ]] && __nexus_osc "633;Nexus;session=${NEXUS_SESSION_ID};version=2;shell=zsh;catalog=${kind};values=${result}"
}

__nexus_schedule_catalog_once() {
  (( __NEXUS_CATALOG_SENT )) && return 0
  typeset -g __NEXUS_CATALOG_SENT=1
  # Large Oh My Zsh installations may expose thousands of symbols. A disowned
  # subshell keeps enumeration off the first-prompt critical path while the
  # private catalog events remain compatible with the existing projection.
  (
    __nexus_catalog_values aliases ${(k)aliases}
    __nexus_catalog_values functions ${(k)functions}
    __nexus_catalog_values builtins ${(k)builtins}
    __nexus_catalog_values env ${(k)parameters}
  ) &!
}

__nexus_preexec() {
  [[ "$__NEXUS_COMMAND_ACTIVE" == 1 ]] && return 0
  typeset -g __NEXUS_COMMAND_ACTIVE=1
  __nexus_emit_marker C
}

__nexus_precmd() {
  local exit_code=$?
  if [[ "$__NEXUS_COMMAND_ACTIVE" == 1 ]]; then
    __nexus_emit_marker D "$exit_code"
  fi
  typeset -g __NEXUS_COMMAND_ACTIVE=0
  __nexus_emit_marker A
  __nexus_emit_cwd
  return "$exit_code"
}

__nexus_line_init() {
  __nexus_private_event bootstrap-prompt-ready
  __nexus_emit_marker B
  __nexus_schedule_catalog_once
}

add-zsh-hook preexec __nexus_preexec
add-zsh-hook precmd __nexus_precmd
if (( $+functions[add-zle-hook-widget] )); then
  add-zle-hook-widget line-init __nexus_line_init
else
  # Compatibility fallback for older zsh installations. Both sequences are
  # wrapped as zero-width prompt text.
  PROMPT="${PROMPT}"$'%{\e]633;Nexus;session='"${NEXUS_SESSION_ID}"$';version=2;shell=zsh;event=bootstrap-prompt-ready;caps=bootstrap\e\\\e]633;Nexus;session='"${NEXUS_SESSION_ID}"$';version=2;shell=zsh;event=B;caps=osc133,osc7,catalog\e\\\e]133;B\e\\%}'
fi

