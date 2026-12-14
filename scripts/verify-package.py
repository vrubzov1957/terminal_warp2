#!/usr/bin/env python3
"""Verify that a packaged Nexus build contains every runtime payload.

The packaging scripts call this after staging (and after creating the archive). The checks are
deliberately structural: executable magic, required payloads, plist metadata and archive members.
They run on the host that produced the package, so a missing daemon, CLI, Linux helper or resource
directory fails the release instead of being discovered by a user after download.

Usage:
    scripts/verify-package.py macos "dist/Nexus Terminal.app" \
        --archive dist/Nexus-Terminal-macos-unsigned.zip
    scripts/verify-package.py windows "dist/Nexus Terminal" \
        --archive dist/Nexus-Terminal-windows-portable.zip
    scripts/verify-package.py linux "dist/Nexus Terminal-linux-x86_64" \
        --archive dist/Nexus-Terminal-linux-x86_64.tar.gz
"""

from __future__ import annotations

import argparse
import os
import plistlib
import re
import platform
import struct
import sys
import tarfile
import zipfile
from pathlib import Path

MACHO_MAGICS = {
    b"\xcf\xfa\xed\xfe",  # 64-bit little-endian
    b"\xce\xfa\xed\xfe",  # 32-bit little-endian
    b"\xca\xfe\xba\xbe",  # universal, 32-bit slices
    b"\xca\xfe\xba\xbf",  # universal, 64-bit slices
}
ELF_X86_64 = 62
ELF_AARCH64 = 183

REPO_ROOT = Path(__file__).resolve().parents[1]


