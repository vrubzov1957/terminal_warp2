# Nexus Terminal shell integration for Bash 4.4+.
# Installed by explicit user consent and sourced only for Nexus Terminal.

[[ -n "${__NEXUS_BASH_INTEGRATION_LOADED:-}" ]] && return 0
[[ "${TERM_PROGRAM:-}" != "NexusTerminal" ]] && return 0
[[ $- == *i* ]] || return 0

__NEXUS_BASH_INTEGRATION_LOADED=1
__NEXUS_COMMAND_ACTIVE=0
__NEXUS_IN_PROMPT_COMMAND=0
__NEXUS_CHAINED_DEBUG_TRAP=""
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

# Report the real runtime platform (distro id when available, otherwise the kernel name).
# Remote daemons spawn a local shell without knowing the client's view of the host, so the
# integration itself is the only truthful source for the header's OS mark and remote tips.
__nexus_detect_platform() {
  local key value id=""
  if [[ -r /etc/os-release ]]; then
    while IFS='=' read -r key value; do
      if [[ "$key" == "ID" ]]; then
        id="${value//\"/}"
        id="${id//\'/}"
        break
      fi
    done < /etc/os-release
  fi
  if [[ -z "$id" ]]; then
    id="$(uname -s 2>/dev/null)"
    id="${id,,}"
  fi
  printf '%s' "${id:-linux}"
}
__NEXUS_REMOTE_PLATFORM="${NEXUS_REMOTE_PLATFORM:-$(__nexus_detect_platform)}"
__NEXUS_CAPS="osc133,osc7,catalog,line-clear"
__NEXUS_LINE_REPORT_BOUND=0

