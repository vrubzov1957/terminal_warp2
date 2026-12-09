#!/usr/bin/env python3
"""Developer/translator round trip for Nexus Terminal catalogs.

The developer exports the current English ids and any existing translation as one
self-describing task file. The translator edits the JSONL payload in place. The importer
validates ids and `{placeholders}` and writes the catalog.

Usage:
    python3 scripts/i18n_task.py --export --language ru --out /tmp/nexus-i18n
    python3 scripts/i18n_task.py --import --language ru --input /tmp/nexus-i18n/TRANSLATION-TASK.md
    python3 scripts/i18n_task.py --dry-run --language ru --input ...
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LOCALES = ROOT / "crates" / "nexus-i18n" / "assets" / "locales"
TASK_FILE = "TRANSLATION-TASK.md"
PAYLOAD_START = "```jsonl"
PAYLOAD_END = "```"

sys.path.insert(0, str(Path(__file__).resolve().parent))
from i18n_catalog import PLACEHOLDER, load_catalog, scan_ids  # noqa: E402


def catalog_path(language: str) -> Path:
    return LOCALES / f"{language}.json"


def export(language: str, out_dir: Path) -> Path:
    existing: dict[str, str] = {}
    path = catalog_path(language)
    if path.exists():
        existing, errors = load_catalog(path)
        if errors:
            for error in errors:
                print(f"error: {error}", file=sys.stderr)
            raise SystemExit(1)
    rows = []
    for message_id in sorted(scan_ids()):
        rows.append(
            {
                "id": message_id,
                "english": message_id,
                "translation": existing.get(message_id, ""),
                "placeholders": sorted(PLACEHOLDER.findall(message_id)),
            }
        )
    out_dir.mkdir(parents=True, exist_ok=True)
    target = out_dir / TASK_FILE
    payload = "\n".join(json.dumps(row, ensure_ascii=False) for row in rows)
    target.write_text(
        f"""# Nexus Terminal translation task: {language}

You are translating the Nexus Terminal interface from English into `{language}`.

Rules:

1. `id` and `english` are the same sentence. Do not change them.
2. Put the translation in `translation`. Keep every `{{placeholder}}` exactly as it appears in
   `english`; you may move it inside the sentence.
3. Keep keyboard shortcuts, command names and product names unchanged.
4. Use the same tone as the existing rows: short, direct, no trailing period in buttons.
5. Empty `translation` means "not translated yet"; the app shows English.
6. Do not add or remove rows.

Edit only the JSONL block below, then run:

```sh
python3 scripts/i18n_task.py --import --language {language} --input {target.name}
```

{PAYLOAD_START}
{payload}
{PAYLOAD_END}
""",
        encoding="utf-8",
    )
    print(f"exported {len(rows)} rows to {target}")
    return target


def read_payload(path: Path) -> list[dict[str, object]]:
    text = path.read_text(encoding="utf-8")
    start = text.find(PAYLOAD_START)
    end = text.find(PAYLOAD_END, start + len(PAYLOAD_START))
    if start < 0 or end < 0:
        raise SystemExit(f"{path}: missing {PAYLOAD_START} … {PAYLOAD_END} payload block")
    payload = text[start + len(PAYLOAD_START) : end].strip()
    rows = []
    for line_number, line in enumerate(payload.splitlines(), start=1):
        line = line.strip()
        if not line:
            continue
        try:
            row = json.loads(line)
        except json.JSONDecodeError as error:
            raise SystemExit(f"{path}:{line_number}: invalid JSON: {error}") from error
        if not isinstance(row, dict):
            raise SystemExit(f"{path}:{line_number}: expected an object")
        rows.append(row)
    return rows


def import_task(language: str, input_path: Path, dry_run: bool) -> None:
    rows = read_payload(input_path)
    known = scan_ids()
    catalog: dict[str, str] = {}
    errors: list[str] = []
    for row in rows:
        message_id = row.get("id")
        english = row.get("english")
        translation = row.get("translation", "")
        if not isinstance(message_id, str) or not isinstance(english, str):
            errors.append("row without string id/english")
            continue
        if message_id != english:
            errors.append(f"{message_id!r}: id and english differ")
        if message_id not in known:
            errors.append(f"{message_id!r}: id is not used by any tr(...) call")
        if not isinstance(translation, str):
            errors.append(f"{message_id!r}: translation must be a string")
            continue
        translation = translation.strip()
        if not translation:
            continue
        if PLACEHOLDER.findall(message_id) != PLACEHOLDER.findall(translation):
            errors.append(
                f"{message_id!r}: placeholder mismatch "
                f"{sorted(PLACEHOLDER.findall(message_id))} != "
                f"{sorted(PLACEHOLDER.findall(translation))}"
            )
        catalog[message_id] = translation

    if errors:
        for error in errors:
            print(f"error: {error}", file=sys.stderr)
        raise SystemExit(1)
    if dry_run:
        print(f"dry run: {len(catalog)} translations are valid")
        return
    path = catalog_path(language)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(dict(sorted(catalog.items())), ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
    )
    print(f"wrote {len(catalog)} translations to {path}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--export", action="store_true")
    mode.add_argument("--import", dest="import_task", action="store_true")
    mode.add_argument("--dry-run", action="store_true")
    parser.add_argument("--language", default="ru")
    parser.add_argument("--out", type=Path, default=Path("tmp/i18n"))
    parser.add_argument("--input", type=Path)
    args = parser.parse_args()

    if args.export:
        export(args.language, args.out)
        return 0
    if not args.input:
        parser.error("--import/--dry-run requires --input")
    import_task(args.language, args.input, args.dry_run)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
