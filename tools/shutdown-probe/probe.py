#!/usr/bin/env python3
"""Deterministic Ctrl+C / SIGINT shutdown probe for Nexus Terminal.

Reproduces exactly what a real terminal emulator does when the developer presses
Ctrl+C while `just dev` runs in the foreground:

1. allocate a pty, fork a session leader attached to it (setsid + TIOCSCTTY),
   exec either the built binary directly (`--mode direct`) or the full
   `scripts/dev-macos.sh` chain (`--mode dev`);
2. report the process tree plus whether the pty's foreground process group is
   the application's own group (delivery precondition);
3. type Ctrl+C into the master side, then escalate through kill -INT and
   kill -TERM if the process survives;
4. classify every failure so the fix can target delivery vs handling vs a hang
   inside exit teardown.

Stdlib only: pty, os, termios, subprocess. Exit code 0 means all stages passed.
"""

from __future__ import annotations

import argparse
import errno
import fcntl
import os
import pty
import signal
import struct
import subprocess
import sys
import termios
import time
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
DIRECT_BINARY = REPO_ROOT / "target" / "debug" / "nexus-terminal"
DEV_SCRIPT = REPO_ROOT / "scripts" / "dev-macos.sh"
STARTUP_MARKER = b"registered bundled Hack terminal font family"
STARTUP_TIMEOUT_S = 90.0


def make_controlling_pty(child_argv: list[str], env: dict[str, str]) -> tuple[int, int]:
    """Fork a child that owns a fresh pty like a real terminal host would."""
    pid, master = pty.fork()
    if pid == 0:
        # Child: session leader with the slave as its controlling terminal already
        # arranged by pty.fork(); wire stdio and exec the target.
        try:
            os.execvpe(child_argv[0], child_argv, env)
        except Exception as error:  # pragma: no cover - exec failure path
            print(f"[probe] exec failed: {error}", file=sys.stderr)
            os._exit(127)
    return pid, master


def drain_nonblocking(master: int, deadline: float) -> bytes:
    """Read everything currently available from the master without blocking."""
    chunks = bytearray()
    flags = fcntl.fcntl(master, fcntl.F_GETFL)
    fcntl.fcntl(master, fcntl.F_SETFL, flags | os.O_NONBLOCK)
    while time.monotonic() < deadline:
        try:
            chunk = os.read(master, 65536)
        except BlockingIOError:
            break
        except OSError as error:
            if error.errno in (errno.EIO, errno.EBADF):
                break
            raise
        if not chunk:
            break
        chunks.extend(chunk)
    fcntl.fcntl(master, fcntl.F_SETFL, flags)
    return bytes(chunks)


def wait_for_startup(master: int, log: list[bytes]) -> bool:
    deadline = time.monotonic() + STARTUP_TIMEOUT_S
    while time.monotonic() < deadline:
        chunk = drain_nonblocking(master, min(deadline, time.monotonic() + 0.5))
        if chunk:
            log.append(chunk)
            sys.stdout.write(chunk.decode(errors="replace"))
            sys.stdout.flush()
        if STARTUP_MARKER in b"".join(log):
            return True
    return False


def process_alive(pid: int) -> bool:
    try:
        waited, _ = os.waitpid(pid, os.WNOHANG)
    except ChildProcessError:
        return False
    return waited == 0


def wait_for_exit(pid: int, seconds: float) -> bool:
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if not process_alive(pid):
            return True
        time.sleep(0.1)
    return not process_alive(pid)


def reap(pid: int) -> tuple[int, int] | None:
    try:
        return os.waitpid(pid, os.WNOHANG)
    except ChildProcessError:
        return None


def ps_tree_line(pid: int) -> str:
    result = subprocess.run(
        ["ps", "-o", "pid,ppid,pgid,tpgid,sid,stat,command", "-p", str(pid)],
        capture_output=True,
        text=True,
    )
    return result.stdout.strip() or "<gone>"


def tty_foreground_group(master: int) -> int | None:
    try:
        return os.tcgetpgrp(master)
    except OSError:
        return None


def sample_stack(pid: int, tag: str) -> None:
    out = Path(f"/tmp/nexus-shutdown-probe-{tag}-{pid}.txt")
    subprocess.run(["sample", str(pid), "3", "-file", str(out)], check=False)
    print(f"[probe] sampled live stacks of {pid} -> {out}")


def send_interrupt_keystroke(master: int) -> None:
    # Mirror a real terminal: ^C is echoed by the host, ISIG converts it in-kernel.
    termios.tcflush(master, termios.TCIFLUSH)
    os.write(master, b"\x03")


def resize_pty(master: int, rows: int, cols: int) -> None:
    fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mode", choices=("direct", "dev"), default="direct")
    parser.add_argument("--startup-grace-s", type=float, default=6.0,
                        help="extra settle time after the startup marker")
    args = parser.parse_args()

    if args.mode == "direct":
        if not DIRECT_BINARY.exists():
            print(f"[probe] missing {DIRECT_BINARY}; build first", file=sys.stderr)
            return 2
        argv = [str(DIRECT_BINARY)]
    else:
        argv = [str(DEV_SCRIPT)]

    env = dict(os.environ)
    env.setdefault("RUST_LOG", "nexus=info")

    print(f"[probe] launching ({args.mode}): {argv}")
    pid, master = make_controlling_pty(argv, env)
    resize_pty(master, 30, 120)

    log: list[bytes] = []
    started = wait_for_startup(master, log)
    if not started:
        print(f"[probe] FAIL: startup marker not seen within "
              f"{STARTUP_TIMEOUT_S:.0f}s")
        os.killpg(os.getpgid(pid), signal.SIGKILL)
        return 2
    time.sleep(args.startup_grace_s)
    drain_nonblocking(master, time.monotonic() + 0.5)

    tpgid = tty_foreground_group(master)
    try:
        pgid = os.getpgid(pid)
    except ProcessLookupError:
        pgid = None
    print(f"[probe] process: {ps_tree_line(pid)}")
    print(f"[probe] pty foreground pgid={tpgid} app pgid={pgid} "
          f"delivery={'ok' if tpgid == pgid else 'MISCONFIGURED'}")

    verdict = "PASS"
    stages = (
        ("typed-ctrl-c", "typed Ctrl+C", lambda: send_interrupt_keystroke(master), 8.0),
        ("kill-int", "kill -INT", lambda: os.kill(pid, signal.SIGINT), 5.0),
        ("kill-term", "kill -TERM", lambda: os.kill(pid, signal.SIGTERM), 5.0),
    )
    for tag, label, action, grace in stages:
        action()
        exited = wait_for_exit(pid, grace)
        reap(pid)
        tail = drain_nonblocking(master, time.monotonic() + 0.5)
        if tail:
            sys.stdout.write(tail.decode(errors="replace"))
        print(f"[probe] stage {label}: {'exited' if exited else 'STILL ALIVE'}")
        if exited:
            break
        verdict = {
            "typed-ctrl-c": "DELIVERY-OR-HANDLING",
            "kill-int": "HANDLING",
            "kill-term": "HANDLING",
        }[tag]
        sample_stack(pid, tag)

    if not process_alive(pid):
        status = reap(pid)
        print(f"[probe] final waitpid: {status}")
    else:
        print(f"[probe] escalating to SIGKILL after failed stages")
        os.kill(pgid, signal.SIGKILL)
        reap(pid)

    print(f"[probe] VERDICT: {verdict}")
    return 0 if verdict == "PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