__nexus_private_event() {
  __nexus_osc "633;Nexus;session=${NEXUS_SESSION_ID};version=2;shell=bash;platform=${__NEXUS_REMOTE_PLATFORM};event=$1;caps=${__NEXUS_CAPS}"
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

# Clear the real Readline buffer before Nexus injects a native-composer command.
# Bind an otherwise-unused private sequence in each normal Readline keymap so we
# do not steal Ctrl-P/Ctrl-U or depend on the user's editing mode.
for __nexus_keymap in emacs-standard emacs-meta vi-insert; do
  bind -m "$__nexus_keymap" '"\e[99;78~": kill-whole-line' 2>/dev/null || true
done
# In vi command mode a plain clear would leave subsequent injected bytes in the
# movement keymap. The macro clears from column zero through EOL and enters insert mode.
for __nexus_keymap in vi-command vi-move; do
  bind -m "$__nexus_keymap" '"\e[99;78~": "0Di"' 2>/dev/null || true
done
unset __nexus_keymap

# Answer a Nexus completion request with Readline's current buffer. The composer sends the
# draft plus Tab and then this private Meta-Control sequence, so host-native completion can be
# mirrored back without guessing at echo. Advertised only after the binding exists.
__nexus_report_line() {
  local __nexus_line="${READLINE_LINE:-}"
  local __nexus_encoded
  __nexus_encoded="$(printf '%s' "$__nexus_line" | base64 2>/dev/null | tr -d '\n')"
  __nexus_osc "633;Nexus;session=${NEXUS_SESSION_ID};version=2;shell=bash;platform=${__NEXUS_REMOTE_PLATFORM};event=line;line=${__nexus_encoded}"
}

__nexus_preexec() {
  [[ "$__NEXUS_IN_PROMPT_COMMAND" == 1 ]] && return 0
  [[ "$BASH_COMMAND" == __nexus_* ]] && return 0
  [[ "$__NEXUS_COMMAND_ACTIVE" == 1 ]] && return 0
  __NEXUS_COMMAND_ACTIVE=1
  # Chain a pre-existing DEBUG trap action (bash-preexec style) so a foreign
  # framework keeps working instead of silently losing its hook.
  if [[ -n "$__NEXUS_CHAINED_DEBUG_TRAP" ]]; then
    eval "$__NEXUS_CHAINED_DEBUG_TRAP"
  fi
  __nexus_emit_marker C
}

__nexus_prompt_command() {
  local exit_code=$?
  __NEXUS_IN_PROMPT_COMMAND=1
  # bash 3.2 rejects `bind -x` without a line buffer, so install the report binding at the
  # first real prompt and advertise `line-report` only after it succeeded.
  if [[ "${BASH_VERSINFO[0]:-0}" -ge 4 ]] \
      && [[ "$__NEXUS_LINE_REPORT_BOUND" != "1" ]] \
      && bind -x '"\e\C-_": __nexus_report_line' 2>/dev/null; then
    bind -m vi-insert -x '"\e\C-_": __nexus_report_line' 2>/dev/null || true
    __NEXUS_LINE_REPORT_BOUND=1
    __NEXUS_CAPS="osc133,osc7,catalog,line-clear,line-report"
  fi
  if [[ "$__NEXUS_COMMAND_ACTIVE" == 1 ]]; then
    __nexus_emit_marker D "$exit_code"
  fi
  __NEXUS_COMMAND_ACTIVE=0
  __nexus_emit_marker A
  __nexus_emit_cwd
  __nexus_schedule_catalog_once
  return "$exit_code"
}

# Preserve the user's PROMPT_COMMAND in both array and string forms. Keep the
# in-prompt flag raised while the user's own hooks run: the DEBUG trap fires
# for each hook command, and resetting the flag inside __nexus_prompt_command
# would let the trap emit a phantom 133;C with no command submitted. The
# trailing reset clears the flag after the last hook; the trap still sees
# the flag set when it fires for that assignment, so it stays suppressed.
if declare -p PROMPT_COMMAND 2>/dev/null | grep -q 'declare -a'; then
  PROMPT_COMMAND=(__nexus_prompt_command "${PROMPT_COMMAND[@]}" '__NEXUS_IN_PROMPT_COMMAND=0')
else
  __nexus_previous_prompt_command="${PROMPT_COMMAND:-}"
  PROMPT_COMMAND='__nexus_prompt_command'
  [[ -n "$__nexus_previous_prompt_command" ]] && \
    PROMPT_COMMAND+=";${__nexus_previous_prompt_command}"
  PROMPT_COMMAND+=';__NEXUS_IN_PROMPT_COMMAND=0'
fi

# B must be emitted after the visible prompt. These static values are safe
# because each PTY owns one immutable session identifier.
# OSC sequences inside PS1 must end with BEL: an ST terminator's trailing
# backslash pairs with the readline `\]` close token and leaks a visible
# `]` into the rendered prompt, corrupting its width calculation.
if [[ "${PS1:-}" != *'633;Nexus;'* ]]; then
  PS1="${PS1}"$'\[\e]633;Nexus;session='"${NEXUS_SESSION_ID}"$';version=2;shell=bash;platform='"${__NEXUS_REMOTE_PLATFORM}"$';event=bootstrap-prompt-ready;caps=bootstrap\a\e]633;Nexus;session='"${NEXUS_SESSION_ID}"$';version=2;shell=bash;platform='"${__NEXUS_REMOTE_PLATFORM}"$';event=B;caps='"\${__NEXUS_CAPS}"$'\a\e]133;B\a\]'
fi

# Bash offers no fully composable DEBUG trap API. Chain instead of drop: save
# a pre-existing DEBUG trap action, install ours, and re-eval the saved action
# from __nexus_preexec at real command start. This block sits after the PS1
# assignment so the trap cannot fire a phantom 133;C for that statement.
if [[ -z "$(trap -p DEBUG)" ]]; then
  trap '__nexus_preexec' DEBUG
else
  __NEXUS_CHAINED_DEBUG_TRAP="$(trap -p DEBUG)"
  __NEXUS_CHAINED_DEBUG_TRAP="${__NEXUS_CHAINED_DEBUG_TRAP#trap -- }"
  __NEXUS_CHAINED_DEBUG_TRAP="${__NEXUS_CHAINED_DEBUG_TRAP#trap }"
  __NEXUS_CHAINED_DEBUG_TRAP="${__NEXUS_CHAINED_DEBUG_TRAP% DEBUG}"
  __NEXUS_CHAINED_DEBUG_TRAP="${__NEXUS_CHAINED_DEBUG_TRAP#\'}"
  __NEXUS_CHAINED_DEBUG_TRAP="${__NEXUS_CHAINED_DEBUG_TRAP%\'}"
  trap '__nexus_preexec' DEBUG
fi

