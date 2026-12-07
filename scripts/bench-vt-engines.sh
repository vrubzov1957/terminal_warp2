#!/usr/bin/env bash
# Compare the alacritty and libghostty-vt backends on the same machine (iteration 153, ADR 0046).
#
# Engine layer: `tools/nexus-vt-bench` drives TerminalSurfaceHandle without a GUI or PTY.
# App layer:    the visual harness runs the release binary on a 200k-line session and this script
#               parses the `pane performance sample` telemetry from the isolated application log.
#
# Usage:
#   scripts/bench-vt-engines.sh                 # engine layer, all scenarios
#   scripts/bench-vt-engines.sh --app           # engine layer + startup/stream-200k app runs
#   scripts/bench-vt-engines.sh --scenario trim # one engine scenario
#   scripts/bench-vt-engines.sh --out /tmp/bench
#
# Ghostty needs the staged C library; the wrapper sets NEXUS_LIBGHOSTTY_VT=1 for the build.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out_dir="${NEXUS_BENCH_OUT:-$repo_root/target/bench}"
run_app=0
scenarios=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --app) run_app=1; shift ;;
    --out) out_dir="$2"; shift 2 ;;
    --scenario) scenarios+=("$2"); shift 2 ;;
    -h | --help)
      sed -n '2,20p' "$0"
      exit 0
      ;;
    *)
      echo "bench-vt-engines: unknown argument $1" >&2
      exit 2
      ;;
  esac
done

export PATH="$(dirname "$(rustup which cargo)"):$PATH"
mkdir -p "$out_dir"
cd "$repo_root"

echo "[bench] building nexus-vt-bench (release, vt-ghostty)"
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh build -p nexus-vt-bench --release \
  --features vt-ghostty >/dev/null
bench="$repo_root/target/release/nexus-vt-bench"

for engine in alacritty ghostty; do
  args=("--engine" "$engine" "--json" "$out_dir/$engine.json")
  for scenario in "${scenarios[@]+"${scenarios[@]}"}"; do
    args+=("--scenario" "$scenario")
  done
  echo "[bench] engine=$engine"
  "$bench" "${args[@]}"
done

if [[ "$run_app" -eq 1 ]]; then
  binary="${NEXUS_BENCH_BINARY:-$repo_root/target/release/nexus-terminal}"
  if [[ ! -x "$binary" ]]; then
    echo "[bench] building nexus-app release with visual-test-capture,vt-ghostty"
    NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh build -p nexus-app --release \
      --features visual-test-capture,vt-ghostty >/dev/null
  fi
  for engine in alacritty ghostty; do
    for scenario in startup stream-200k; do
      app_out="$out_dir/app-$engine-$scenario"
      rm -rf "$app_out"
      echo "[bench] app engine=$engine scenario=$scenario"
      common=(--out "$app_out" --binary "$binary" --wait 12)
      if [[ "$scenario" == "stream-200k" ]]; then
        common+=(--command "seq 1 200000" --command-startup-ms 2500 --wait 20)
      else
        # Idle startup paints no repaint sample; one command gives the telemetry a frame to
        # report without changing the launch path being measured.
        common+=(--command "echo ready" --command-startup-ms 2500)
      fi
      NEXUS_VISUAL_TEST_SKIP_BUILD=1 NEXUS_VT_ENGINE="$engine" \
        scripts/visual-test.sh "${common[@]}" >/dev/null
      python3 - "$app_out" "$engine" "$scenario" "$out_dir/app-$engine-$scenario.json" <<'PY'
import json
import re
import sys
from pathlib import Path

