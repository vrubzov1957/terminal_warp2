#!/usr/bin/env python3
"""Current architecture contracts for the Nexus gate.

The iteration-58..127 validators were point-in-time checks: they asserted exact UI markers,
document paths and renderer internals that later iterations intentionally replaced. Keeping them
in the gate made `scripts/check.sh` red for many releases. They remain in `scripts/` for history,
but the gate now checks the invariants that still define the product. See ADR-0066.
"""

from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
failures = []


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8", errors="replace")


def require(path: str, markers: tuple[str, ...], label: str) -> None:
    text = read(path)
    missing = [marker for marker in markers if marker not in text]
    if missing:
        failures.append(f"{label}: {path} is missing {missing!r}")


def require_file(path: str, label: str) -> None:
    if not (ROOT / path).is_file():
        failures.append(f"{label}: missing {path}")


workspace = read("Cargo.toml")
if 'unsafe_code = "forbid"' not in workspace:
    failures.append("workspace must forbid unsafe code")
version_match = re.search(
    r"^\[workspace\.package\][^\[]*?^version\s*=\s*\"([^\"]+)\"",
    workspace,
    re.MULTILINE | re.DOTALL,
)
if version_match is None:
    failures.append("Cargo.toml: [workspace.package].version is missing")
elif not re.fullmatch(r"0\.1\.\d+", version_match.group(1)):
    failures.append(
        f"workspace version {version_match.group(1)!r} must be 0.1.<iteration>"
    )
for manifest in sorted(ROOT.glob("crates/*/Cargo.toml")):
    text = manifest.read_text(encoding="utf-8")
    if "version.workspace = true" not in text:
        failures.append(f"{manifest.relative_to(ROOT)}: version must come from the workspace")
for plist in ("packaging/macos/Info.plist", "packaging/macos/NexusServer-Info.plist"):
    text = read(plist)
    if "__NEXUS_VERSION__" not in text or "__NEXUS_BUILD__" not in text:
        failures.append(f"{plist}: version/build placeholders are missing")
    if "0.3.0" in text:
        failures.append(f"{plist}: hardcoded old version")
for script in ("scripts/package-macos.sh", "scripts/dev-macos.sh"):
    if "stamp-bundle-version.py" not in read(script):
        failures.append(f"{script}: does not stamp the bundle version")

require(
    "crates/nexus-ipc/src/platform.rs",
    ("pub enum LocalStream", "Tcp(std::net::TcpStream)", "pub fn connect_tcp", "pub fn bind"),
    "transport",
)
require(
    "crates/nexus-client/src/remote.rs",
    (
        "fn local_forward_target",
        "pub fn capture_command",
        "pub fn connect_remote",
        "SshTunnel",
    ),
    "remote client",
)
require(
    "crates/nexus-client/src/lib.rs",
    ("pub(crate) fn from_stream", "connect_to_as_with_tunnel", "ReplaceOutdated"),
    "daemon client",
)
require(
    "crates/nexus-cli/src/commands/layout.rs",
    ("SessionEndpoint::RemoteDaemon", "remote_host_id", "AppConfig::default()"),
    "remote layout",
)
if "ensure_local" in read("crates/nexus-cli/src/commands/layout.rs"):
    failures.append("layout commands must not reject remote endpoints")
require(
    "crates/nexus-cli/src/error.rs",
    ("Command = 1", "Usage = 2", "Target = 3", "Unavailable = 4"),
    "CLI exit codes",
)
require(
    "crates/nexus-cli/src/context.rs",
    ('"NEXUS_SERVER"', "is_remote", "remote_host_id"),
    "CLI context",
)
require(
    "crates/nexus-cli/src/commands/whoami.rs",
    ('"NEXUS_PANE_KEY"', '"NEXUS_SESSION_ID"', '"NEXUS_TAB_ID"', '"NEXUS_BIN_DIR"'),
    "CLI context export",
)
require(
    "crates/nexus-daemon/src/main.rs",
    ('"--print-endpoint"', '"--idle-timeout"', "Request::CreateOrAttachPane"),
    "daemon",
)
require(
    "crates/nexus-domain/src/config.rs",
    ("AppearanceMode::Dark",),
    "dark default",
)
require(
    "scripts/visual_test.py",
    ("--close-window-after-ms", "--relaunch", "--daemon"),
    "visual harness",
)
require(
    "scripts/package-windows.sh",
    ("nexus-daemon.exe", "nexus.exe"),
    "Windows package",
)

for adr in (
    "docs/adr/0064-windows-af-unix-daemon-transport.md",
    "docs/adr/0065-versioned-windows-daemon-staging.md",
    "docs/adr/0066-retire-point-in-time-validators.md",
    "docs/adr/0067-remote-daemon-forwarding.md",
    "docs/adr/0068-one-product-version.md",
):
    require_file(adr, "decision record")
require_file("docs/working/nexus-terminal-iteration-156K-working.md", "worklog")

check = read("scripts/check.sh")
for marker in ("scripts/static-validate.py", "scripts/validate-current.py"):
    if marker not in check:
        failures.append(f"check.sh does not run {marker}")
if "validate-iteration-" in check:
    failures.append("check.sh still runs retired point-in-time validators")

if failures:
    print("Current validation failed:", file=sys.stderr)
    for failure in failures:
        print(f"- {failure}", file=sys.stderr)
    raise SystemExit(1)
print("Current validation passed")
