#!/usr/bin/env python3
"""Audit the embedded translation catalogs.

English is the message id, so there is no `en.json`. Every catalog key must be an English
sentence that still appears in a `tr(...)` or `tr_args(...)` call. The audit fails on empty
values, duplicate keys, dead keys and placeholder mismatches, and reports coverage.

Usage:
    python3 scripts/i18n_catalog.py --check
    python3 scripts/i18n_catalog.py --report
    python3 scripts/i18n_catalog.py --check --report
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LOCALES = ROOT / "crates" / "nexus-i18n" / "assets" / "locales"
SOURCE_ROOTS = [ROOT / "crates"]
# `tr("...")`, `nexus_i18n::tr("...")`, and the argument form. Only literal ids are translatable;
# a dynamic id is a defect because the audit cannot see it and the catalog cannot name it.
TR_CALL = re.compile(
    r'\b(?:nexus_i18n::)?tr(?:_args)?\(\s*"((?:[^"\\]|\\.)*)"',
    re.MULTILINE,
)
# Palette labels are stored as data (`command!("id", "Label", …)`) and translated at render
# time, so the literal never appears inside a `tr` call. Treat every command label as a
# translatable id; the same applies to the settings navigation labels.
COMMAND_LABEL = re.compile(r'command!\(\s*"[^"]*",\s*"((?:[^"\\]|\\.)*)"')
SECTION_LABEL = re.compile(r'\(Self::\w+,\s*"((?:[^"\\]|\\.)*)"\)')
# Settings search rows and session menus store labels as data and translate at render time.
SEARCH_TITLE = re.compile(
    r'SettingsSearchEntry\s*\{[^}]*?\btitle:\s*"((?:[^"\\]|\\.)*)"', re.DOTALL
)
SEARCH_KEYWORDS = re.compile(
    r'SettingsSearchEntry\s*\{[^}]*?\bkeywords:\s*"((?:[^"\\]|\\.)*)"', re.DOTALL
)
SHORTCUT_LABEL = re.compile(r'shortcut!\(\s*"[^"]*",\s*"((?:[^"\\]|\\.)*)"')
SHORTCUT_GROUP = re.compile(
    r'shortcut!\(\s*"[^"]*",\s*"[^"]*",\s*"((?:[^"\\]|\\.)*)"'
)
SESSION_MENU_LABEL = re.compile(r'session_menu_row\(\s*"[^"]*",\s*"((?:[^"\\]|\\.)*)"')
PLACEHOLDER = re.compile(r"\{([a-zA-Z_][a-zA-Z0-9_]*)\}")
LOCALE_NAMES = {"ru": "Русский"}


def rust_string_literal(raw: str) -> str:
    """Decode the small escape set the Rust literals in this repository use."""
    return (
        raw.replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\r", "\r")
        .replace('\\"', '"')
        .replace("\\\\", "\\")
    )


def scan_ids() -> set[str]:
    ids: set[str] = set()
    for root in SOURCE_ROOTS:
        for path in root.rglob("*.rs"):
            if "target" in path.parts:
                continue
            try:
                text = path.read_text(encoding="utf-8")
            except UnicodeDecodeError:
                continue
            for match in TR_CALL.finditer(text):
                ids.add(rust_string_literal(match.group(1)))
            for match in COMMAND_LABEL.finditer(text):
                ids.add(rust_string_literal(match.group(1)))
            for match in SECTION_LABEL.finditer(text):
                ids.add(rust_string_literal(match.group(1)))
            for pattern in (
                SEARCH_TITLE,
                SEARCH_KEYWORDS,
                SHORTCUT_LABEL,
                SHORTCUT_GROUP,
                SESSION_MENU_LABEL,
            ):
                for match in pattern.finditer(text):
                    ids.add(rust_string_literal(match.group(1)))
    # Unit tests use deliberately absent ids to prove the English fallback. They are not UI
    # copy and must never be added to the shipped catalog.
    return {message_id for message_id in ids if not message_id.startswith("test-only:")}


def load_catalog(path: Path) -> tuple[dict[str, str], list[str]]:
    errors: list[str] = []
    duplicates: list[str] = []

    def pairs_hook(pairs: list[tuple[str, str]]) -> dict[str, str]:
        result: dict[str, str] = {}
        for key, value in pairs:
            if key in result:
                duplicates.append(key)
            result[key] = value
        return result

    try:
        raw = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=pairs_hook)
    except json.JSONDecodeError as error:
        return {}, [f"{path.name}: invalid JSON: {error}"]
    if not isinstance(raw, dict):
        return {}, [f"{path.name}: expected a JSON object"]
    catalog: dict[str, str] = {}
    for key, value in raw.items():
        if not isinstance(key, str) or not isinstance(value, str):
            errors.append(f"{path.name}: every key and value must be a string")
            continue
        if not key.strip():
            errors.append(f"{path.name}: empty message id")
            continue
        if not value.strip():
            errors.append(f"{path.name}: empty translation for {key!r}")
            continue
        catalog[key] = value
    for duplicate in sorted(set(duplicates)):
        errors.append(f"{path.name}: duplicate message id {duplicate!r}")
    return catalog, errors


def placeholder_set(text: str) -> set[str]:
    return set(PLACEHOLDER.findall(text))


def audit() -> tuple[list[str], list[str]]:
    errors: list[str] = []
    report: list[str] = []
    used = scan_ids()
    catalogs: dict[str, dict[str, str]] = {}
    for path in sorted(LOCALES.glob("*.json")):
        catalog, catalog_errors = load_catalog(path)
        errors.extend(catalog_errors)
        catalogs[path.stem] = catalog

    for language, catalog in catalogs.items():
        dead = sorted(set(catalog) - used)
        for key in dead:
            errors.append(f"{language}: dead key {key!r} is not used by any tr(...) call")
        for key, value in sorted(catalog.items()):
            source_slots = placeholder_set(key)
            translated_slots = placeholder_set(value)
            if source_slots != translated_slots:
                errors.append(
                    f"{language}: placeholder mismatch for {key!r}: "
                    f"{sorted(source_slots)} != {sorted(translated_slots)}"
                )
        translated = len(catalog)
        coverage = (translated / len(used) * 100.0) if used else 100.0
        name = LOCALE_NAMES.get(language, language)
        report.append(
            f"{language} ({name}): {translated} translated, "
            f"{len(used)} source ids, {coverage:.1f}% coverage"
        )

    if not catalogs:
        report.append("no catalogs found")
    return errors, report


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail on catalog defects")
    parser.add_argument("--report", action="store_true", help="print coverage")
    args = parser.parse_args()
    if not args.check and not args.report:
        parser.error("choose --check or --report")

    errors, report = audit()
    if args.report:
        for line in report:
            print(line)
    if errors:
        for error in errors:
            print(f"error: {error}", file=sys.stderr)
        return 1
    if args.check:
        print(f"i18n catalog check passed ({len(scan_ids())} source ids)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
