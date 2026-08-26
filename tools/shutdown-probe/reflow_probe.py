#!/usr/bin/env python3
"""Reflow-on-resize probe driven through the app's NEXUS_REFLOW_PROBE hook.

The app (launched with NEXUS_REFLOW_PROBE=1) resizes its own window at t+10s
and t+15s. This harness launches it under a pty, types commands that produce
long wrapped output, screenshots the window before/between/after the programmatic
resizes, then reports whether the projection worker logged any reflow work.
"""

from __future__ import annotations

import errno
import fcntl
import os
import pty
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
BINARY = REPO_ROOT / "target" / "debug" / "nexus-terminal"
SHOT_DIR = Path("/tmp/nexus-reflow-shots")
LOG_PATH = Path("/tmp/nexus-reflow-probe.log")
STARTUP_MARKER = b"registered bundled Hack terminal font family"
STARTUP_TIMEOUT_S = 90.0


class Session:
    def __init__(self) -> None:
        self.chunks: list[bytes] = []
        self.master: int | None = None
        self.pid: int = -1
        self.done = threading.Event()

    def start(self) -> bool:
        env = dict(os.environ)
        env["RUST_LOG"] = "nexus_session=debug,nexus_terminal=debug,nexus_ui=info,nexus_app=info"
        env["NEXUS_REFLOW_PROBE"] = "1"
        pid, master = pty.fork()
        if pid == 0:
            try:
                os.execvpe(str(BINARY), [str(BINARY)], env)
            except Exception as error:  # pragma: no cover
                print(f"[probe] exec failed: {error}", file=sys.stderr)
                os._exit(127)
        self.pid, self.master = pid, master
        flags = fcntl.fcntl(master, fcntl.F_GETFL)
        fcntl.fcntl(master, fcntl.F_SETFL, flags | os.O_NONBLOCK)

        def reader() -> None:
            with LOG_PATH.open("wb") as sink:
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
        deadline = time.monotonic() + STARTUP_TIMEOUT_S
        while time.monotonic() < deadline:
            if STARTUP_MARKER in b"".join(self.chunks):
                return True
            time.sleep(0.1)
        return False

    def send_line(self, command: str) -> None:
        assert self.master is not None
        os.write(self.master, command.encode() + b"\r")


def window_id_for(pid: int) -> int | None:
    # kCGWindowOwnerPID casts proved unreliable on this macOS build; the owner NAME is a
    # stable match because only this probe's instance runs during capture.
    swift = """
import CoreGraphics
import Foundation
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
var best: (Int, Double) = (-1, 0)
for w in list {
    guard (w[kCGWindowLayer as String] as? Int) == 0 else { continue }
    let owner = (w[kCGWindowOwnerName as String] as? String ?? "").lowercased()
    guard owner.contains("nexus") else { continue }
    let number = w[kCGWindowNumber as String] as? Int ?? -1
    let bounds = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
    let width = bounds["Width"] as? Double ?? 0
    let height = bounds["Height"] as? Double ?? 0
    if width * height > best.1 { best = (number, width * height) }
}
if best.0 >= 0 { print(best.0) }
"""
    with tempfile.NamedTemporaryFile("w", suffix=".swift", delete=False) as handle:
        handle.write(swift)
        path = handle.name
    result = subprocess.run(["swift", path], capture_output=True, text=True, timeout=180)
    output = result.stdout.strip()
    return int(output.splitlines()[-1]) if output.isdigit() else None


def screenshot(window_id: int, path: Path) -> bool:
    result = subprocess.run(
        ["screencapture", "-x", "-o", f"-l{window_id}", str(path)],
        capture_output=True,
    )
    return result.returncode == 0 and path.exists()


def main() -> int:
    if not BINARY.exists():
        print(f"[probe] missing {BINARY}", file=sys.stderr)
        return 2
    SHOT_DIR.mkdir(exist_ok=True)

    print("[probe] launching app with NEXUS_REFLOW_PROBE=1 ...")
    session = Session()
    if not session.start():
        print("[probe] FAIL: startup marker not seen")
        return 2
    t0 = time.monotonic()
    print("[probe] startup ok; typing wrapped-output commands")
    while time.monotonic() - t0 < 4.0:
        time.sleep(0.2)
    session.send_line("seq -s '#' 1 400")
    while time.monotonic() - t0 < 6.5:
        time.sleep(0.2)
    session.send_line("echo second-$(seq -s '@' 1 260)")
    # Window is ~960x600 initially; probe resizes to 720x780 at t+10s.
    while time.monotonic() - t0 < 9.0:
        time.sleep(0.2)
    wid = window_id_for(session.pid)
    print(f"[probe] window id: {wid}")
    shot_a = SHOT_DIR / "a-before-resize.png"
    if wid is None or not screenshot(wid, shot_a):
        print(f"[probe] FAIL: no screenshot -> {shot_a}")
    while time.monotonic() - t0 < 13.5:
        time.sleep(0.2)
    shot_b = SHOT_DIR / "b-narrow.png"
    if wid is not None:
        screenshot(wid, shot_b)
    while time.monotonic() - t0 < 19.5:
        time.sleep(0.2)
    shot_c = SHOT_DIR / "c-wide.png"
    if wid is not None:
        screenshot(wid, shot_c)
    print(f"[probe] screenshots: {shot_a}, {shot_b}, {shot_c}")

    log_text = LOG_PATH.read_bytes().decode(errors="replace")
    keys = (
        "reflowed completed",
        "probe: programmatic",
        "resizing authoritative PTY",
        "PTY resize failed",
        "suppressed sub-cell PTY",
    )
    interesting = [
        line for line in log_text.splitlines() if any(k in line for k in keys)
    ]
    print(f"[probe] --- relevant log lines ({len(interesting)}) ---")
    for line in interesting[-30:]:
        print("   ", line[:160], "...", line[-120:] if len(line) > 300 else "")

    os.kill(session.pid, signal.SIGTERM)
    time.sleep(3.0)
    try:
        waited, status = os.waitpid(session.pid, os.WNOHANG)
        print(f"[probe] app exit: pid={waited} status={status}")
    except ChildProcessError:
        print("[probe] app already reaped")
    return 0


if __name__ == "__main__":
    sys.exit(main())
