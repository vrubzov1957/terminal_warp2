#!/usr/bin/env python3
"""Export the curated command-recipe examples as a Needle eval/fine-tune seed JSONL.

This does not train anything and never reads user history. It exists so model quality can be
measured/reviewed from the same TOML catalog the product ships.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parents[1]
CATALOG = ROOT / "assets/intent/command-recipes.toml"


def tool_schema(recipe: dict) -> dict:
    props: dict[str, dict] = {}
    required: list[str] = []
    for name, spec in recipe.get("parameters", {}).items():
        kind = spec["type"]
        json_type = "integer" if kind in {"integer", "port", "pid"} else "string"
        item = {"type": json_type, "description": spec["description"]}
        if spec.get("enum"):
            item["enum"] = spec["enum"]
        props[name] = item
        if spec.get("required", False):
            required.append(name)
    return {
        "type": "function",
        "function": {
            "name": recipe["tool_name"],
            "description": recipe["description"],
            "parameters": {
                "type": "object",
                "properties": props,
                "required": required,
                "additionalProperties": False,
            },
        },
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, default=ROOT / "target/needle-reference-seed.jsonl")
    args = parser.parse_args()
    data = tomllib.loads(CATALOG.read_text(encoding="utf-8"))
    rows = []
    for recipe in data["recipe"]:
        schema = tool_schema(recipe)
        for query in [*recipe.get("examples_en", []), *recipe.get("examples_ru", [])]:
            rows.append({
                "query": query,
                "tools": json.dumps([schema], ensure_ascii=False, separators=(",", ":")),
                # Arguments intentionally remain empty in the seed export because examples may
                # contain placeholders rather than a canonical expected argument object. Product
                # integration tests own exact extraction assertions. This file is a curation seed,
                # not a training-ready dataset.
                "answers": json.dumps([], separators=(",", ":")),
                "recipe_id": recipe["id"],
                "seed_only": True,
            })
    args.out.parent.mkdir(parents=True, exist_ok=True)
    with args.out.open("w", encoding="utf-8") as handle:
        for row in rows:
            handle.write(json.dumps(row, ensure_ascii=False) + "\n")
    print(f"wrote {len(rows)} curated seed rows to {args.out}")


if __name__ == "__main__":
    main()
