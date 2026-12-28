#!/usr/bin/env python3
"""Evaluate the committed TipGate artifact and automatic display operating point."""

from __future__ import annotations

import importlib.util
import json
import struct
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TRAINER_PATH = Path(__file__).with_name("train_tip_gate.py")
spec = importlib.util.spec_from_file_location("tip_gate_trainer", TRAINER_PATH)
trainer = importlib.util.module_from_spec(spec)
assert spec.loader is not None
spec.loader.exec_module(trainer)

MODEL = ROOT / "assets/intent/tip-gate-v1.bin"
META = ROOT / "assets/intent/tip-gate-v1.json"
EVAL = ROOT / "assets/intent/eval/tip-gate-reviewed.jsonl"
TRAIN = ROOT / "assets/intent/training/tip-gate-training.jsonl"
MAGIC = b"NXTGAT1\0"


def load_model():
    data = MODEL.read_bytes()
    if not data.startswith(MAGIC):
        raise SystemExit("invalid tip-gate magic")
    offset = len(MAGIC)
    dimension, count = struct.unpack_from("<IH", data, offset)
    offset += 6
    labels = []
    for _ in range(count):
        size = struct.unpack_from("<H", data, offset)[0]
        offset += 2
        labels.append(data[offset : offset + size].decode("utf-8"))
        offset += size
    biases = list(struct.unpack_from(f"<{count}f", data, offset))
    offset += 4 * count
    weights = []
    for _ in range(count):
        weights.append(list(struct.unpack_from(f"<{dimension}f", data, offset)))
        offset += 4 * dimension
    if offset != len(data):
        raise SystemExit("tip-gate model has trailing bytes")
    return dimension, labels, weights, biases


def rank(text, dimension, labels, weights, biases):
    if dimension != trainer.DIM:
        raise SystemExit(f"unexpected tip-gate dimension: {dimension}")
    probabilities = trainer.softmax(
        trainer.raw_scores(weights, biases, trainer.features(text))
    )
    return sorted(zip(labels, probabilities), key=lambda item: item[1], reverse=True)


def main():
    dimension, labels, weights, biases = load_model()
    meta = json.loads(META.read_text(encoding="utf-8"))
    thresholds = meta["thresholds"]
    rows = [
        json.loads(line)
        for line in EVAL.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]
    training_texts = {
        " ".join(json.loads(line)["text"].strip().lower().split())
        for line in TRAIN.read_text(encoding="utf-8").splitlines()
        if line.strip()
    }
    eval_texts = {" ".join(row["text"].strip().lower().split()) for row in rows}
    leakage = training_texts & eval_texts
    correct = 0
    visible = 0
    visible_correct = 0
    failures = []
    for row in rows:
        ranked = rank(row["text"], dimension, labels, weights, biases)
        predicted, probability = ranked[0]
        margin = probability - ranked[1][1]
        correct += int(predicted == row["class"])
        show = (
            predicted == "auto_tip"
            and probability >= thresholds["automatic_min_probability"]
            and margin >= thresholds["automatic_min_margin"]
        )
        if show:
            visible += 1
            visible_correct += int(row["class"] == "auto_tip")
            if row["class"] != "auto_tip":
                failures.append(f"false automatic tip: {row['text']!r}: {ranked}")
    precision = visible_correct / visible if visible else 1.0
    accuracy = correct / len(rows)
    print(
        f"tip-gate reviewed: rows={len(rows)} accuracy={accuracy:.4f} "
        f"visible={visible} visible_precision={precision:.4f} exact_phrase_leakage={len(leakage)}"
    )
    if leakage:
        failures.append(f"train/eval phrase leakage: {sorted(leakage)[:5]}")
    if precision < 0.99 or accuracy < 0.70:
        failures.append("tip-gate release thresholds not met")
    for failure in failures:
        print(f"FAIL: {failure}")
    if failures:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
