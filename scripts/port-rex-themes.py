#!/usr/bin/env python3
"""Generate the checked-in Rex theme data file.

Input:  tmp/rex-color-themes.json (extracted from the shipped Rex app)
Output: assets/themes/nexus-themes.json (embedded into the binary with include_str!)

One file holds every selectable theme: the three historical palettes (Legacy, Horizon, Horizon
Bright) and the 41 Rex themes. Runtime color values live here, not in Rust.

Why JSON and not TOML or Lua: the source is a nested array document, the app already links
serde_json, and the file is embedded and parsed exactly once at startup. A runtime directory or
a Luau dependency would add failure modes to the render path for no benefit. The 3 MB palette and
the Display P3 block stay out of the shipped file; only the sRGB colors used by the renderer are
kept.

The script is deterministic: run it after the reference file changes and commit both files.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_INPUT = REPO_ROOT / "tmp" / "rex-color-themes.json"
DEFAULT_OUTPUT = REPO_ROOT / "assets" / "themes" / "nexus-themes.json"


def hex_to_rgb(value: str) -> tuple[int, int, int]:
    value = value.strip().lstrip("#")
    return int(value[0:2], 16), int(value[2:4], 16), int(value[4:6], 16)


def rgb_to_hex(rgb: tuple[int, int, int]) -> str:
    return "#{:02x}{:02x}{:02x}".format(*rgb)


def mix(a: tuple[int, int, int], b: tuple[int, int, int], b_percent: int) -> tuple[int, int, int]:
    a_percent = 100 - b_percent
    return tuple((a[i] * a_percent + b[i] * b_percent) // 100 for i in range(3))



# Historical palettes migrated from the pre-154 Rust registry. They stay byte-identical so an
# upgrade never recolors an existing install. On regeneration an existing entry with the same key
# is preserved, which makes this list a seed rather than an override.
LEGACY_THEMES = [
    {
        "key": "nexus-eva-dim",
        "name": "Nexus Eva Dim (Legacy)",
        "appearance": "dark",
        "ui": {
            "background": "#2a3b4d",
            "surface": "#30465a",
            "surfaceRaised": "#384d60",
            "surfaceMuted": "#273b4e",
            "foreground": "#d7dde4",
            "muted": "#9aa9b6",
            "faint": "#708393",
            "accent": "#1dd6d3",
            "accentSoft": "#327a83",
            "pastelTeal": "#8fcfc9",
            "ipAddress": "#cba6f7",
            "success": "#83e178",
            "semanticCommandValid": "#5ee561",
            "semanticCommandInvalid": "#f05f68",
            "semanticSubcommand": "#17e1dc",
            "semanticExistingPath": "#7bad9b",
            "warning": "#f0c46c",
            "danger": "#ff6d7a",
            "dangerSoft": "#4b3545",
            "border": "#42586b",
            "activeBorder": "#5c7a91",
            "blockTint": "#33757c",
        },
        "terminal": {
            "background": "#2a3b4d",
            "foreground": "#9fa3a7",
            "cursor": "#17e1dc",
            "cursorText": "#2a3b4d",
            "selection": "#327a83",
            "selectionForeground": "#d7dde4",
            "ansi": [
                "#1d2b3a", "#d97d8b", "#5ee561", "#c8c858",
                "#17e1dc", "#b69ad8", "#7bad9b", "#9fa3a7",
                "#708393", "#ff899d", "#5ee561", "#e7d36f",
                "#8fb8c9", "#cba6f7", "#17e1dc", "#d7dde4",
            ],
        },
    },
    {
        "key": "horizon",
        "name": "Horizon",
        "appearance": "dark",
        "ui": {
            "background": "#1c1e26",
            "surface": "#232530",
            "surfaceRaised": "#2e303e",
            "surfaceMuted": "#16161c",
            "foreground": "#d5d8da",
            "muted": "#a6a9b8",
            "faint": "#8a8d97",
            "accent": "#ec697a",
            "accentSoft": "#5a2a33",
            "pastelTeal": "#59e1e3",
            "ipAddress": "#26bbd9",
            "success": "#27d797",
            "semanticCommandValid": "#27d797",
            "semanticCommandInvalid": "#f43e5c",
            "semanticSubcommand": "#b877db",
            "semanticExistingPath": "#27d797",
            "warning": "#fab795",
            "danger": "#f43e5c",
            "dangerSoft": "#4a2330",
            "border": "#2e303e",
            "activeBorder": "#6c6f93",
            "blockTint": "#232530",
        },
        "terminal": {
            "background": "#1c1e26",
            "foreground": "#d5d8da",
            "cursor": "#ec697a",
            "cursorText": "#1c1e26",
            "selection": "#5a2a33",
            "selectionForeground": "#d5d8da",
            "ansi": [
                "#16161c", "#e95678", "#29d398", "#fab795",
                "#26bbd9", "#ee64ac", "#59e1e3", "#d5d8da",
                "#6c6f93", "#ec6a88", "#3fdaa4", "#fbc3a7",
                "#3fc4de", "#f075b5", "#6be4e6", "#fdf0ed",
            ],
        },
    },
    {
        "key": "horizon-bright",
        "name": "Horizon Bright",
        "appearance": "light",
        "ui": {
            "background": "#ffffff",
            "surface": "#fafafb",
            "surfaceRaised": "#ececef",
            "surfaceMuted": "#ededef",
            "foreground": "#14141a",
            "muted": "#6b6b75",
            "faint": "#8a8d97",
            "accent": "#ec697a",
            "accentSoft": "#fbe0e4",
            "pastelTeal": "#1d8991",
            "ipAddress": "#26bbd9",
            "success": "#1eb980",
            "semanticCommandValid": "#1eb980",
            "semanticCommandInvalid": "#f43e5c",
            "semanticSubcommand": "#8a31b9",
            "semanticExistingPath": "#1eb980",
            "warning": "#b45309",
            "danger": "#f43e5c",
            "dangerSoft": "#fbe3e6",
            "border": "#e3e3e7",
            "activeBorder": "#b7bac7",
            "blockTint": "#f7f7f8",
        },
        "terminal": {
            "background": "#ffffff",
            "foreground": "#14141a",
            "cursor": "#8a31b9",
            "cursorText": "#ffffff",
            "selection": "#fbe0e4",
            "selectionForeground": "#14141a",
            "ansi": [
                "#14141a", "#da103f", "#1eb980", "#b45309",
                "#1d8991", "#8a31b9", "#0e7490", "#6b6b75",
                "#8a8d97", "#f43e5c", "#27d797", "#d97706",
                "#26bbd9", "#b877db", "#0e7490", "#14141a",
            ],
        },
    },
]

def theme_entry(theme: dict, summary: dict) -> dict:
    source = theme["source"]
    ui = summary["ui"]
    background = hex_to_rgb(ui["background"])
    raised = hex_to_rgb(ui["raised"])
    text = hex_to_rgb(ui["text"])
    text_secondary = hex_to_rgb(ui["textSecondary"])
    border = hex_to_rgb(ui["border"])
    accent = hex_to_rgb(ui["accent"])
    danger = hex_to_rgb(ui["danger"])
    ansi = source["ansi"]
    assert len(ansi) == 16, theme["id"]

    return {
        "key": theme["id"],
        "name": theme["name"],
        "appearance": theme["appearance"],
        "ui": {
            "background": ui["background"],
            "surface": ui["raised"],
            "surfaceRaised": rgb_to_hex(mix(raised, text, 7)),
            "surfaceMuted": ui["sidebar"],
            "foreground": ui["text"],
            "muted": ui["textSecondary"],
            "faint": rgb_to_hex(mix(text_secondary, background, 38)),
            "accent": ui["accent"],
            "accentSoft": rgb_to_hex(mix(background, accent, 22)),
            "pastelTeal": ansi[6],
            "ipAddress": ansi[5],
            "success": ui["success"],
            "semanticCommandValid": ui["success"],
            "semanticCommandInvalid": ui["danger"],
            "semanticSubcommand": ansi[5],
            "semanticExistingPath": ansi[6],
            "warning": ui["warning"],
            "danger": ui["danger"],
            "dangerSoft": rgb_to_hex(mix(background, danger, 18)),
            "border": ui["border"],
            "activeBorder": rgb_to_hex(mix(border, text_secondary, 45)),
            "blockTint": ui["pane"],
        },
        "terminal": {
            "background": ui["terminalBackground"],
            "foreground": source["foreground"],
            "cursor": source["cursor"],
            "cursorText": source["cursorText"],
            "selection": source["selectionBackground"],
            "selectionForeground": source["selectionForeground"],
            "ansi": ansi,
        },
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--input", type=Path, default=DEFAULT_INPUT)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    args = parser.parse_args()

    data = json.loads(args.input.read_text())
    themes = data["themes"]
    summaries = data["summary"]
    assert data["themeCount"] == len(themes) == len(summaries) == 41
    assert [theme["id"] for theme in themes] == [summary["id"] for summary in summaries]

    legacy = [dict(theme) for theme in LEGACY_THEMES]
    if args.output.exists():
        try:
            previous = json.loads(args.output.read_text())
            preserved = {
                theme["key"]: theme
                for theme in previous.get("themes", [])
                if theme.get("key") in {entry["key"] for entry in LEGACY_THEMES}
            }
            legacy = [preserved.get(theme["key"], theme) for theme in legacy]
        except (json.JSONDecodeError, OSError):
            pass

    document = {
        "schema": "nexus-terminal-themes/1",
        "source": {
            "app": "Rex",
            "tokensVersion": data["source"]["themesFileVersion"],
            "note": "sRGB source colors only; Display P3 and the 256-color palette are omitted",
        },
        "themes": legacy
        + [
            theme_entry(theme, summary)
            for theme, summary in zip(themes, summaries, strict=True)
        ],
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(document, indent=2, ensure_ascii=False) + "\n")
    print(f"wrote {args.output} ({len(themes)} themes)")


if __name__ == "__main__":
    main()