out_dir, engine, scenario, destination = sys.argv[1:5]
log = Path(out_dir) / "application.log"
ansi = re.compile(r"\x1b\[[0-9;]*m")
field = re.compile(r"([a-z0-9_]+)=([0-9.]+)")
samples = []
latency = []
if log.is_file():
    for line in log.read_text(encoding="utf-8", errors="replace").splitlines():
        clean = ansi.sub("", line)
        if "pane performance sample" in clean:
            values = {key: float(value) for key, value in field.findall(clean)}
            if values:
                samples.append(values)
        if "latency" in clean and "frame_ms" in clean:
            match = re.search(r"action=(\S+).*frame_ms=([0-9.]+)", clean)
            if match:
                latency.append({"action": match.group(1), "frame_ms": float(match.group(2))})
render_avg = [s.get("render_average_ms", 0.0) for s in samples]
render_max = [s.get("render_max_ms", 0.0) for s in samples]
fps = [s.get("render_samples", 0.0) / max(s.get("interval_ms", 1.0), 1.0) * 1000.0 for s in samples]
document = {
    "engine": engine,
    "scenario": scenario,
    "samples": len(samples),
    "render_average_ms": round(sum(render_avg) / len(render_avg), 3) if render_avg else None,
    "render_max_ms": round(max(render_max), 3) if render_max else None,
    "fps": round(sum(fps) / len(fps), 1) if fps else None,
    "virtual_items": int(samples[-1].get("virtual_items", 0)) if samples else None,
    "pty_cols": int(samples[-1].get("pty_cols", 0)) if samples else None,
    "pty_rows": int(samples[-1].get("pty_rows", 0)) if samples else None,
    "latency": latency,
}
Path(destination).write_text(json.dumps(document, indent=2), encoding="utf-8")
print(json.dumps(document, sort_keys=True))
PY
    done
  done
fi

python3 - "$out_dir" <<'PY'
import json
import sys
from pathlib import Path

out_dir = Path(sys.argv[1])
engines = {}
for engine in ("alacritty", "ghostty"):
    path = out_dir / f"{engine}.json"
    if path.is_file():
        document = json.loads(path.read_text(encoding="utf-8"))
        for result in document.get("results", []):
            key = "ghostty" if result.get("engine") == "libghostty-vt" else engine
            engines.setdefault(result["scenario"], {})[key] = result.get("metrics", {})

def compact(metrics, scenario):
    keys = {
        "parse-mixed": ["mib_per_second"],
        "snapshot-warm": ["p50_ms", "p95_ms"],
        "snapshot-cold": ["first_snapshot_ms"],
        "snapshot-nonblocking": ["p95_ms", "hits", "misses"],
        "completed-1m": ["snapshot_ms", "returned_rows", "truncated_before"],
        "resize-storm": ["p95_ms", "lost_rows"],
        "memory-8x100k": ["reserved_cells"],
        "trim": ["before_rows", "after_rows", "trim_ms"],
    }.get(scenario, list(metrics))
    return " ".join(f"{key}={metrics[key]}" for key in keys if key in metrics)

lines = [
    "# VT engine benchmark",
    "",
    "Generated by `scripts/bench-vt-engines.sh` on the current machine and release profile.",
    "",
    "| Scenario | alacritty | libghostty-vt |",
    "|---|---|---|",
]
for scenario in sorted(engines):
    row = engines[scenario]
    lines.append(
        f"| `{scenario}` | {compact(row.get('alacritty', {}), scenario)} | "
        f"{compact(row.get('ghostty', {}), scenario)} |"
    )
app = sorted(path.name for path in out_dir.glob("app-*.json"))
if app:
    lines += ["", "## App layer", "", "| Run | render avg / max (ms) | fps | virtual items |", "|---|---|---|---|"]
    for name in app:
        document = json.loads((out_dir / name).read_text(encoding="utf-8"))
        lines.append(
            f"| `{document.get('engine')} / {document.get('scenario')}` | "
            f"{document.get('render_average_ms')} / {document.get('render_max_ms')} | "
            f"{document.get('fps')} | {document.get('virtual_items')} |"
        )
(out_dir / "summary.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
print(f"[bench] summary: {out_dir / 'summary.md'}")
PY
