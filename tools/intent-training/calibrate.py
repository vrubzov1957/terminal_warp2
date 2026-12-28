#!/usr/bin/env python3
"""Fit the tiny post-hoc intent confidence calibrator from observed eval records.

Input JSONL rows require: correct(bool), router_probability, router_margin, family_agreement,
required_slot_coverage, grounding_ratio, needle_confidence. Standard-library logistic SGD only.
"""

from __future__ import annotations
import argparse, json, math, random
from pathlib import Path

FEATURES = [
    "router_probability",
    "router_margin",
    "family_agreement",
    "required_slot_coverage",
    "grounding_ratio",
    "needle_confidence",
]


def sigmoid(value):
    if value >= 0:
        z = math.exp(-value)
        return 1.0 / (1.0 + z)
    z = math.exp(value)
    return z / (1.0 + z)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("input", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--epochs", type=int, default=200)
    args = parser.parse_args()
    rows = [
        json.loads(line) for line in args.input.read_text().splitlines() if line.strip()
    ]
    if len(rows) < 50:
        raise SystemExit("need at least 50 observed eval rows")
    weights = {name: 0.0 for name in FEATURES}
    bias = 0.0
    rng = random.Random(75)
    for epoch in range(args.epochs):
        rng.shuffle(rows)
        lr = 0.08 / (1 + epoch * 0.01)
        for row in rows:
            logit = bias + sum(weights[name] * float(row[name]) for name in FEATURES)
            err = sigmoid(logit) - (1.0 if row["correct"] else 0.0)
            bias -= lr * err
            for name in FEATURES:
                weights[name] -= lr * err * float(row[name])
    output = {
        "schema_version": 1,
        "bias": bias,
        "weights": weights,
        "risk_thresholds": {
            "read_only": 0.72,
            "local_write": 0.78,
            "process_control": 0.84,
            "network_request": 0.78,
        },
    }
    args.output.write_text(json.dumps(output, indent=2) + "\n")
    print(args.output)


if __name__ == "__main__":
    main()