def workspace_version() -> str:
    text = (REPO_ROOT / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(
        r"^\[workspace\.package\][^\[]*?^version\s*=\s*\"([^\"]+)\"",
        text,
        re.MULTILINE | re.DOTALL,
    )
    if match is None:
        raise SystemExit("Cargo.toml: [workspace.package].version is missing")
    return match.group(1)
PE_X86_64 = 0x8664
PE_ARM64 = 0xAA64


def feature_set(value: str) -> set[str]:
    return {feature for feature in re.split(r"[,\s]+", value) if feature}


class Verifier:
    def __init__(
        self, platform_name: str, stage: Path, arch: str, features: set[str] | None = None
    ) -> None:
        self.platform = platform_name
        self.stage = stage
        self.arch = arch
        self.features = features or set()
        self.errors: list[str] = []
        self.checked = 0

    def fail(self, message: str) -> None:
        self.errors.append(message)

    def file(
        self,
        relative: str,
        *,
        kind: str | None = None,
        executable: bool = False,
    ) -> Path | None:
        path = self.stage / relative
        self.checked += 1
        if not path.is_file():
            self.fail(f"missing file: {relative}")
            return None
        if path.stat().st_size == 0:
            self.fail(f"empty file: {relative}")
            return None
        if executable and os.name != "nt" and not os.access(path, os.X_OK):
            self.fail(f"not executable: {relative}")
        if kind == "macho" and not is_macho(path):
            self.fail(f"not a Mach-O executable: {relative}")
        elif kind == "elf-x86_64" and elf_machine(path) != ELF_X86_64:
            self.fail(f"not an x86_64 ELF: {relative}")
        elif kind == "elf-native" and elf_machine(path) != native_elf_machine(self.arch):
            self.fail(f"not a {self.arch} ELF: {relative}")
        elif kind == "pe" and pe_machine(path) is None:
            self.fail(f"not a PE executable: {relative}")
        elif kind == "pe-native" and pe_machine(path) != native_pe_machine(self.arch):
            self.fail(f"not a {self.arch} PE: {relative}")
        elif kind == "dll" and pe_machine(path) is None:
            self.fail(f"not a PE DLL: {relative}")
        return path

    def directory(self, relative: str) -> None:
        path = self.stage / relative
        self.checked += 1
        if not path.is_dir():
            self.fail(f"missing directory: {relative}")
            return
        if not any(child.is_file() for child in path.rglob("*")):
            self.fail(f"empty directory: {relative}")

    def gated_directory(self, relative: str, feature: str) -> None:
        """Require an optional payload only when its feature is compiled in.

        The opposite is checked too: a build without the feature must not ship its catalog, so the
        folder cannot advertise a surface the binary cannot load.
        """
        path = self.stage / relative
        self.checked += 1
        if feature in self.features:
            self.directory(relative)
        elif path.exists():
            self.fail(
                f"unexpected directory: {relative} "
                f"(feature {feature!r} is not enabled for this package)"
            )

    def plist(self, relative: str, *, executable: str) -> None:
        path = self.file(relative)
        if path is None:
            return
        try:
            payload = plistlib.loads(path.read_bytes())
        except Exception as error:  # plistlib raises several parser-specific exceptions
            self.fail(f"invalid plist {relative}: {error}")
            return
        actual = payload.get("CFBundleExecutable")
        if actual != executable:
            self.fail(
                f"{relative}: CFBundleExecutable is {actual!r}, expected {executable!r}"
            )
        if not payload.get("CFBundleIdentifier"):
            self.fail(f"{relative}: CFBundleIdentifier is missing")
        version = payload.get("CFBundleShortVersionString")
        if not version:
            self.fail(f"{relative}: CFBundleShortVersionString is missing")
        elif version != workspace_version():
            self.fail(
                f"{relative}: CFBundleShortVersionString is {version!r}, "
                f"expected {workspace_version()!r} from Cargo.toml"
            )
        build = payload.get("CFBundleVersion")
        if not build or not str(build).isdigit():
            self.fail(f"{relative}: CFBundleVersion must be a build number")

    def verify_macos(self) -> None:
        self.file("Contents/MacOS/nexus-terminal", kind="macho", executable=True)
        self.file("Contents/MacOS/nexus-daemon", kind="macho", executable=True)
        self.file("Contents/MacOS/nexus", kind="macho", executable=True)
        self.file(
            "Contents/Resources/linux/x86_64/nexus-daemon",
            kind="elf-x86_64",
            executable=True,
        )
        self.file(
            "Contents/Resources/Nexus Server.app/Contents/MacOS/nexus-daemon",
            kind="macho",
            executable=True,
        )
        self.file(
            "Contents/Resources/Nexus Server.app/Contents/MacOS/nexus",
            kind="macho",
            executable=True,
        )
        self.plist("Contents/Info.plist", executable="nexus-terminal")
        self.plist(
            "Contents/Resources/Nexus Server.app/Contents/Info.plist",
            executable="nexus-daemon",
        )
        self.file("Contents/Resources/NexusTerminal.icns")
        self.file("Contents/Resources/licenses/Cactus-Engine-LICENSE.txt")
        self.file("Contents/Resources/licenses/Needle-LICENSE.txt")
        self.file("Contents/Resources/licenses/GPL-3.0.txt")
        self.file("Contents/Resources/licenses/THIRD_PARTY_NOTICES.txt")
        self.file("Contents/Resources/licenses/Apache-2.0.txt")
        self.file("Contents/_CodeSignature/CodeResources")
        for directory in ("themes", "shell-integration", "completions"):
            self.directory(f"Contents/Resources/{directory}")
        self.file("Contents/Resources/completions/commands.toml")
        self.file("Contents/Resources/completions/vendor/fig.toml")
        self.gated_directory("Contents/Resources/skills", "skills")
        self.gated_directory("Contents/Resources/mascot", "mascot")

    def verify_windows(self) -> None:
        self.file("nexus-terminal.exe", kind="pe-native", executable=True)
        self.file("nexus-daemon.exe", kind="pe-native", executable=True)
        self.file("nexus.exe", kind="pe-native", executable=True)
        self.file("ghostty-vt.dll", kind="dll")
        self.file("nexus-terminal.ico")
        self.file("README.txt")
        self.file(
            "Resources/linux/x86_64/nexus-daemon",
            kind="elf-x86_64",
            executable=True,
        )
        self.file("licenses/Cactus-Engine-LICENSE.txt")
        self.file("licenses/Needle-LICENSE.txt")
        self.file("licenses/GPL-3.0.txt")
        self.file("licenses/THIRD_PARTY_NOTICES.txt")
        self.file("licenses/Apache-2.0.txt")
        for directory in ("themes", "shell-integration", "completions"):
            self.directory(f"Resources/{directory}")
        self.file("Resources/completions/commands.toml")
        self.file("Resources/completions/vendor/fig.toml")
        self.gated_directory("Resources/skills", "skills")
        self.gated_directory("Resources/mascot", "mascot")

    def verify_linux(self) -> None:
        self.file("nexus-terminal", kind="elf-native", executable=True)
        self.file("nexus-daemon", kind="elf-native", executable=True)
        self.file("nexus", kind="elf-native", executable=True)
        self.file(
            "Resources/linux/x86_64/nexus-daemon",
            kind="elf-x86_64",
            executable=True,
        )
        self.file("README.txt")
        self.file("share/applications/nexus-terminal.desktop")
        self.file("share/icons/hicolor/256x256/apps/nexus-terminal.png")
        self.file("licenses/Cactus-Engine-LICENSE.txt")
        self.file("licenses/Needle-LICENSE.txt")
        self.file("licenses/GPL-3.0.txt")
        self.file("licenses/THIRD_PARTY_NOTICES.txt")
        self.file("licenses/Apache-2.0.txt")
        for directory in ("themes", "shell-integration", "completions"):
            self.directory(f"Resources/{directory}")
        self.file("Resources/completions/commands.toml")
        self.file("Resources/completions/vendor/fig.toml")
        self.gated_directory("Resources/skills", "skills")
        self.gated_directory("Resources/mascot", "mascot")

    def verify(self) -> bool:
        if not self.stage.is_dir():
            self.fail(f"staging directory does not exist: {self.stage}")
            return False
        getattr(self, f"verify_{self.platform}")()
        return not self.errors


def is_macho(path: Path) -> bool:
    try:
        return path.read_bytes()[:4] in MACHO_MAGICS
    except OSError:
        return False


def pe_machine(path: Path) -> int | None:
    try:
        data = path.read_bytes()
    except OSError:
        return None
    if len(data) < 0x40 or data[:2] != b"MZ":
        return None
    offset = struct.unpack_from("<I", data, 0x3C)[0]
    if offset + 6 > len(data) or data[offset : offset + 4] != b"PE\0\0":
        return None
    return struct.unpack_from("<H", data, offset + 4)[0]


def elf_machine(path: Path) -> int | None:
    try:
        data = path.read_bytes()[:20]
    except OSError:
        return None
    if len(data) < 20 or data[:4] != b"\x7fELF":
        return None
    return struct.unpack_from("<H", data, 18)[0]


def native_elf_machine(arch: str) -> int | None:
    return {"x86_64": ELF_X86_64, "aarch64": ELF_AARCH64}.get(arch)


def native_pe_machine(arch: str) -> int | None:
    return {"x86_64": PE_X86_64, "aarch64": PE_ARM64}.get(arch)


def native_arch() -> str:
    machine = platform.machine().lower()
    if machine in {"arm64", "aarch64"}:
        return "aarch64"
    return "x86_64"


def archive_names(path: Path) -> set[str]:
    if path.suffix.lower() == ".zip":
        with zipfile.ZipFile(path) as archive:
            return {name.replace("\\", "/") for name in archive.namelist()}
    if path.suffix.lower() in {".gz", ".tgz"} or path.name.endswith(".tar.gz"):
        with tarfile.open(path, "r:gz") as archive:
            return {
                member.name.replace("\\", "/").removeprefix("./")
                for member in archive.getmembers()
            }
    raise ValueError(f"unsupported archive type: {path}")


def verify_archive(path: Path, stage: Path, required: list[str]) -> list[str]:
    if not path.is_file():
        return [f"missing archive: {path}"]
    try:
        names = archive_names(path)
    except (OSError, ValueError, zipfile.BadZipFile, tarfile.TarError) as error:
        return [f"cannot read archive {path}: {error}"]
    prefix = f"{stage.name}/"
    return [
        f"archive is missing {prefix}{relative}"
        for relative in required
        if f"{prefix}{relative}" not in names
    ]


def required_files(platform_name: str) -> list[str]:
    if platform_name == "macos":
        return [
            "Contents/MacOS/nexus-terminal",
            "Contents/MacOS/nexus-daemon",
            "Contents/MacOS/nexus",
            "Contents/Resources/linux/x86_64/nexus-daemon",
            "Contents/Resources/Nexus Server.app/Contents/MacOS/nexus-daemon",
            "Contents/Resources/Nexus Server.app/Contents/MacOS/nexus",
            "Contents/Info.plist",
            "Contents/Resources/Nexus Server.app/Contents/Info.plist",
        ]
    if platform_name == "windows":
        return [
            "nexus-terminal.exe",
            "nexus-daemon.exe",
            "nexus.exe",
            "ghostty-vt.dll",
            "Resources/linux/x86_64/nexus-daemon",
            "nexus-terminal.ico",
            "README.txt",
        ]
    return [
        "nexus-terminal",
        "nexus-daemon",
        "nexus",
        "Resources/linux/x86_64/nexus-daemon",
        "share/applications/nexus-terminal.desktop",
        "share/icons/hicolor/256x256/apps/nexus-terminal.png",
        "README.txt",
    ]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=("macos", "windows", "linux"))
    parser.add_argument("stage", type=Path, help="staged bundle or portable folder")
    parser.add_argument("--archive", type=Path, help="zip/tar.gz produced from the stage")
    parser.add_argument(
        "--features",
        default="",
        help="comma- or space-separated optional app features built into this package",
    )
    parser.add_argument(
        "--arch",
        default=native_arch(),
        choices=("x86_64", "aarch64"),
        help="expected runner architecture (defaults to this host)",
    )
    args = parser.parse_args()

    stage = args.stage.expanduser().resolve()
    verifier = Verifier(args.platform, stage, args.arch, feature_set(args.features))
    ok = verifier.verify()
    if args.archive is not None:
        archive = args.archive.expanduser().resolve()
        for error in verify_archive(archive, stage, required_files(args.platform)):
            verifier.fail(error)

    if verifier.errors:
        print(f"[verify-package] FAIL: {args.platform} {stage}", file=sys.stderr)
        for error in verifier.errors:
            print(f"  - {error}", file=sys.stderr)
        return 1
    suffix = f", archive {args.archive}" if args.archive else ""
    print(
        f"[verify-package] OK: {args.platform} {stage} "
        f"({verifier.checked} checks{suffix})"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
