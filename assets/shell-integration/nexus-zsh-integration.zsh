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
  __nexus_osc "633;Nexus;session=${NEXUS_SESSION_ID};version=2;shell=zsh;event=$1;caps=osc133,osc7,catalog,line-clear"
}

__nexus_emit_marker() {
  __nexus_private_event "$1"
  __nexus_osc "133;$1${2:+;$2}"
}

__nexus_uri_escape() {
  local value="$1"
  value="${value//\%/%25}"
  value="${value// /%20}"
  value="${value//\#/%23}"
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
  local kind="$1" max_items="$2" batch_final="$3"
  shift 3
  local item result="" count=0 total=0 mode="replace"
  for item in "$@"; do
    (( total >= max_items )) && break
    [[ -z "$item" || ${#item} -gt 128 ]] && continue
    [[ "$item" == *$'\n'* || "$item" == *';'* || "$item" == *','* || "$item" == *'='* ]] && continue
    result+="${result:+,}${item}"
    (( count++ ))
    (( total++ ))
    if (( count >= 128 )); then
      __nexus_osc "633;Nexus;session=${NEXUS_SESSION_ID};version=2;shell=zsh;catalog=${kind};mode=${mode};final=0;batch=1;batch_final=0;values=${result}"
      mode="append"
      result=""
      count=0
    fi
  done
  # Always emit a final chunk. For an empty catalog this is the replace/clear event;
  # otherwise it commits all preceding append chunks with one catalog generation bump.
  __nexus_osc "633;Nexus;session=${NEXUS_SESSION_ID};version=2;shell=zsh;catalog=${kind};mode=${mode};final=1;batch=1;batch_final=${batch_final};values=${result}"
}

__nexus_schedule_catalog_once() {
  (( __NEXUS_CATALOG_SENT )) && return 0
  typeset -g __NEXUS_CATALOG_SENT=1
  # Large Oh My Zsh installations may expose thousands of symbols. A disowned
  # subshell keeps enumeration off the first-prompt critical path while the
  # private catalog events remain compatible with the existing projection.
  (
    # Chunk catalogs below the OSC payload policy instead of silently discarding everything
    # after the first 500 symbols. Alias/function discovery stays off the prompt/key-press path.
    # Publish the four symbol kinds as one atomic catalog generation. This keeps
    # the prompt/key path independent while avoiding four UI catalog rebuilds.
    __nexus_catalog_values aliases 4096 0 ${(k)aliases}
    __nexus_catalog_values functions 4096 0 ${(k)functions}
    __nexus_catalog_values builtins 1024 0 ${(k)builtins}
    __nexus_catalog_values env 2048 1 ${(k)parameters}
  ) &!
}

# Nexus native submissions use a private sequence instead of assuming a user's
# Ctrl-U/Ctrl-P bindings. Re-install it from precmd because this integration is
# sourced before the user's .zshrc and frameworks may replace ZLE keymaps later.
__nexus_clear_native_line() {
  BUFFER=''
  CURSOR=0
  # A command injected while ZLE remains in vicmd would be interpreted as movement
  # keystrokes. Return only that keymap to vi insert mode before Nexus writes bytes.
  [[ "$KEYMAP" == vicmd ]] && zle -K viins
}
zle -N __nexus_clear_native_line

__nexus_bind_native_line_clear() {
  local keymap
  for keymap in emacs viins vicmd; do
    bindkey -M "$keymap" $'\e[99;78~' __nexus_clear_native_line 2>/dev/null || true
  done
}

__nexus_preexec() {
  [[ "$__NEXUS_COMMAND_ACTIVE" == 1 ]] && return 0
  typeset -g __NEXUS_COMMAND_ACTIVE=1
  __nexus_emit_marker C
}

__nexus_precmd() {
  local exit_code=$?
  __nexus_bind_native_line_clear
  if (( ! __NEXUS_CATALOG_SENT )); then
    # One startup-only marker lets diagnostics distinguish user-shell startup
    # from background catalog transport without adding work to later prompts.
    __nexus_private_event bootstrap-precmd-ready
  fi
  if [[ "$__NEXUS_COMMAND_ACTIVE" == 1 ]]; then
    __nexus_emit_marker D "$exit_code"
  fi
  typeset -g __NEXUS_COMMAND_ACTIVE=0
  __nexus_emit_marker A
  __nexus_emit_cwd
  # The integration is sourced from the managed .zshenv before the user's .zshrc.
  # ZLE widgets may therefore be replaced later by Oh My Zsh/plugins. precmd runs
  # after startup has finished and sees the final alias/function tables, making it
  # the reliable one-shot catalog trigger. The global guard keeps line-init as a
  # harmless secondary trigger without enumerating symbols twice.
  __nexus_schedule_catalog_once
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
  PROMPT="${PROMPT}"$'%{\e]633;Nexus;session='"${NEXUS_SESSION_ID}"$';version=2;shell=zsh;event=bootstrap-prompt-ready;caps=bootstrap\e\\\e]633;Nexus;session='"${NEXUS_SESSION_ID}"$';version=2;shell=zsh;event=B;caps=osc133,osc7,catalog,line-clear\e\\\e]133;B\e\\%}'
fi

