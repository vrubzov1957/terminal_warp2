#!/usr/bin/env python3
"""Deterministic visual smoke test for Nexus Terminal.

An agent (or a human) gets the same three things from every run:

* a screenshot of the real application window after scripted input,
* the window id and bounds in points/pixels as JSON, and
* a bounded tail of the application log plus the exact commands that were typed.

The application runs with an isolated HOME/XDG tree under the output directory, so the test
cannot touch the developer's live session set, history or output database. Input is delivered
through the PTY, exactly like a user typing into the focused shell; the harness never assumes a
particular window manager or accessibility permission.

Usage:
    scripts/visual-test.sh --out /tmp/nexus-visual
    scripts/visual-test.sh --out /tmp/nexus-visual --command 'seq 1 200' --wait 6
    scripts/visual-test.sh --out /tmp/nexus-visual --resize 900x620 --screenshot 'after=5'

Exit codes: 0 success, 2 missing binary/startup failure, 3 no window/screenshot.
"""

from __future__ import annotations

import argparse
import errno
import fcntl
import json
import os
import pty
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from dataclasses import dataclass, field
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
BINARY = REPO_ROOT / "target" / "debug" / "nexus-terminal"
STARTUP_MARKERS = (
    b"registered bundled Hack terminal font family",
    b"Nexus Terminal",
)
STARTUP_TIMEOUT_S = 45.0
LOG_TAIL_BYTES = 256 * 1024


def window_for_pid(pid: int) -> dict | None:
    """Return the largest on-screen Nexus window as a plain dict.

    `kCGWindowOwnerPID` casts have been unreliable on recent macOS builds (the shutdown probe
    hit the same problem), so the owner name is the primary match. Only one harness instance runs
    at a time, which makes that safe; the pid is still recorded for diagnostics.
    """
    swift = """
import CoreGraphics
import Foundation
let pid = Int32(CommandLine.arguments[1])!
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
var best: [String: Any]? = nil
var bestArea = 0.0
for w in list {
    guard (w[kCGWindowLayer as String] as? Int) == 0 else { continue }
    let owner = (w[kCGWindowOwnerName as String] as? String ?? "").lowercased()
    let ownerPid = w[kCGWindowOwnerPID as String] as? Int32 ?? -1
    guard owner.contains("nexus") || ownerPid == pid else { continue }
    let bounds = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
    let width = bounds["Width"] as? Double ?? 0
    let height = bounds["Height"] as? Double ?? 0
    if width * height > bestArea {
        bestArea = width * height
        best = w
    }
}
if let w = best {
    let bounds = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
    let payload: [String: Any] = [
        "number": w[kCGWindowNumber as String] as? Int ?? -1,
        "owner": w[kCGWindowOwnerName as String] as? String ?? "",
        "pid": w[kCGWindowOwnerPID as String] as? Int32 ?? -1,
        "x": bounds["X"] as? Double ?? 0,
        "y": bounds["Y"] as? Double ?? 0,
        "width": bounds["Width"] as? Double ?? 0,
        "height": bounds["Height"] as? Double ?? 0,
    ]
    let data = try! JSONSerialization.data(withJSONObject: payload, options: [])
    print(String(data: data, encoding: .utf8)!)
}
"""
    with tempfile.NamedTemporaryFile("w", suffix=".swift", delete=False) as handle:
        handle.write(swift)
        path = handle.name
    try:
        result = subprocess.run(
            ["swift", path, str(pid)],
            capture_output=True,
            text=True,
            timeout=120,
        )
    finally:
        os.unlink(path)
    output = result.stdout.strip().splitlines()
    if not output:
        return None
    try:
        return json.loads(output[-1])
    except json.JSONDecodeError:
        return None


def app_capture_at(directory: Path, started_wall: float, delay: float) -> Path | None:
    """Return the newest self-captured frame produced at or before `started_wall + delay`."""
    target = started_wall + delay
    candidates = []
    for path in directory.glob("app-*.png"):
        try:
            mtime = path.stat().st_mtime
        except OSError:
            continue
        if mtime <= target + 0.25:
            candidates.append((mtime, path))
    if not candidates:
        return None
    return max(candidates)[1]


def list_app_captures(directory: Path) -> list[dict]:
    captures = []
    for path in sorted(directory.glob("app-*.png")):
        try:
            stat = path.stat()
        except OSError:
            continue
        captures.append({"path": str(path), "mtime": stat.st_mtime, "bytes": stat.st_size})
    return captures


