#!/usr/bin/env python3
"""Map cached public CLI datasets into weak Nexus semantic training rows.

The importer is intentionally conservative: external examples can enrich language coverage only
when their command structure maps to an existing, human-reviewed Nexus action. Unmapped commands
are ignored and can be audited separately; external data never creates a runtime recipe.
"""

from __future__ import annotations

import json
import re
import shlex
import tomllib
from collections import Counter, defaultdict, deque
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CACHE = ROOT / ".intent-data" / "sources"
GENERATED = ROOT / ".intent-data" / "generated"
OUTPUT = GENERATED / "external-actions.jsonl"
CAPABILITIES = GENERATED / "external-capabilities.json"
MAPPING = tomllib.loads(
    Path(__file__).with_name("source-action-map.toml").read_text(encoding="utf-8")
)["mapping"]
CATALOG = tomllib.loads(
    (ROOT / "assets/intent/command-recipes.toml").read_text(encoding="utf-8")
)
FAMILY = {recipe["id"]: recipe["family"] for recipe in CATALOG["recipe"]}

MAX_EXTERNAL_ROWS_PER_ACTION_SOURCE = 24


def balanced_weak_rows(rows: list[dict]) -> list[dict]:
    """Keep weak supervision diverse without letting frequent commands dominate training.

    tldr contains many translations/pages for common commands. A simple global row cap still lets
    one action/source dominate because the first language encountered can consume the entire cap.
    Round-robin language buckets keep the weak corpus multilingual while bounding every semantic
    action/source pair.
    """
    unique: dict[tuple[str, str, str, str], dict] = {}
    for row in rows:
        normalized = " ".join(row["text"].lower().split())
        key = (normalized, row["action"], row["language"], row["source"])
        unique.setdefault(key, row)

    grouped: dict[tuple[str, str], dict[str, deque[dict]]] = defaultdict(
        lambda: defaultdict(deque)
    )
    for row in sorted(
        unique.values(),
        key=lambda item: (
            item["action"],
            item["source"],
            item["language"],
            item["text"],
        ),
    ):
        grouped[(row["action"], row["source"])][row["language"]].append(row)

    selected: list[dict] = []
    for key in sorted(grouped):
        by_language = grouped[key]
        languages = sorted(by_language)
        count = 0
        while count < MAX_EXTERNAL_ROWS_PER_ACTION_SOURCE:
            progressed = False
            for language in languages:
                bucket = by_language[language]
                if not bucket:
                    continue
                selected.append(bucket.popleft())
                count += 1
                progressed = True
                if count >= MAX_EXTERNAL_ROWS_PER_ACTION_SOURCE:
                    break
            if not progressed:
                break
    return selected


def command_tokens(command: str) -> list[str]:
    cleaned = command.replace("{{", "").replace("}}", "")
    try:
        tokens = shlex.split(cleaned)
    except ValueError:
        tokens = cleaned.split()
    while tokens and tokens[0] in {"sudo", "doas", "env", "command"}:
        tokens.pop(0)
    return tokens


