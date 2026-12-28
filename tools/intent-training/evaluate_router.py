#!/usr/bin/env python3
"""Read-only eval for the shipped advisory semantic-family router artifact."""

from __future__ import annotations

import importlib.util
import json
import struct
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TRAINER = ROOT / "tools/intent-training/train_router.py"
spec = importlib.util.spec_from_file_location("nexus_train_router", TRAINER)
module = importlib.util.module_from_spec(spec)
assert spec.loader is not None
spec.loader.exec_module(module)


def load_model(path: Path):
    data = path.read_bytes()
    if data[:8] != module.MAGIC:
        raise SystemExit("bad router magic")
    offset = 8
    dim, count = struct.unpack_from("<IH", data, offset)
    offset += 6
    families = []
    for _ in range(count):
        length = struct.unpack_from("<H", data, offset)[0]
        offset += 2
        families.append(data[offset : offset + length].decode())
        offset += length
    biases = list(struct.unpack_from(f"<{count}f", data, offset))
    offset += 4 * count
    weights = []
    for _ in range(count):
        weights.append(list(struct.unpack_from(f"<{dim}f", data, offset)))
        offset += 4 * dim
    if offset != len(data):
        raise SystemExit("router artifact has trailing bytes")
    return families, weights, biases


def rank(text, families, weights, biases):
    logits = module.scores(weights, biases, module.features(text))
    probabilities = module.softmax(logits)
    ranking = sorted(
        range(len(families)), key=lambda index: probabilities[index], reverse=True
    )
    return ranking, probabilities


def main() -> None:
    families, weights, biases = load_model(ROOT / "assets/intent/router-v1.bin")

    # The family router is a high-recall advisory signal. Its release gate is its independent
    # multilingual holdout, not exact command-action routing (the action router owns that now).
    metrics = {}
    for name in ("all", "en", "ru", "multi"):
        path = ROOT / f"assets/intent/eval/router-{name}.jsonl"
        metrics[name] = module.evaluate(families, weights, biases, path)
        print(f"family-router holdout {name}: {metrics[name]}")
    if metrics["all"]["top3"] < 0.97 or metrics["ru"]["top3"] < 0.95:
        raise SystemExit("family-router advisory holdout below release gate")

    # Command regressions are reported as diagnostic coverage only. A transliterated query such
    # as 'доккер процессы' can legitimately miss the family top-3 while the action-level router
    # still identifies docker.ps; the runtime therefore must not hard-gate on this family signal.
    rows = [
        json.loads(line)
        for line in (ROOT / "assets/intent/eval/command-tip-regressions.jsonl")
        .read_text(encoding="utf-8")
        .splitlines()
        if line
    ]
    top1 = 0
    top3 = 0
    for row in rows:
        ranking, _ = rank(row["query"], families, weights, biases)
        predicted = [families[index] for index in ranking]
        top1 += int(predicted[0] == row["expected_family"])
        top3 += int(row["expected_family"] in predicted[:3])
    print(
        "family-router command-regression diagnostic: "
        f"top1={top1}/{len(rows)} top3={top3}/{len(rows)} (advisory, not a hard gate)"
    )


if __name__ == "__main__":
    main()
