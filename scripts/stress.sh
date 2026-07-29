#!/usr/bin/env bash
set -euo pipefail

mode="${1:-lines}"
case "$mode" in
  lines)
    awk 'BEGIN { for (i=0; i<200000; i++) printf "fixture line %06d lorem ipsum dolor sit amet\n", i }'
    ;;
  rewrite)
    for i in $(seq 1 5000); do printf '\r\033[2Kprogress %s/5000' "$i"; done
    printf '\r\033[2Kdone\n'
    ;;
  color)
    for i in $(seq 0 255); do printf '\033[38;5;%sm%03s ' "$i" "$i"; (( i % 16 == 15 )) && printf '\n'; done
    printf '\033[0m\n'
    ;;
  *)
    echo "usage: $0 {lines|rewrite|color}" >&2
    exit 2
    ;;
esac

