line=$NEXUS_COMPLETION_LINE
[ -n "$line" ] || exit 0
read -r -a words <<< "$line"
[ ${#words[@]} -gt 0 ] || exit 0
cmd=${words[0]##*/}
for f in /usr/share/bash-completion/bash_completion /usr/local/share/bash-completion/bash_completion /opt/homebrew/share/bash-completion/bash_completion "$HOME/.bash_completion"; do
  if [ -r "$f" ]; then
    . "$f" >/dev/null 2>&1
    break
  fi
done
if type _completion_loader >/dev/null 2>&1; then
  _completion_loader "$cmd" >/dev/null 2>&1 || true
fi
spec=$(complete -p "$cmd" 2>/dev/null) || exit 0
func=$(printf '%s\n' "$spec" | sed -n 's/.*-F \([^ ]*\).*/\1/p')
[ -n "$func" ] || exit 0
if [ "${line: -1}" = " " ]; then
  words+=("")
fi
COMP_WORDS=("${words[@]}")
COMP_CWORD=$((${#words[@]} - 1))
COMP_LINE=$line
COMP_POINT=${#line}
cur=${words[COMP_CWORD]}
prev=${words[COMP_CWORD-1]:-}
COMPREPLY=()
"$func" "$cmd" "$cur" "$prev" >/dev/null 2>&1 || true
printf '%s\n' "${COMPREPLY[@]}" | head -n 300