def map_command(command: str) -> str | None:
    tokens = command_tokens(command)
    if not tokens:
        return None
    binary = Path(tokens[0]).name.lower()
    normalized = [binary, *(token.lower() for token in tokens[1:])]
    # High-confidence structural special cases. External examples are weak supervision only; if a
    # command does more than the bounded Nexus action, skip it instead of teaching a misleading
    # intent.
    if binary == "ssh":
        advanced = {"-l", "-r", "-d", "-j", "-n", "-t", "-w"}
        if any(token.lower() in advanced for token in tokens[1:]):
            return None
        if any("command" in token.lower() for token in tokens[1:]):
            return None
        return "remote.ssh_connect"
    if binary == "systemctl" and len(normalized) >= 2:
        return {
            "status": "service.status",
            "start": "service.start",
            "stop": "service.stop",
            "restart": "service.restart",
        }.get(normalized[1])
    if binary == "journalctl":
        return (
            "service.logs"
            if any(
                token in {"-u", "--unit"} or token.startswith("--unit=")
                for token in normalized[1:]
            )
            else "logs.system"
        )
    if binary == "ip" and len(normalized) >= 2:
        if normalized[1] in {"route", "r"}:
            return "net.routes"
        if normalized[1] in {"address", "addr", "a", "link"}:
            return "net.interfaces"
    if binary in {"ifconfig", "ipconfig"}:
        return "net.interfaces"
    if binary == "route":
        return "net.routes"
    if binary == "netstat":
        return (
            "net.routes"
            if any(token in {"-r", "--route"} for token in normalized[1:])
            else "net.list_tcp"
        )
    if binary == "ss":
        return (
            "net.find_port"
            if any("sport" in token or "dport" in token for token in normalized[1:])
            else "net.list_tcp"
        )
    if binary == "curl":
        if any(token in {"-i", "--head", "-I"} for token in tokens[1:]):
            return "web.headers"
        if any(
            token in {"-o", "-O", "--output", "--remote-name"} for token in tokens[1:]
        ):
            return "web.download"
        return None
    if binary == "lsof" and any("-i" in token for token in tokens[1:]):
        # `lsof -i` is a list operation; port inspection requires a concrete/placeholder selector.
        return (
            "net.find_port"
            if re.search(r"-i(?:tcp|udp)?:?[^\s]*(:|port)", command, re.IGNORECASE)
            or re.search(r":(?:\d+|\{?\{?port)", command, re.IGNORECASE)
            else "net.list_tcp"
        )
    if binary == "ffmpeg":
        lowered = command.lower()
        if "-vn" in tokens or re.search(r"\.(mp3|wav|flac)(?:\s|$|`)", lowered):
            return "media.extract_audio"
        if re.search(r"\.mp4(?:\s|$|`)", lowered):
            return "media.video_mp4"
        return None
    if binary in {"magick", "convert"}:
        if len(normalized) > 1 and normalized[1] == "identify":
            return "image.identify"
        if any(
            token in {"-resize", "-scale", "-thumbnail"} for token in normalized[1:]
        ):
            return "image.resize"
        return "image.convert"
    if binary == "identify":
        return "image.identify"
    if (
        binary in {"python", "python3"}
        and len(normalized) >= 3
        and normalized[1:3] == ["-m", "venv"]
    ):
        return "python.venv"
    if (
        binary in {"python", "python3"}
        and len(normalized) >= 3
        and normalized[1:3] == ["-m", "json.tool"]
    ):
        return "json.pretty"
    if binary == "jq":
        filters = [token for token in normalized[1:] if not token.startswith("-")]
        return "json.pretty" if filters and filters[0] in {".", ".[]"} else None
    for mapping in MAPPING:
        prefix = [part.lower() for part in mapping["prefix"]]
        if normalized[: len(prefix)] == prefix:
            return mapping["action"]
    return None


def tldr_rows(root: Path) -> list[dict]:
    rows = []
    if not root.exists():
        return rows
    for path in root.glob("pages*/**/*.md"):
        top = path.relative_to(root).parts[0]
        language = "en" if top == "pages" else top.removeprefix("pages.")
        lines = path.read_text(encoding="utf-8", errors="ignore").splitlines()
        description = None
        for line in lines:
            if line.startswith("- "):
                description = line[2:].strip().replace("`", "")
                continue
            if description and line.startswith("`") and line.endswith("`"):
                command = line.strip("`").strip()
                action = map_command(command)
                if action:
                    rows.append(
                        {
                            "text": description,
                            "action": action,
                            "family": FAMILY[action],
                            "language": language,
                            "source": "tldr",
                            "quality": "weak_human",
                        }
                    )
                description = None
    return rows


def nl2bash_rows(root: Path) -> list[dict]:
    nl = root / "data" / "bash" / "all.nl"
    cm = root / "data" / "bash" / "all.cm"
    if not nl.exists() or not cm.exists():
        return []
    rows = []
    for text, command in zip(
        nl.read_text(encoding="utf-8", errors="ignore").splitlines(),
        cm.read_text(encoding="utf-8", errors="ignore").splitlines(),
    ):
        action = map_command(command)
        if action and text.strip():
            rows.append(
                {
                    "text": text.strip(),
                    "action": action,
                    "family": FAMILY[action],
                    "language": "en",
                    "source": "nl2bash",
                    "quality": "weak_mapped",
                }
            )
    return rows


def fig_capabilities(root: Path) -> dict:
    # Fig is used as command-knowledge inventory rather than direct semantic training. File names
    # are stable command identifiers even when TypeScript object shapes evolve.
    src = root / "src"
    commands = (
        sorted(
            {path.stem for path in src.glob("*.ts") if not path.stem.startswith("_")}
        )
        if src.exists()
        else []
    )
    return {"source": "fig", "command_count": len(commands), "commands": commands}


def main() -> None:
    rows = tldr_rows(CACHE / "tldr") + nl2bash_rows(CACHE / "nl2bash")
    output = sorted(
        balanced_weak_rows(rows),
        key=lambda row: (row["action"], row["source"], row["language"], row["text"]),
    )
    GENERATED.mkdir(parents=True, exist_ok=True)
    OUTPUT.write_text(
        "".join(json.dumps(row, ensure_ascii=False) + "\n" for row in output),
        encoding="utf-8",
    )
    CAPABILITIES.write_text(
        json.dumps(fig_capabilities(CACHE / "fig"), ensure_ascii=False, indent=2)
        + "\n",
        encoding="utf-8",
    )
    print(f"external weak action rows: {len(output)}")
    print(f"per source: {dict(Counter(row['source'] for row in output))}")
    print(f"per-action/source cap: {MAX_EXTERNAL_ROWS_PER_ACTION_SOURCE}")
    print(OUTPUT)


if __name__ == "__main__":
    main()