@dataclass
class Session:
    binary: Path
    home: Path
    log_path: Path
    capture_dir: Path
    commands: list[str] = field(default_factory=list)
    actions: list[str] = field(default_factory=list)
    resize_spec: str | None = None
    chunks: list[bytes] = field(default_factory=list)
    capture_interval_ms: int = 500
    capture_limit: int = 240
    master: int | None = None
    pid: int = -1
    done: threading.Event = field(default_factory=threading.Event)
    rss_samples: list[int] = field(default_factory=list)

    def _sample_memory(self) -> None:
        pid = self.pid
        while not self.done.is_set() and pid > 0:
            try:
                result = subprocess.run(
                    ["ps", "-o", "rss=", "-p", str(pid)],
                    capture_output=True,
                    text=True,
                    timeout=5,
                )
                value = result.stdout.strip()
                if value.isdigit():
                    self.rss_samples.append(int(value) * 1024)
            except (OSError, subprocess.SubprocessError):
                return
            self.done.wait(0.5)

    def start(self) -> bool:
        env = dict(os.environ)
        env.update(
            HOME=str(self.home),
            XDG_DATA_HOME=str(self.home / ".local" / "share"),
            XDG_CONFIG_HOME=str(self.home / ".config"),
            XDG_CACHE_HOME=str(self.home / ".cache"),
            NEXUS_VISUAL_TEST="1",
            NEXUS_VISUAL_TEST_CAPTURE_DIR=str(self.capture_dir),
            NEXUS_VISUAL_TEST_CAPTURE_INTERVAL_MS=str(self.capture_interval_ms),
            NEXUS_VISUAL_TEST_CAPTURE_LIMIT=str(self.capture_limit),
            NEXUS_VISUAL_TEST_COMMANDS="\n".join(self.commands),
            NEXUS_VISUAL_TEST_COMMAND_STARTUP_MS="2500",
            NEXUS_VISUAL_TEST_COMMAND_DELAY_MS="1500",
            NEXUS_VISUAL_TEST_ACTIONS="\n".join(self.actions),
            NEXUS_VISUAL_TEST_ACTION_STARTUP_MS="2500",
            NEXUS_VISUAL_TEST_ACTION_DELAY_MS="1500",
            **({"NEXUS_VISUAL_TEST_RESIZE": self.resize_spec} if self.resize_spec else {}),
            RUST_LOG="nexus_session=debug,nexus_terminal=debug,nexus_ui=info,nexus_app=info",
        )
        pid, master = pty.fork()
        if pid == 0:  # pragma: no cover - child process
            try:
                os.execvpe(str(self.binary), [str(self.binary)], env)
            except Exception as error:
                print(f"[visual-test] exec failed: {error}", file=sys.stderr)
                os._exit(127)
        self.pid, self.master = pid, master
        flags = fcntl.fcntl(master, fcntl.F_GETFL)
        fcntl.fcntl(master, fcntl.F_SETFL, flags | os.O_NONBLOCK)

        def reader() -> None:
            with self.log_path.open("wb") as sink:
                while not self.done.is_set():
                    try:
                        chunk = os.read(master, 65536)
                    except BlockingIOError:
                        time.sleep(0.02)
                        continue
                    except OSError as error:
                        if error.errno in (errno.EIO, errno.EBADF):
                            break
                        raise
                    if not chunk:
                        break
                    sink.write(chunk)
                    sink.flush()
                    self.chunks.append(chunk)

        threading.Thread(target=reader, daemon=True).start()
        threading.Thread(target=self._sample_memory, daemon=True).start()
        deadline = time.monotonic() + STARTUP_TIMEOUT_S
        while time.monotonic() < deadline:
            joined = b"".join(self.chunks)
            if any(marker in joined for marker in STARTUP_MARKERS):
                return True
            if self.pid > 0 and os.waitpid(self.pid, os.WNOHANG)[0] == self.pid:
                return False
            time.sleep(0.1)
        return False

    def stop(self) -> int | None:
        self.done.set()
        if self.pid <= 0:
            return None
        try:
            os.kill(self.pid, signal.SIGTERM)
        except ProcessLookupError:
            return None
        deadline = time.monotonic() + 8.0
        while time.monotonic() < deadline:
            try:
                waited, status = os.waitpid(self.pid, os.WNOHANG)
            except ChildProcessError:
                return None
            if waited == self.pid:
                return status
            time.sleep(0.1)
        try:
            os.kill(self.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        try:
            waited, status = os.waitpid(self.pid, os.WNOHANG)
            return status if waited == self.pid else None
        except ChildProcessError:
            return None


def log_tail(path: Path) -> str:
    if not path.is_file():
        return ""
    with path.open("rb") as handle:
        handle.seek(0, os.SEEK_END)
        size = handle.tell()
        handle.seek(max(0, size - LOG_TAIL_BYTES))
        return handle.read().decode(errors="replace")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default="/tmp/nexus-visual", help="output directory")
    parser.add_argument("--binary", default=str(BINARY), help="application binary")
    parser.add_argument(
        "--command",
        action="append",
        default=[],
        help="command run by the app itself (repeatable, scheduled 1.5 s apart)",
    )
    parser.add_argument(
        "--action",
        action="append",
        default=[],
        help="workspace action dispatched by name (repeatable, sent 1.5 s apart)",
    )
    parser.add_argument("--wait", type=float, default=8.0, help="seconds before the first screenshot")
    parser.add_argument(
        "--screenshot",
        action="append",
        default=[],
        help="NAME=SECONDS relative to launch, e.g. before=4 after=10 (repeatable)",
    )
    parser.add_argument("--resize", help="resize the real window to WxH after --resize-after seconds")
    parser.add_argument(
        "--resize-after",
        type=float,
        default=7.0,
        help="seconds after launch when --resize is applied",
    )
    parser.add_argument("--keep-home", action="store_true", help="keep the isolated HOME tree")
    parser.add_argument(
        "--capture-interval-ms",
        type=int,
        default=500,
        help="self-capture cadence in milliseconds (lower for motion frame analysis)",
    )
    parser.add_argument(
        "--capture-limit",
        type=int,
        default=240,
        help="maximum number of self-captured frames",
    )
    args = parser.parse_args()

    binary = Path(args.binary).expanduser().resolve()
    if not binary.is_file():
        print(f"[visual-test] missing binary: {binary}", file=sys.stderr)
        return 2
    out = Path(args.out).expanduser().resolve()
    out.mkdir(parents=True, exist_ok=True)
    home = out / "home"
    if home.exists():
        shutil.rmtree(home)
    home.mkdir(parents=True)
    log_path = out / "application.log"

    shots = [("initial", args.wait)]
    for spec in args.screenshot:
        name, _, raw = spec.partition("=")
        try:
            shots.append((name or f"shot-{len(shots)}", float(raw)))
        except ValueError:
            print(f"[visual-test] ignoring malformed --screenshot {spec!r}", file=sys.stderr)

    requested_geometry = None
    resize_spec = None
    if args.resize:
        try:
            width, height = (int(part) for part in args.resize.lower().split("x", 1))
            requested_geometry = {"width": width, "height": height}
            resize_spec = f"{width}x{height}@{int(args.resize_after * 1000)}"
        except ValueError:
            print(f"[visual-test] ignoring malformed --resize {args.resize!r}", file=sys.stderr)

    capture_dir = out / "app-captures"
    if capture_dir.exists():
        shutil.rmtree(capture_dir)
    capture_dir.mkdir(parents=True)

    session = Session(
        binary=binary,
        home=home,
        log_path=log_path,
        capture_dir=capture_dir,
        commands=list(args.command),
        actions=list(args.action),
        resize_spec=resize_spec,
        capture_interval_ms=max(1, args.capture_interval_ms),
        capture_limit=max(1, args.capture_limit),
    )
    print(f"[visual-test] launching {binary} with HOME={home}")
    started_wall = time.time()
    if not session.start():
        print("[visual-test] FAIL: startup marker not seen; see application.log", file=sys.stderr)
        session.stop()
        return 2
    started = time.monotonic()

    sent = [
        {
            "command": command,
            "scheduled_at": round(2.5 + index * 1.5, 2),
        }
        for index, command in enumerate(args.command)
    ]

    window = None
    deadline = time.monotonic() + 20.0
    while time.monotonic() < deadline:
        window = window_for_pid(session.pid)
        if window:
            break
        time.sleep(0.5)
    if window is None:
        print("[visual-test] FAIL: no on-screen window found for the process", file=sys.stderr)

    screenshots: list[dict] = []
    for name, delay in shots:
        target = max(0.0, started + delay - time.monotonic())
        if target:
            time.sleep(target)
        source = app_capture_at(capture_dir, started_wall, time.monotonic() - started)
        if source is None:
            print(f"[visual-test] no self-capture yet for {name}", file=sys.stderr)
            screenshots.append({"name": name, "ok": False, "at": round(time.monotonic() - started, 2)})
            continue
        path = out / f"{name}.png"
        shutil.copyfile(source, path)
        screenshots.append(
            {
                "name": name,
                "path": str(path),
                "source": str(source),
                "ok": True,
                "at": round(time.monotonic() - started, 2),
            }
        )

    exit_status = session.stop()
    memory = {
        "samples": len(session.rss_samples),
        "peak_rss_bytes": max(session.rss_samples, default=None),
        "final_rss_bytes": (session.rss_samples[-1] if session.rss_samples else None),
    }
    captures = list_app_captures(capture_dir)
    manifest = {
        "format": "nexus-terminal.visual-test/1",
        "binary": str(binary),
        "isolated_home": str(home),
        "started_at_unix_s": started_wall,
        "capture_source": "app-render",
        "requested_geometry": requested_geometry,
        "window": window,
        "commands": sent,
        "actions": [
            {"action": action, "scheduled_at": round(2.5 + index * 1.5, 2)}
            for index, action in enumerate(args.action)
        ],
        "app_captures": captures,
        "screenshots": screenshots,
        "memory": memory,
        "exit_status": exit_status,
        "log_tail": log_tail(log_path),
        "home_retained": args.keep_home,
    }
    manifest_path = out / "manifest.json"
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"[visual-test] manifest: {manifest_path}")
    if captures:
        print(f"[visual-test] app captures: {len(captures)} frame(s) in {capture_dir}")
    if any(s["ok"] for s in screenshots):
        print("[visual-test] screenshots: " + ", ".join(s["path"] for s in screenshots if s["ok"]))

    if window is None or not captures:
        status = 3
    else:
        status = 0
    if not args.keep_home:
        shutil.rmtree(home, ignore_errors=True)
    return status


if __name__ == "__main__":
    sys.exit(main())
