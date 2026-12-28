#!/usr/bin/env python3
"""Export reviewed Nexus action labels to upstream Needle fine-tuning JSONL.

Only exact action + typed-argument labels from the reviewed end-to-end regression corpus are used
as positive examples. Coarse family-router rows are used only for safe `nexus_no_match` negatives;
this tool never fabricates a final action label.
"""

from __future__ import annotations

import argparse
import json
import random
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CATALOG = ROOT / "assets/intent/command-recipes.toml"
FAMILY_TRAIN = ROOT / "assets/intent/training/router-training.jsonl"
ACTION_LABELS = ROOT / "assets/intent/eval/command-tip-regressions.jsonl"
OUTPUT = ROOT / "assets/intent/training/needle-devops.jsonl"


def read_rows(path: Path):
    return [
        json.loads(line)
        for line in path.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]


def no_match_tool():
    return {
        "name": "nexus_no_match",
        "description": "Use when none of the available actions correctly matches the requested operation or a required target is missing.",
        "parameters": {
            "type": "object",
            "properties": {
                "reason": {
                    "type": "string",
                    "enum": [
                        "unsupported",
                        "ambiguous",
                        "missing_argument",
                        "not_an_action",
                    ],
                }
            },
            "required": ["reason"],
        },
    }


def tool_schema(recipe):
    props = {}
    required = []
    for name, spec in recipe.get("parameters", {}).items():
        typ = "integer" if spec.get("type") in {"integer", "port", "pid"} else "string"
        props[name] = {"type": typ, "description": spec.get("description", "")}
        if spec.get("enum"):
            props[name]["enum"] = list(spec["enum"])
        if spec.get("required"):
            required.append(name)
    return {
        "name": recipe.get("semantic_tool_name") or recipe["tool_name"],
        "description": recipe["description"],
        "parameters": {
            "type": "object",
            "properties": props,
            "required": required,
            "additionalProperties": False,
        },
    }


def build_candidates(positive, recipes, by_id, rng):
    selected = [positive]
    for recipe_id in positive.get("confusable_with", []):
        recipe = by_id.get(recipe_id)
        if recipe is not None:
            selected.append(recipe)
    same_family = [
        recipe
        for recipe in recipes
        if recipe["family"] == positive["family"] and recipe["id"] != positive["id"]
    ]
    rng.shuffle(same_family)
    selected.extend(same_family[:2])
    unrelated = [
        recipe
        for recipe in recipes
        if recipe["family"] != positive["family"]
        and recipe["id"] not in {item["id"] for item in selected}
    ]
    rng.shuffle(unrelated)
    selected.extend(unrelated[:2])
    deduped = list({recipe["id"]: recipe for recipe in selected}.values())[:7]
    tools = [tool_schema(recipe) for recipe in deduped]
    tools.append(no_match_tool())
    rng.shuffle(tools)
    return tools


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, default=OUTPUT)
    args = parser.parse_args()

    recipes = tomllib.loads(CATALOG.read_text(encoding="utf-8"))["recipe"]
    by_id = {recipe["id"]: recipe for recipe in recipes}
    rng = random.Random(75)
    result = []

    # Reviewed exact action labels: safe positive supervision.
    for row in read_rows(ACTION_LABELS):
        action_id = row.get("expected_action")
        if action_id is None:
            negatives = rng.sample(recipes, min(6, len(recipes)))
            tools = [tool_schema(recipe) for recipe in negatives] + [no_match_tool()]
            rng.shuffle(tools)
            answer = [
                {"name": "nexus_no_match", "arguments": {"reason": "unsupported"}}
            ]
        else:
            positive = by_id.get(action_id)
            if positive is None:
                raise SystemExit(f"unknown reviewed action label: {action_id}")
            tools = build_candidates(positive, recipes, by_id, rng)
            answer = [
                {
                    "name": positive.get("semantic_tool_name") or positive["tool_name"],
                    "arguments": row.get("arguments", {}),
                }
            ]
        result.append(
            {
                "query": row["query"],
                "tools": json.dumps(tools, ensure_ascii=False),
                "answers": json.dumps(answer, ensure_ascii=False),
            }
        )

    # Coarse router rows can safely contribute only negative/no-match examples.
    negatives = [row for row in read_rows(FAMILY_TRAIN) if row.get("family") == "other"]
    rng.shuffle(negatives)
    for row in negatives[:100]:
        neighborhood = rng.sample(recipes, min(5, len(recipes)))
        tools = [tool_schema(recipe) for recipe in neighborhood] + [no_match_tool()]
        rng.shuffle(tools)
        result.append(
            {
                "query": row["text"],
                "tools": json.dumps(tools, ensure_ascii=False),
                "answers": json.dumps(
                    [
                        {
                            "name": "nexus_no_match",
                            "arguments": {"reason": "unsupported"},
                        }
                    ],
                    ensure_ascii=False,
                ),
            }
        )

    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(
        "".join(json.dumps(row, ensure_ascii=False) + "\n" for row in result),
        encoding="utf-8",
    )
    positive_count = sum(
        1 for row in read_rows(ACTION_LABELS) if row.get("expected_action") is not None
    )
    print(
        f"exported {len(result)} Needle rows ({positive_count} reviewed positive action labels) "
        f"to {args.output}"
    )
    print(
        "production fine-tune still requires a much larger reviewed action-level corpus and target-device eval"
    )


if __name__ == "__main__":
    main()
