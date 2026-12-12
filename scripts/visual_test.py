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
    scripts/visual-test.sh --out /tmp/nexus-visual \
        --external 'split=8=nexus split --json --cwd "$HOME"' \
        --assert-daemon-layout --relaunch --no-restored-actions

Exit codes: 0 success, 2 missing binary/startup failure, 3 no window/screenshot,
4 restored topology mismatch, 5 external command or layout check failed.
"""

from __future__ import annotations

import argparse
import errno
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from dataclasses import dataclass, field
from pathlib import Path

if sys.platform != "win32":  # pragma: no branch - one platform per run
    import fcntl
    import pty

REPO_ROOT = Path(__file__).resolve().parents[1]
EXE_SUFFIX = ".exe" if sys.platform == "win32" else ""
BINARY = REPO_ROOT / "target" / "debug" / f"nexus-terminal{EXE_SUFFIX}"
STARTUP_MARKERS = (
    b"registered bundled Hack terminal font family",
    b"Nexus Terminal",
)
STARTUP_TIMEOUT_S = 45.0
LOG_TAIL_BYTES = 256 * 1024


def window_for_pid(pid: int, want: str = "main") -> dict | None:
    """Return the largest on-screen Nexus window as a plain dict.

    `want` selects the main workspace or the dedicated Settings window. CGWindowName is only
    available to processes with Screen Recording permission, so this probe remains best-effort;
    app render captures (app-*/settings-*) are the actual screenshot source.

    Only macOS exposes a non-invasive window probe here. Windows and Linux runs rely on the
    application's own render captures, which the harness already records.

    `kCGWindowOwnerPID` casts have been unreliable on recent macOS builds (the shutdown probe
    hit the same problem), so the owner name is the primary match. Only one harness instance runs
    at a time, which makes that safe; the pid is still recorded for diagnostics.
    """
    if sys.platform != "darwin":
        return None
    swift = """
import CoreGraphics
import Foundation
let pid = Int32(CommandLine.arguments[1])!
let want = CommandLine.arguments.count > 2 ? CommandLine.arguments[2] : "main"
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
var best: [String: Any]? = nil
var bestArea = 0.0
for w in list {
    guard (w[kCGWindowLayer as String] as? Int) == 0 else { continue }
    let owner = (w[kCGWindowOwnerName as String] as? String ?? "").lowercased()
    let ownerPid = w[kCGWindowOwnerPID as String] as? Int32 ?? -1
    guard owner.contains("nexus") || ownerPid == pid else { continue }
    let name = (w[kCGWindowName as String] as? String ?? "").lowercased()
    if want == "settings" && !name.contains("settings") { continue }
    if want == "main" && name.contains("settings") { continue }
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
            ["swift", path, str(pid), want],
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


def app_capture_at(
    directory: Path, started_wall: float, delay: float, prefix: str = "app"
) -> Path | None:
    """Return the newest self-captured frame produced at or before `started_wall + delay`."""
    target = started_wall + delay
    candidates = []
    for path in directory.glob(f"{prefix}-*.png"):
        try:
            mtime = path.stat().st_mtime
        except OSError:
            continue
        if mtime <= target + 0.25:
            candidates.append((mtime, path))
    if not candidates:
        return None
    return max(candidates)[1]


def list_app_captures(directory: Path, prefix: str = "app") -> list[dict]:
    captures = []
    for path in sorted(directory.glob(f"{prefix}-*.png")):
        try:
            stat = path.stat()
        except OSError:
            continue
        captures.append({"path": str(path), "mtime": stat.st_mtime, "bytes": stat.st_size})
    return captures


def seed_ssh_keys(home: Path, source: Path) -> None:
    """Copy the minimal SSH client state so a real remote host can be reached."""
    target = home / ".ssh"
    target.mkdir(parents=True, exist_ok=True)
    for name in ("config", "known_hosts"):
        candidate = source / name
        if candidate.is_file():
            shutil.copy2(candidate, target / name)
    for candidate in source.glob("id_*"):
        if candidate.is_file():
            destination = target / candidate.name
            shutil.copy2(candidate, destination)
            destination.chmod(0o600)


def seed_remote_host(home: Path, spec: str) -> None:
    """Write one Nexus remote-host entry into the isolated `hosts.json`.

    `spec` is `label=endpoint`, where the endpoint is `ssh://user@host` (or a socket path).
    """
    import json
    import uuid

    label, _, endpoint = spec.partition("=")
    if not label or not endpoint:
        raise SystemExit(f"invalid --seed-remote-host {spec!r}; expected label=endpoint")
    data = app_data_dir(home)
    data.mkdir(parents=True, exist_ok=True)
    path = data / "hosts.json"
    inventory = {"schema_version": 1, "hosts": []}
    if path.is_file():
        try:
            inventory = json.loads(path.read_text(encoding="utf-8"))
        except json.JSONDecodeError:
            inventory = {"schema_version": 1, "hosts": []}
    inventory.setdefault("hosts", []).append(
        {
            "id": str(uuid.uuid4()),
            "label": label,
            "endpoints": [endpoint],
            "created_at_ms": 0,
        }
    )
    path.write_text(json.dumps(inventory, indent=2) + "\n", encoding="utf-8")


def seed_ssh_host(home: Path, spec: str) -> None:
    """Write one managed file-backed host into the isolated app data directory.

    `spec` is `label=user@host[:port]`. The on-disk shape matches
    `crates/nexus-ssh/src/store.rs` (`HostFile` + `HostFile.workspace` manifest).
    """
    import datetime
    import uuid

    label, _, address = spec.partition("=")
    if not label or not address:
        raise SystemExit(f"invalid --seed-ssh-host {spec!r}; expected label=user@host[:port]")
    platform = ""
    if "#" in address:
        address, _, platform = address.partition("#")
    user, _, host_port = address.rpartition("@")
    hostname, _, port_text = host_port.partition(":")
    port = int(port_text) if port_text else 22
    if not user or not hostname:
        raise SystemExit(f"invalid --seed-ssh-host {spec!r}; expected label=user@host[:port]")

    now = datetime.datetime.now(datetime.timezone.utc)
    stamp = [
        now.year,
        now.timetuple().tm_yday,
        now.hour,
        now.minute,
        now.second,
        now.microsecond * 1000,
        0,
        0,
        0,
    ]
    stamp_text = ",\n    ".join(str(part) for part in stamp)
    data = app_data_dir(home) / "infrastructure" / "default"
    hosts = data / "hosts"
    hosts.mkdir(parents=True, exist_ok=True)
    (data / "nexus.workspace.toml").write_text(
        "schema_version = 1\n"
        f'workspace_id = "{uuid.uuid4()}"\n'
        'name = "Nexus SSH Hosts"\n\n'
        "[paths]\n"
        'hosts = "hosts"\n',
        encoding="utf-8",
    )
    host_id = uuid.uuid4()
    slug = "".join(character if character.isalnum() else "-" for character in label.lower())
    (hosts / f"{slug}.{host_id.hex[:8]}.host.toml").write_text(
        "schema_version = 1\n"
        f'id = "{host_id}"\n'
        f'label = "{label}"\n'
        f'hostname = "{hostname}"\n'
        f"port = {port}\n"
        f'username = "{user}"\n'
        "tags = []\n"
        + (f'platform = "{platform}"\n' if platform else "")
        + "favorite = false\n"
        'auth_mode = "auto"\n'
        'remote_mode = "enhanced"\n'
        'host_key_policy = "ask"\n'
        f"created_at = [\n    {stamp_text},\n]\n"
        f"updated_at = [\n    {stamp_text},\n]\n",
        encoding="utf-8",
    )


def seed_ssh_host_folder(home: Path, spec: str) -> None:
    """Assign a folder to a previously seeded host (`LABEL=FOLDER`).

    The imported-config badge is driven by the folder name, so a visual run needs a way to
    reproduce it without touching the developer's real host inventory.
    """
    label, _, folder = spec.partition("=")
    if not label or not folder:
        raise SystemExit(
            f"invalid --seed-ssh-host-folder {spec!r}; expected label=folder"
        )
    hosts = app_data_dir(home) / "infrastructure" / "default" / "hosts"
    for path in hosts.rglob("*.host.toml"):
        text = path.read_text(encoding="utf-8")
        if f'label = "{label}"' not in text:
            continue
        escaped = folder.replace("\\", "\\\\").replace('"', '\\"')
        if "folder =" in text:
            text = re.sub(r'folder = "[^"]*"', f'folder = "{escaped}"', text, count=1)
        else:
            text = text.replace("favorite = false", f'folder = "{escaped}"\nfavorite = false', 1)
        path.write_text(text, encoding="utf-8")
        # The loader derives the folder from the on-disk directory, not only from the TOML
        # field, so move the host into the folder that the inventory displays.
        destination_dir = hosts / folder
        destination_dir.mkdir(parents=True, exist_ok=True)
        path.replace(destination_dir / path.name)
        return
    raise SystemExit(f"--seed-ssh-host-folder {spec!r}: no host labelled {label!r}")


def math_seconds(milliseconds: int) -> float:
    return max(0, milliseconds) / 1000.0


def app_data_dir(home: Path) -> Path:
    """Return the app data directory the isolated process will use.

    macOS uses `~/Library/Application Support/dev.nexus.NexusTerminal`. Linux derives its path
    from `XDG_DATA_HOME`. Windows ignores `HOME`, so the path lives under the isolated profile
    and is passed explicitly as `NEXUS_DATA_DIR`, which the shared `nexus_domain::paths`
    resolver honours.
    """
    if sys.platform == "win32":
        return home / "AppData" / "Local" / "dev.nexus.NexusTerminal"
    if sys.platform == "darwin":
        return home / "Library" / "Application Support" / "dev.nexus.NexusTerminal"
    return home / ".local" / "share" / "dev.nexus.NexusTerminal"


def app_config_dir(home: Path) -> Path:
    """Return the directory that owns `config.toml` for the isolated process."""
    if sys.platform == "win32":
        return home / "AppData" / "Roaming" / "dev.nexus.NexusTerminal"
    if sys.platform == "darwin":
        return home / "Library" / "Application Support" / "dev.nexus.NexusTerminal"
    return home / ".config" / "dev.nexus.NexusTerminal"


def app_cache_dir(home: Path) -> Path:
    """Return the cache directory for the isolated process."""
    if sys.platform == "win32":
        return home / "AppData" / "Local" / "dev.nexus.NexusTerminal" / "cache"
    if sys.platform == "darwin":
        return home / "Library" / "Caches" / "dev.nexus.NexusTerminal"
    return home / ".cache" / "dev.nexus.NexusTerminal"


def isolated_environment(home: Path) -> dict[str, str]:
    """Environment variables that keep every process inside the isolated profile."""
    return {
        "HOME": str(home),
        "USERPROFILE": str(home),
        "APPDATA": str(home / "AppData" / "Roaming"),
        "LOCALAPPDATA": str(home / "AppData" / "Local"),
        "XDG_DATA_HOME": str(home / ".local" / "share"),
        "XDG_CONFIG_HOME": str(home / ".config"),
        "XDG_CACHE_HOME": str(home / ".cache"),
        "NEXUS_DATA_DIR": str(app_data_dir(home)),
        "NEXUS_CONFIG_DIR": str(app_config_dir(home)),
        "NEXUS_CACHE_DIR": str(app_cache_dir(home)),
    }


def daemon_record(home: Path) -> Path:
    return app_data_dir(home) / "daemon" / "daemon.json"


def daemon_job_label(endpoint: str) -> str:
    """The launchctl label the client derives from the endpoint (FNV-1a, 64-bit)."""
    value = 0xCBF29CE484222325
    for byte in endpoint.encode("utf-8"):
        value ^= byte
        value = (value * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"dev.nexus.NexusTerminal.daemon.{value:016x}"


def stop_daemon(home: Path) -> None:
    """Stop the isolated background daemon so a visual run leaves no process behind.

    The daemon intentionally outlives the GUI, but the harness owns its isolated HOME and must
    reclaim it. On macOS the daemon runs as a transient launchd job (that is what lets it survive
    the GUI's loginwindow cleanup), so remove the job as well as signalling the recorded PID.
    """
    record = daemon_record(home)
    if not record.is_file():
        return
    try:
        payload = json.loads(record.read_text(encoding="utf-8"))
        pid = int(payload["pid"])
        endpoint = str(payload["endpoint"])
    except (OSError, ValueError, KeyError, TypeError):
        return
    if sys.platform == "win32":
        subprocess.run(
            ["taskkill", "/PID", str(pid), "/T", "/F"],
            capture_output=True,
            check=False,
        )
        return
    if sys.platform == "darwin":
        service = f"gui/{os.getuid()}/{daemon_job_label(endpoint)}"
        subprocess.run(
            ["/bin/launchctl", "bootout", service],
            capture_output=True,
            check=False,
        )
    try:
        os.kill(pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    deadline = time.monotonic() + 5.0
    while time.monotonic() < deadline:
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            return
        time.sleep(0.1)
    try:
        os.kill(pid, signal.SIGKILL)
    except ProcessLookupError:
        pass


def seed_project_workspace(home: Path, spec: str) -> Path:
    """Create `<root>/.nexus/workspace.toml` and register it in the isolated registry.

    `spec` is `PATH` or `NAME=PATH` (the name defaults to the directory name). The on-disk
    definition and the SQLite row mirror `crates/nexus-project-workspace`: the Workspaces side
    panel lists the seeded workspace on first launch, and opening it re-validates the config and
    re-registers it. The definition is deliberately execution-free (no env, no startup steps,
    default local session), so it does not require a trust prompt.
    """
    import sqlite3
    import uuid

    name, separator, raw_path = spec.partition("=")
    if not separator:
        name, raw_path = "", spec
    if not raw_path.strip():
        raise SystemExit(f"invalid --seed-project-workspace {spec!r}; expected [NAME=]PATH")

    root = Path(raw_path).expanduser().resolve()
    root.mkdir(parents=True, exist_ok=True)
    config_dir = root / ".nexus"
    config_dir.mkdir(parents=True, exist_ok=True)
    config_path = config_dir / "workspace.toml"

    workspace_id = None
    if config_path.is_file():
        for line in config_path.read_text(encoding="utf-8").splitlines():
            key, _, value = line.partition("=")
            if key.strip() == "workspace_id":
                workspace_id = value.strip().strip('"')
                break
    label = (name or root.name or "Project Workspace").strip()
    if not workspace_id:
        workspace_id = str(uuid.uuid4())
        config_path.write_text(
            "schema_version = 1\n"
            f'workspace_id = "{workspace_id}"\n'
            f'name = "{label}"\n'
            'description = "Seeded by the visual harness"\n',
            encoding="utf-8",
        )

    database = app_data_dir(home) / "project-workspaces.sqlite3"
    database.parent.mkdir(parents=True, exist_ok=True)
    connection = sqlite3.connect(database)
    try:
        connection.executescript(
            "CREATE TABLE IF NOT EXISTS project_workspace_registry ("
            " workspace_id TEXT PRIMARY KEY NOT NULL,"
            " root_path TEXT NOT NULL,"
            " config_path TEXT NOT NULL,"
            " name_cache TEXT NOT NULL,"
            " icon_cache TEXT,"
            " trust_state TEXT NOT NULL,"
            " execution_digest TEXT,"
            " pinned INTEGER NOT NULL DEFAULT 0,"
            " last_opened_at_ms INTEGER,"
            " last_seen_at_ms INTEGER,"
            " invalid INTEGER NOT NULL DEFAULT 0"
            ");"
            "CREATE UNIQUE INDEX IF NOT EXISTS project_workspace_registry_root_idx"
            " ON project_workspace_registry(root_path);"
        )
        now_ms = int(time.time() * 1000)
        connection.execute(
            "INSERT INTO project_workspace_registry("
            "workspace_id, root_path, config_path, name_cache, icon_cache, trust_state,"
            " execution_digest, pinned, last_opened_at_ms, last_seen_at_ms, invalid"
            ") VALUES(?,?,?,?,?,?,?,?,?,?,?)"
            " ON CONFLICT(workspace_id) DO UPDATE SET"
            " root_path=excluded.root_path, config_path=excluded.config_path,"
            " name_cache=excluded.name_cache, trust_state='trusted',"
            " last_opened_at_ms=excluded.last_opened_at_ms,"
            " last_seen_at_ms=excluded.last_seen_at_ms, invalid=0",
            (
                workspace_id,
                str(root),
                str(config_path),
                label,
                None,
                "trusted",
                None,
                0,
                now_ms,
                now_ms,
                0,
            ),
        )
        connection.commit()
    finally:
        connection.close()
    return root


@dataclass
class Session:
    binary: Path
    home: Path
    log_path: Path
    capture_dir: Path
    commands: list[str] = field(default_factory=list)
    actions: list[str] = field(default_factory=list)
    inputs: list[str] = field(default_factory=list)
    resize_spec: str | None = None
    input_startup_ms: int = 2500
    input_delay_ms: int = 700
    input_window: str = "main"
    command_startup_ms: int = 2500
    command_delay_ms: int = 1500
    action_startup_ms: int = 2500
    action_delay_ms: int = 1500
    topology_path: Path | None = None
    # Debug builds default to in-process sessions. `--daemon` forces the real client/server path
    # so a relaunch proves the PTY outlived the window instead of silently testing inproc.
    daemon: bool = False
    # >0 asks the GUI to perform a normal application quit (AppKit terminate) after this delay.
    # 0 keeps the harness-owned SIGTERM stop used by every run before iteration 156's lifecycle
    # fix. The app-quit path is the one that used to reap the daemon through loginwindow.
    quit_after_ms: int = 0
    # >0 closes the last window through the normal window path. On Windows the GUI then quits,
    # but a daemon-backed PTY must keep running for the relaunch.
    close_window_after_ms: int = 0
    chunks: list[bytes] = field(default_factory=list)
    capture_interval_ms: int = 500
    capture_limit: int = 240
    master: int | None = None
    proc: subprocess.Popen | None = None
    pid: int = -1
    daemon_pid: int | None = None
    done: threading.Event = field(default_factory=threading.Event)
    rss_samples: list[int] = field(default_factory=list)

    def _sample_memory(self) -> None:
        if sys.platform == "win32":
            return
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

    def _exited(self) -> bool:
        """Whether the app process has exited, without blocking."""
        if self.proc is not None:
            return self.proc.poll() is not None
        if self.pid <= 0:
            return True
        try:
            return os.waitpid(self.pid, os.WNOHANG)[0] == self.pid
        except ChildProcessError:
            return True

    def start(self) -> bool:
        env = dict(os.environ)
        env.update(isolated_environment(self.home))
        env.update(
            NEXUS_VISUAL_TEST="1",
            **({"NEXUS_SESSION_BACKEND": "daemon"} if self.daemon else {}),
            NEXUS_VISUAL_TEST_CAPTURE_DIR=str(self.capture_dir),
            NEXUS_VISUAL_TEST_CAPTURE_INTERVAL_MS=str(self.capture_interval_ms),
            NEXUS_VISUAL_TEST_CAPTURE_LIMIT=str(self.capture_limit),
            NEXUS_VISUAL_TEST_COMMANDS="\n".join(self.commands),
            NEXUS_VISUAL_TEST_COMMAND_STARTUP_MS=str(self.command_startup_ms),
            NEXUS_VISUAL_TEST_COMMAND_DELAY_MS=str(self.command_delay_ms),
            NEXUS_VISUAL_TEST_ACTIONS="\n".join(self.actions),
            NEXUS_VISUAL_TEST_ACTION_STARTUP_MS=str(self.action_startup_ms),
            NEXUS_VISUAL_TEST_ACTION_DELAY_MS=str(self.action_delay_ms),
            NEXUS_VISUAL_TEST_INPUT="\n".join(self.inputs),
            NEXUS_VISUAL_TEST_INPUT_STARTUP_MS=str(self.input_startup_ms),
            NEXUS_VISUAL_TEST_INPUT_DELAY_MS=str(self.input_delay_ms),
            NEXUS_VISUAL_TEST_INPUT_WINDOW=self.input_window,
            **({"NEXUS_VISUAL_TEST_RESIZE": self.resize_spec} if self.resize_spec else {}),
            **(
                {"NEXUS_VISUAL_TEST_QUIT_AFTER_MS": str(self.quit_after_ms)}
                if self.quit_after_ms > 0
                else {}
            ),
            **(
                {"NEXUS_VISUAL_TEST_CLOSE_WINDOW_AFTER_MS": str(self.close_window_after_ms)}
                if self.close_window_after_ms > 0
                else {}
            ),
            **(
                {"NEXUS_VISUAL_TEST_TOPOLOGY_PATH": str(self.topology_path)}
                if self.topology_path
                else {}
            ),
            RUST_LOG=(
                "nexus_session=debug,nexus_terminal=debug,nexus_ui=info,nexus_app=info,"
                "nexus_client=debug,nexus_daemon=info,nexus::scroll=debug,nexus::bootstrap=debug,"
                "nexus::tab_drag=debug,nexus::completion=debug"
            ),
        )
        if sys.platform == "win32":
            # Windows has no PTY fork. The app writes its log to stdout, which is all the
            # harness needs: scripted commands, actions and captures arrive through the
            # NEXUS_VISUAL_TEST_* environment, not through the console.
            self.proc = subprocess.Popen(
                [str(self.binary)],
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
            )
            self.pid = self.proc.pid

            def reader() -> None:
                assert self.proc is not None and self.proc.stdout is not None
                with self.log_path.open("wb") as sink:
                    while True:
                        # `read(n)` on a Windows pipe blocks until the buffer is full or the
                        # process exits, which would hide a startup marker for the whole run.
                        # `read1` returns as soon as any bytes are available.
                        chunk = self.proc.stdout.read1(65536)
                        if not chunk:
                            break
                        sink.write(chunk)
                        sink.flush()
                        self.chunks.append(chunk)

            threading.Thread(target=reader, daemon=True).start()
        else:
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
                # The daemon record can appear a few milliseconds after the first window
                # marker; poll briefly instead of recording a misleading None.
                record = daemon_record(self.home)
                deadline = time.monotonic() + 3.0
                while time.monotonic() < deadline:
                    if record.is_file():
                        try:
                            self.daemon_pid = int(
                                json.loads(record.read_text(encoding="utf-8"))["pid"]
                            )
                            break
                        except (OSError, ValueError, KeyError, TypeError):
                            pass
                    time.sleep(0.1)
                return True
            if self._exited():
                return False
            time.sleep(0.1)
        return False

    def stop(self) -> int | None:
        if self.pid <= 0:
            self.done.set()
            return None
        if self.proc is not None:
            # Both lifecycle hooks ask the GUI to exit on its own: a normal application quit and
            # the Windows window-close path (which also quits). Waiting for that path is the
            # point of the test, so do not terminate the process before it fires.
            if self.quit_after_ms > 0 or (
                sys.platform == "win32" and self.close_window_after_ms > 0
            ):
                try:
                    code = self.proc.wait(
                        timeout=max(15.0, self.close_window_after_ms / 1000.0 + 10.0)
                    )
                    self.done.set()
                    return code
                except subprocess.TimeoutExpired:
                    pass
            self.done.set()
            try:
                self.proc.terminate()
            except OSError:
                pass
            try:
                return self.proc.wait(timeout=8.0)
            except subprocess.TimeoutExpired:
                try:
                    self.proc.kill()
                except OSError:
                    pass
                try:
                    return self.proc.wait(timeout=5.0)
                except subprocess.TimeoutExpired:
                    return None
        if self.quit_after_ms > 0 or (
            sys.platform == "win32" and self.close_window_after_ms > 0
        ):
            # The GUI was asked to quit through the same AppKit path as Dock → Quit. Let it
            # finish and reap it; a timeout falls back to SIGTERM so a broken build cannot hang CI.
            deadline = time.monotonic() + max(
                15.0, self.close_window_after_ms / 1000.0 + 10.0
            )
            while time.monotonic() < deadline:
                try:
                    waited, status = os.waitpid(self.pid, os.WNOHANG)
                except ChildProcessError:
                    self.done.set()
                    return None
                if waited == self.pid:
                    self.done.set()
                    return status
                time.sleep(0.1)
        self.done.set()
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


def read_topology(path: Path) -> dict | None:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return None


def external_environment(home: Path, binary: Path, shim_dir: Path) -> dict[str, str]:
    """Environment for an out-of-process CLI command against the harness daemon.

    The CLI resolves the daemon from the same isolated HOME. A shim directory with a freshly
    linked `nexus` is prepended to PATH so the test never falls back to an installed older
    binary, and NEXUS_DAEMON_BIN points at the sibling daemon build for the autostart path.
    """
    env = dict(os.environ)
    env.update(isolated_environment(home))
    env.update(NEXUS_SESSION_BACKEND="daemon")
    entries = [str(shim_dir), str(binary.parent)]
    path = env.get("PATH", "")
    if path:
        entries.append(path)
    env["PATH"] = os.pathsep.join(entries)
    daemon_bin = binary.parent / f"nexus-daemon{EXE_SUFFIX}"
    if daemon_bin.is_file():
        env.setdefault("NEXUS_DAEMON_BIN", str(daemon_bin))
    return env


def parse_external_specs(specs: list[str]) -> list[tuple[str, float, str]]:
    parsed = []
    for spec in specs:
        name, sep, rest = spec.partition("=")
        raw_seconds, sep2, command = rest.partition("=")
        try:
            seconds = float(raw_seconds)
        except ValueError:
            raise SystemExit(
                f"invalid --external {spec!r}; expected NAME=SECONDS=COMMAND"
            ) from None
        if not sep or not sep2 or not name or not command:
            raise SystemExit(f"invalid --external {spec!r}; expected NAME=SECONDS=COMMAND")
        parsed.append((name, max(0.0, seconds), command))
    return parsed


def schedule_external_commands(
    specs: list[tuple[str, float, str]],
    env: dict[str, str],
    start_monotonic: float,
    timeout: float,
) -> tuple[list[threading.Thread], list[dict]]:
    """Run CLI commands in the isolated HOME without blocking the GUI observer."""
    results: list[dict] = []
    lock = threading.Lock()

    def worker(name: str, delay: float, command: str) -> None:
        wait = start_monotonic + delay - time.monotonic()
        if wait > 0:
            time.sleep(wait)
        started_at = round(time.monotonic() - start_monotonic, 2)
        record: dict = {
            "name": name,
            "command": command,
            "scheduled_at": round(delay, 2),
            "started_at": started_at,
            "exit_code": None,
            "ok": False,
            "stdout": "",
            "stderr": "",
        }
        try:
            completed = subprocess.run(
                command,
                shell=True,
                cwd=str(REPO_ROOT),
                env=env,
                capture_output=True,
                text=True,
                timeout=timeout,
            )
            record.update(
                exit_code=completed.returncode,
                ok=completed.returncode == 0,
                stdout=completed.stdout[-64 * 1024 :],
                stderr=completed.stderr[-64 * 1024 :],
            )
        except subprocess.TimeoutExpired as error:
            record.update(
                stderr=f"timed out after {timeout:.0f}s",
                stdout=(error.stdout or b"").decode(errors="replace")[-64 * 1024 :]
                if isinstance(error.stdout, bytes)
                else (error.stdout or "")[-64 * 1024 :],
            )
        except OSError as error:
            record.update(stderr=str(error))
        record["finished_at"] = round(time.monotonic() - start_monotonic, 2)
        with lock:
            results.append(record)

    threads = [
        threading.Thread(target=worker, args=(name, delay, command), daemon=True)
        for name, delay, command in specs
    ]
    for thread in threads:
        thread.start()
    return threads, results


def topology_pane_keys(topology: dict | None) -> list[str]:
    if not topology:
        return []
    keys = []
    for tab in topology.get("tabs", []):
        for pane in tab.get("panes", []):
            key = pane.get("pane_key")
            if key:
                keys.append(str(key))
    return keys


def external_layout_facts(results: list[dict]) -> dict:
    """Extract pane identities a CLI command printed plus the last daemon pane snapshot."""
    created: list[str] = []
    daemon_panes: list[str] | None = None
    for result in results:
        try:
            payload = json.loads(result.get("stdout", ""))
        except (TypeError, json.JSONDecodeError):
            continue
        if not isinstance(payload, dict):
            continue
        pane_key = payload.get("pane_key")
        if isinstance(pane_key, str) and pane_key:
            created.append(pane_key)
        panes = payload.get("panes")
        if isinstance(panes, list):
            snapshot = [
                str(pane.get("pane_key"))
                for pane in panes
                if isinstance(pane, dict) and pane.get("pane_key")
            ]
            daemon_panes = snapshot
    return {"created": created, "daemon_panes": daemon_panes}


def layout_checks(
    topology: dict | None,
    expected_keys: list[str],
    daemon_panes: list[str] | None = None,
) -> dict:
    keys = topology_pane_keys(topology)
    duplicates = sorted({key for key in keys if keys.count(key) > 1})
    missing = [key for key in expected_keys if key not in keys]
    checks: dict = {
        "pane_keys": keys,
        "duplicate_pane_keys": duplicates,
        "missing_expected_pane_keys": missing,
        "ok": bool(topology) and not duplicates and not missing,
    }
    if daemon_panes is not None:
        checks["daemon_pane_keys"] = daemon_panes
        checks["daemon_only_pane_keys"] = sorted(set(daemon_panes) - set(keys))
        checks["topology_only_pane_keys"] = sorted(set(keys) - set(daemon_panes))
        checks["daemon_matches_topology"] = set(daemon_panes) == set(keys)
        checks["ok"] = (
            checks["ok"]
            and checks["daemon_matches_topology"]
        )
    return checks


def topology_summary(topology: dict | None) -> dict | None:
    """Compare only what survives a restart deterministically.

    Non-active tabs stay dormant after restore until the user opens them, so their leaf list is
    not materialized yet. The active tab is the meaningful round-trip: count, kinds, focus and
    title.
    """
    if not topology:
        return None
    tabs = topology.get("tabs", [])
    active_index = topology.get("active_tab", 0)
    active = next((tab for tab in tabs if tab.get("index") == active_index), None)
    panes = active.get("panes", []) if active else []
    sessions = topology.get("sessions", [])
    active_session_id = topology.get("active_session")
    active_session = next(
        (session for session in sessions if session.get("id") == active_session_id),
        sessions[0] if sessions else None,
    )
    return {
        "tab_count": len(tabs),
        "active_tab": active_index,
        "session_count": len(sessions),
        "active_session": active_session_id,
        "active_session_label": (
            active_session.get("label") if active_session else None
        ),
        "active_session_tab_count": (
            active_session.get("tab_count") if active_session else None
        ),
        "active_title": active.get("title") if active else None,
        "active_pinned": active.get("pinned") if active else None,
        "pane_count": len(panes),
        "kinds": [pane.get("kind") for pane in panes],
        "projects": [pane.get("project") for pane in panes],
        "drafts": [pane.get("draft") for pane in panes],
        "focused_pane": active.get("focused_pane") if active else None,
    }


def compare_restored(before: dict | None, after: dict | None) -> tuple[bool, list[str]]:
    first = topology_summary(before)
    second = topology_summary(after)
    if first is None:
        return False, ["run 1 never wrote a topology manifest"]
    if second is None:
        return False, ["run 2 never wrote a topology manifest"]
    differences = [
        f"{key}: {first.get(key)!r} -> {second.get(key)!r}"
        for key in first
        if first.get(key) != second.get(key)
    ]
    return not differences, differences


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default="/tmp/nexus-visual", help="output directory")
    parser.add_argument("--binary", default=str(BINARY), help="application binary")
    parser.add_argument(
        "--cli-binary",
        help=(
            "CLI binary exposed to --external commands as `nexus` "
            "(defaults to the `nexus` next to --binary)"
        ),
    )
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
    parser.add_argument(
        "--input",
        action="append",
        default=[],
        help=(
            "synthetic input item, repeatable: key:ctrl-t, type:query, click:X,Y, rclick:X,Y, "
            "move:X,Y, drag:X1,Y1,X2,Y2, draghold:X1,Y1,X2,Y2, release:X,Y, "
            "scroll:X,Y,DX,DY[,lines] (pixels by default) "
            "(coordinates are GPUI window points, screenshot pixels / 2 on Retina)"
        ),
    )
    parser.add_argument(
        "--input-delay-ms",
        type=int,
        default=700,
        help="delay between synthetic input items",
    )
    parser.add_argument(
        "--input-startup-ms",
        type=int,
        default=2500,
        help="delay before the first synthetic input item (raise it when the shell boots slowly)",
    )
    parser.add_argument(
        "--seed-ssh",
        nargs="?",
        const="~/.ssh",
        help="copy SSH config/known_hosts/private keys from this directory into the isolated HOME",
    )
    parser.add_argument(
        "--seed-remote-host",
        action="append",
        default=[],
        metavar="LABEL=ENDPOINT",
        help="write one Nexus remote host into the isolated HOME hosts.json (repeatable)",
    )
    parser.add_argument(
        "--seed-ssh-host",
        action="append",
        default=[],
        metavar="LABEL=USER@HOST[:PORT]",
        help="write one managed SSH host into the isolated HOME (repeatable)",
    )
    parser.add_argument(
        "--seed-ssh-host-folder",
        action="append",
        default=[],
        metavar="LABEL=FOLDER",
        help=(
            "assign a folder (for example imported-ssh-config) to a seeded SSH host; "
            "the host must already be created with --seed-ssh-host (repeatable)"
        ),
    )
    parser.add_argument(
        "--side-panel",
        action="store_true",
        help=(
            "the binary was built with the opt-in `side-panel` feature; allow "
            "toggle-side-panel/open-ai-panel/open-session-launcher actions"
        ),
    )
    parser.add_argument(
        "--seed-project-workspace",
        action="append",
        default=[],
        metavar="[NAME=]PATH",
        help=(
            "create PATH/.nexus/workspace.toml and register it in the isolated "
            "project-workspace SQLite registry (repeatable)"
        ),
    )
    parser.add_argument(
        "--seed-history",
        action="append",
        default=[],
        help="command written to the isolated shell history before launch (repeatable)",
    )
    parser.add_argument(
        "--command-startup-ms",
        type=int,
        default=2500,
        help="delay before the first --command is submitted",
    )
    parser.add_argument(
        "--command-delay-ms",
        type=int,
        default=1500,
        help="delay between --command submissions",
    )
    parser.add_argument(
        "--action-startup-ms",
        type=int,
        default=2500,
        help="delay before the first --action is dispatched",
    )
    parser.add_argument(
        "--input-window",
        choices=("main", "settings"),
        default="main",
        help="deliver --input events to the main workspace or the Settings OS window",
    )
    parser.add_argument(
        "--action-delay-ms",
        type=int,
        default=1500,
        help="delay between --action dispatches",
    )
    parser.add_argument(
        "--window",
        choices=("main", "settings"),
        default="main",
        help="which window the self-captures and manifest describe (settings opens via --action)",
    )
    parser.add_argument("--wait", type=float, default=8.0, help="seconds before the first screenshot")
    parser.add_argument(
        "--seed-config",
        help=(
            "copy this TOML into the isolated profile as config.toml before launch; "
            "use it to exercise a non-default font size, line height or scroll mode"
        ),
    )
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
    parser.add_argument(
        "--daemon",
        action="store_true",
        help=(
            "force the background-daemon session backend (debug builds default to in-process); "
            "use with --relaunch to prove a PTY survives the window"
        ),
    )
    parser.add_argument(
        "--relaunch",
        action="store_true",
        help="start a second run on the same isolated HOME and assert the restored topology",
    )
    parser.add_argument(
        "--relaunch-wait",
        type=float,
        default=8.0,
        help="seconds before the restored-run screenshot",
    )
    parser.add_argument(
        "--external",
        action="append",
        default=[],
        metavar="NAME=SECONDS=COMMAND",
        help=(
            "run COMMAND in the isolated HOME at SECONDS after launch (repeatable). "
            "The CLI creates/adopts layout state while the GUI is open."
        ),
    )
    parser.add_argument(
        "--external-timeout",
        type=float,
        default=60.0,
        help="seconds before an --external command is killed",
    )
    parser.add_argument(
        "--external-settle-ms",
        type=int,
        default=6000,
        help="time for the GUI to adopt external layout changes before it is stopped",
    )
    parser.add_argument(
        "--no-restored-actions",
        action="store_true",
        help="do not replay --action UI toggles in the --relaunch run",
    )
    parser.add_argument(
        "--assert-daemon-layout",
        action="store_true",
        help=(
            "compare the last `nexus ls --panes --json` pane set from --external with the "
            "GUI topology"
        ),
    )
    parser.add_argument(
        "--quit-after-ms",
        type=int,
        default=0,
        help=(
            "ask the GUI to perform a normal application quit after N ms instead of stopping it "
            "with SIGTERM; the daemon must survive this path"
        ),
    )
    parser.add_argument(
        "--close-window-after-ms",
        type=int,
        default=0,
        help=(
            "close the GUI window through the normal window path after N ms; with --daemon and "
            "--relaunch this proves the daemon and its PTY survive a window close"
        ),
    )
    parser.add_argument(
        "--seed-file",
        action="append",
        default=[],
        metavar="SOURCE=DEST",
        help=(
            "copy SOURCE into the isolated HOME at DEST (a path relative to HOME) before launch; "
            "repeatable. Used to seed init.lua and other config fixtures."
        ),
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
    external_specs = parse_external_specs(args.external)

    if not args.side_panel:
        skipped = [
            action
            for action in args.action
            if action in {"toggle-side-panel", "open-ai-panel", "open-session-launcher"}
        ]
        if skipped:
            args.action = [action for action in args.action if action not in skipped]
            print(
                "[visual-test] skipping side-panel actions for the default build "
                f"(no side-panel feature): {', '.join(skipped)}",
                file=sys.stderr,
            )
        if args.seed_project_workspace:
            print(
                "[visual-test] note: project workspaces are only reachable when the binary is "
                "built with the side-panel feature (--side-panel)",
                file=sys.stderr,
            )

    binary = Path(args.binary).expanduser().resolve()
    if not binary.is_file():
        print(f"[visual-test] missing binary: {binary}", file=sys.stderr)
        return 2
    cli_binary = (
        Path(args.cli_binary).expanduser().resolve()
        if args.cli_binary
        else binary.parent / f"nexus{EXE_SUFFIX}"
    )
    if external_specs and not cli_binary.is_file():
        print(
            f"[visual-test] missing CLI binary for --external: {cli_binary}; "
            "build nexus-cli or pass --cli-binary",
            file=sys.stderr,
        )
        return 2
    out = Path(args.out).expanduser().resolve()
    out.mkdir(parents=True, exist_ok=True)
    home = out / "home"
    if home.exists():
        shutil.rmtree(home)
    home.mkdir(parents=True)
    # Git reads the developer's global ignore from `~/.config/git/ignore` (or XDG). Without a copy
    # in the isolated HOME, a file that the real shell ignores (for example
    # `.claude/settings.local.json`) appears untracked and every clean-repository screenshot shows
    # a false one-file changes badge. The copy is read-only input; the run still cannot modify the
    # developer's Git state.
    real_git_ignore = Path.home() / ".config" / "git" / "ignore"
    if real_git_ignore.is_file():
        isolated_git_ignore = home / ".config" / "git" / "ignore"
        isolated_git_ignore.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(real_git_ignore, isolated_git_ignore)
    if args.seed_config:
        seed_config = Path(args.seed_config).expanduser().resolve()
        if not seed_config.is_file():
            print(f"[visual-test] missing --seed-config file: {seed_config}", file=sys.stderr)
            return 2
        target_config = app_config_dir(home) / "config.toml"
        target_config.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(seed_config, target_config)
    shim_dir = out / "bin"
    if shim_dir.exists():
        shutil.rmtree(shim_dir)
    shim_dir.mkdir(parents=True)
    if cli_binary.is_file() and sys.platform != "win32":
        os.symlink(cli_binary, shim_dir / "nexus")
    if args.seed_history:
        # The picker merges Nexus history with the shell's own history files. Seeding them here
        # keeps the visual run independent of the developer's real `~/.zsh_history`.
        seed = "\n".join(args.seed_history) + "\n"
        (home / ".zsh_history").write_text(seed, encoding="utf-8")
        (home / ".bash_history").write_text(seed, encoding="utf-8")
    if args.seed_ssh:
        seed_ssh_keys(home, Path(args.seed_ssh).expanduser())
    for spec in args.seed_ssh_host:
        seed_ssh_host(home, spec)
    for spec in args.seed_ssh_host_folder:
        seed_ssh_host_folder(home, spec)
    for spec in args.seed_remote_host:
        seed_remote_host(home, spec)
    for spec in args.seed_file:
        source, separator, destination = spec.partition("=")
        if not separator or not source or not destination:
            raise SystemExit(f"invalid --seed-file {spec!r}; expected SOURCE=DEST")
        source_path = Path(source).expanduser()
        if not source_path.is_file():
            raise SystemExit(f"--seed-file source does not exist: {source_path}")
        destination_path = home / destination
        destination_path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source_path, destination_path)
    seeded_project_workspaces = [
        str(seed_project_workspace(home, spec)) for spec in args.seed_project_workspace
    ]
    for workspace_root in seeded_project_workspaces:
        print(f"[visual-test] seeded project workspace {workspace_root}")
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
        inputs=list(args.input),
        resize_spec=resize_spec,
        input_startup_ms=max(0, args.input_startup_ms),
        input_delay_ms=max(50, args.input_delay_ms),
        input_window=args.input_window,
        command_startup_ms=max(0, args.command_startup_ms),
        command_delay_ms=max(50, args.command_delay_ms),
        action_startup_ms=max(0, args.action_startup_ms),
        action_delay_ms=max(50, args.action_delay_ms),
        topology_path=out / "topology-run1.json",
        daemon=args.daemon,
        quit_after_ms=max(0, args.quit_after_ms),
        close_window_after_ms=max(0, args.close_window_after_ms),
        capture_interval_ms=max(1, args.capture_interval_ms),
        capture_limit=max(1, args.capture_limit),
    )
    print(f"[visual-test] launching {binary} with HOME={home}")
    if args.daemon:
        print("[visual-test] requested session backend: daemon")
    started_wall = time.time()
    if not session.start():
        print("[visual-test] FAIL: startup marker not seen; see application.log", file=sys.stderr)
        session.stop()
        return 2
    started = time.monotonic()
    external_env = external_environment(home, binary, shim_dir)
    external_threads, external_results = schedule_external_commands(
        external_specs,
        external_env,
        started,
        max(1.0, args.external_timeout),
    )

    sent = [
        {
            "command": command,
            "scheduled_at": round(
                math_seconds(args.command_startup_ms)
                + index * math_seconds(args.command_delay_ms),
                2,
            ),
        }
        for index, command in enumerate(args.command)
    ]

    window = None
    if sys.platform == "darwin":
        deadline = time.monotonic() + 20.0
        while time.monotonic() < deadline:
            window = window_for_pid(session.pid, args.window)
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
        capture_prefix = "settings" if args.window == "settings" else "app"
        source = app_capture_at(
            capture_dir, started_wall, time.monotonic() - started, capture_prefix
        )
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

    if external_threads:
        for thread in external_threads:
            thread.join(timeout=max(1.0, args.external_timeout) + 5.0)
        external_results.sort(key=lambda item: (item["scheduled_at"], item["name"]))
        if external_results:
            newest = max(item["finished_at"] for item in external_results)
            remaining = args.external_settle_ms / 1000.0 - (
                time.monotonic() - started - newest
            )
            if remaining > 0:
                time.sleep(remaining)

    exit_status = session.stop()
    memory = {
        "samples": len(session.rss_samples),
        "peak_rss_bytes": max(session.rss_samples, default=None),
        "final_rss_bytes": (session.rss_samples[-1] if session.rss_samples else None),
    }
    captures = list_app_captures(capture_dir)
    settings_captures = list_app_captures(capture_dir, "settings")
    restored: dict | None = None
    if args.relaunch:
        before = read_topology(out / "topology-run1.json")
        restored_capture_dir = out / "app-captures-restored"
        if restored_capture_dir.exists():
            shutil.rmtree(restored_capture_dir)
        restored_capture_dir.mkdir(parents=True)
        restored_log = out / "application-restored.log"
        restored_session = Session(
            binary=binary,
            home=home,
            log_path=restored_log,
            capture_dir=restored_capture_dir,
            # UI toggles (for example classic mode) describe how to *view* the restored session;
            # replay them so the second run reaches the same screen. Commands and typed input are
            # not replayed: the point is to observe the live PTY, not to run the workload twice.
            # Layout-mutating actions are also skipped with --no-restored-actions so the restored
            # run observes the daemon layout instead of creating a second split.
            actions=[] if args.no_restored_actions else list(args.action),
            resize_spec=resize_spec,
            input_delay_ms=max(50, args.input_delay_ms),
            command_startup_ms=max(0, args.command_startup_ms),
            command_delay_ms=max(50, args.command_delay_ms),
            action_startup_ms=max(0, args.action_startup_ms),
            action_delay_ms=max(50, args.action_delay_ms),
            topology_path=out / "topology-run2.json",
            daemon=args.daemon,
            quit_after_ms=max(0, args.quit_after_ms),
            capture_interval_ms=max(1, args.capture_interval_ms),
            capture_limit=max(1, args.capture_limit),
        )
        print(f"[visual-test] relaunching {binary} on the same HOME={home}")
        restored_started_wall = time.time()
        started_ok = restored_session.start()
        restored_window = None
        restored_screenshot: dict = {"name": "restored", "ok": False}
        if started_ok:
            restored_started = time.monotonic()
            if sys.platform == "darwin":
                deadline = time.monotonic() + 20.0
                while time.monotonic() < deadline:
                    restored_window = window_for_pid(restored_session.pid, "main")
                    if restored_window:
                        break
                    time.sleep(0.5)
            target = max(0.0, restored_started + args.relaunch_wait - time.monotonic())
            if target:
                time.sleep(target)
            source = app_capture_at(
                restored_capture_dir,
                restored_started_wall,
                time.monotonic() - restored_started,
            )
            if source is not None:
                path = out / "restored.png"
                shutil.copyfile(source, path)
                restored_screenshot = {
                    "name": "restored",
                    "path": str(path),
                    "source": str(source),
                    "ok": True,
                    "at": round(time.monotonic() - restored_started, 2),
                }
            else:
                print("[visual-test] no self-capture from the restored run", file=sys.stderr)
        restored_exit = restored_session.stop()
        after = read_topology(out / "topology-run2.json")
        matches, differences = compare_restored(before, after)
        restored = {
            "screenshot": restored_screenshot,
            "window": restored_window,
            "topology_path": str(out / "topology-run2.json"),
            "topology": after,
            "before": topology_summary(before),
            "after": topology_summary(after),
            "matches_run1": matches,
            "differences": differences,
            "captures": len(list_app_captures(restored_capture_dir)),
            "exit_status": restored_exit,
            "daemon_pid": restored_session.daemon_pid,
            "daemon_pid_reused": (
                session.daemon_pid is not None
                and restored_session.daemon_pid == session.daemon_pid
            ),
            "log_tail": log_tail(restored_log),
        }
        if not matches:
            print(
                "[visual-test] restored topology differs: " + "; ".join(differences),
                file=sys.stderr,
            )
    external_facts = external_layout_facts(external_results)
    run1_topology = read_topology(out / "topology-run1.json")
    run1_checks = layout_checks(
        run1_topology,
        external_facts["created"],
        external_facts["daemon_panes"] if args.assert_daemon_layout else None,
    )
    run2_checks = None
    if args.relaunch:
        run2_checks = layout_checks(
            read_topology(out / "topology-run2.json"),
            external_facts["created"],
            external_facts["daemon_panes"] if args.assert_daemon_layout else None,
        )
    external_ok = all(item["ok"] for item in external_results)
    layout_ok = run1_checks["ok"] and (run2_checks is None or run2_checks["ok"])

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
            {
                "action": action,
                "scheduled_at": round(
                    math_seconds(args.action_startup_ms)
                    + index * math_seconds(args.action_delay_ms),
                    2,
                ),
            }
            for index, action in enumerate(args.action)
        ],
        "input_window": args.input_window,
        "inputs": [
            {
                "input": item,
                "scheduled_at": round(
                    math_seconds(max(0, args.input_startup_ms))
                    + index * (max(50, args.input_delay_ms) / 1000),
                    2,
                ),
            }
            for index, item in enumerate(args.input)
        ],
        "seeded_project_workspaces": seeded_project_workspaces,
        "side_panel_feature": args.side_panel,
        "external_commands": external_results,
        "external_ok": external_ok,
        "external_created_pane_keys": external_facts["created"],
        "layout_checks": {"run1": run1_checks, "run2": run2_checks, "ok": layout_ok},
        "app_captures": captures,
        "settings_captures": settings_captures,
        "screenshots": screenshots,
        "memory": memory,
        "exit_status": exit_status,
        "requested_backend": "daemon" if args.daemon else "default",
        "close_window_after_ms": args.close_window_after_ms,
        "daemon_active": session.daemon_pid is not None,
        "daemon_pid": session.daemon_pid,
        "log_tail": log_tail(log_path),
        "restored": restored,
        "home_retained": args.keep_home,
    }
    manifest_path = out / "manifest.json"
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"[visual-test] manifest: {manifest_path}")
    if captures:
        print(f"[visual-test] app captures: {len(captures)} frame(s) in {capture_dir}")
    if settings_captures:
        print(f"[visual-test] settings captures: {len(settings_captures)} frame(s) in {capture_dir}")
    if any(s["ok"] for s in screenshots):
        print("[visual-test] screenshots: " + ", ".join(s["path"] for s in screenshots if s["ok"]))
    if restored and restored["screenshot"]["ok"]:
        print(f"[visual-test] restored screenshot: {restored['screenshot']['path']}")

    if args.daemon and session.daemon_pid is None:
        print(
            "[visual-test] FAIL: --daemon requested but the app stayed in-process",
            file=sys.stderr,
        )
    selected_captures = settings_captures if args.window == "settings" else captures
    if (
        sys.platform == "darwin" and window is None and args.window != "settings"
    ) or not selected_captures:
        # In settings mode the window probe is best-effort (CGWindowName may be redacted), so a
        # missing self-captured settings frame is the only hard evidence requirement.
        status = 3
    elif args.daemon and session.daemon_pid is None:
        status = 6
    elif args.relaunch and not (
        restored
        and restored["screenshot"]["ok"]
        and restored["matches_run1"]
        and (session.daemon_pid is None or restored["daemon_pid_reused"])
    ):
        status = 4
    else:
        status = 0
    if status == 0 and external_specs and not external_ok:
        print(
            "[visual-test] FAIL: an --external command exited non-zero; see manifest.json",
            file=sys.stderr,
        )
        status = 5
    if status == 0 and not layout_ok:
        print(
            "[visual-test] FAIL: layout checks failed; see manifest.json layout_checks",
            file=sys.stderr,
        )
        status = 5
    stop_daemon(home)
    if not args.keep_home:
        shutil.rmtree(home, ignore_errors=True)
    return status


if __name__ == "__main__":
    sys.exit(main())
