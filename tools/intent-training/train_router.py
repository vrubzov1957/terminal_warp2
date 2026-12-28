#!/usr/bin/env python3
"""Train Nexus' tiny multilingual semantic-family router with only Python stdlib.

The runtime model is a hashed Unicode char/token n-gram linear softmax classifier. It does not
choose a final command; it only narrows the semantic family neighborhood before Needle.
"""

from __future__ import annotations

import argparse
import json
import math
import random
import struct
import unicodedata
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_TRAIN = ROOT / "assets/intent/training/router-training.jsonl"
DEFAULT_MODEL = ROOT / "assets/intent/router-v1.bin"
DEFAULT_META = ROOT / "assets/intent/router-v1.json"
MAGIC = b"NXROUT1\0"
DIM = 4096


def normalize(text: str) -> str:
    return unicodedata.normalize("NFKC", text).lower().strip()


def fnv1a64(data: bytes) -> int:
    value = 0xCBF29CE484222325
    for byte in data:
        value ^= byte
        value = (value * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return value


def tokenize(text: str) -> list[str]:
    tokens: list[str] = []
    current: list[str] = []
    for ch in text:
        if ch.isalnum() or ch in "._-/:@":
            current.append(ch)
        elif current:
            tokens.append("".join(current))
            current.clear()
    if current:
        tokens.append("".join(current))
    return tokens


def features(text: str, dim: int = DIM) -> dict[int, float]:
    text = normalize(text)
    chars = ["^"] + list(text) + ["$"]
    counts: dict[int, float] = {}
    for size in (3, 4, 5):
        for start in range(0, max(0, len(chars) - size + 1)):
            value = "C:" + "".join(chars[start : start + size])
            idx = fnv1a64(value.encode("utf-8")) % dim
            counts[idx] = counts.get(idx, 0.0) + 1.0
    for token in tokenize(text):
        value = "T:" + token
        idx = fnv1a64(value.encode("utf-8")) % dim
        counts[idx] = counts.get(idx, 0.0) + 1.5
    norm = math.sqrt(sum(value * value for value in counts.values())) or 1.0
    return {idx: value / norm for idx, value in counts.items()}


def read_jsonl(path: Path) -> list[dict[str, str]]:
    return [
        json.loads(line)
        for line in path.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]


def scores(
    weights: list[list[float]], biases: list[float], feats: dict[int, float]
) -> list[float]:
    output = biases.copy()
    for family, row in enumerate(weights):
        output[family] += sum(row[idx] * value for idx, value in feats.items())
    return output


def softmax(values: list[float]) -> list[float]:
    peak = max(values)
    exp = [math.exp(value - peak) for value in values]
    total = sum(exp)
    return [value / total for value in exp]


def train(rows: list[dict[str, str]], epochs: int, learning_rate: float, l2: float):
    families = sorted({row["family"] for row in rows})
    family_ix = {family: index for index, family in enumerate(families)}
    prepared = [
        (features(row["text"]), family_ix[row["family"]], float(row.get("weight", 1.0)))
        for row in rows
    ]
    weights = [[0.0] * DIM for _ in families]
    biases = [0.0] * len(families)
    rng = random.Random(76)
    # Multinomial logistic regression keeps routing learned and language-data driven while the
    # shipped runtime stays a tiny matrix-vector classifier. L2 is applied on touched sparse
    # features, which is sufficient for this bounded hashed feature space without a heavy ML
    # dependency in release tooling.
    for epoch in range(epochs):
        rng.shuffle(prepared)
        lr = learning_rate / (1.0 + 0.04 * epoch)
        correct = 0
        loss = 0.0
        for feats, truth, sample_weight in prepared:
            values = scores(weights, biases, feats)
            probabilities = softmax(values)
            predicted = max(range(len(families)), key=lambda i: probabilities[i])
            correct += int(predicted == truth)
            loss -= sample_weight * math.log(max(probabilities[truth], 1e-9))
            for family, probability in enumerate(probabilities):
                error = sample_weight * (
                    (1.0 if family == truth else 0.0) - probability
                )
                biases[family] += lr * error
                row = weights[family]
                for idx, value in feats.items():
                    row[idx] += lr * (error * value - l2 * row[idx])
        if epoch in {0, epochs - 1} or (epoch + 1) % 5 == 0:
            print(
                f"epoch {epoch + 1:02d}: "
                f"online accuracy={correct / len(prepared):.4f} "
                f"loss={loss / len(prepared):.4f}"
            )
    return families, weights, biases


def evaluate(families, weights, biases, path: Path) -> dict[str, float]:
    rows = read_jsonl(path)
    if not rows:
        return {"accuracy": 0.0, "top3": 0.0, "rows": 0}
    family_ix = {family: index for index, family in enumerate(families)}
    correct = 0
    top3 = 0
    for row in rows:
        truth = family_ix[row["family"]]
        values = scores(weights, biases, features(row["text"]))
        ranking = sorted(range(len(values)), key=lambda i: values[i], reverse=True)
        correct += int(ranking[0] == truth)
        top3 += int(truth in ranking[:3])
    return {
        "accuracy": correct / len(rows),
        "top3": top3 / len(rows),
        "rows": len(rows),
    }


def write_model(path: Path, families: list[str], weights, biases) -> None:
    with path.open("wb") as handle:
        handle.write(MAGIC)
        handle.write(struct.pack("<IH", DIM, len(families)))
        for family in families:
            encoded = family.encode("utf-8")
            handle.write(struct.pack("<H", len(encoded)))
            handle.write(encoded)
        handle.write(struct.pack(f"<{len(biases)}f", *biases))
        for row in weights:
            handle.write(struct.pack(f"<{DIM}f", *row))


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--train", type=Path, default=DEFAULT_TRAIN)
    parser.add_argument("--model", type=Path, default=DEFAULT_MODEL)
    parser.add_argument("--epochs", type=int, default=12)
    parser.add_argument("--learning-rate", type=float, default=0.08)
    parser.add_argument("--l2", type=float, default=0.00005)
    args = parser.parse_args()

    rows = read_jsonl(args.train)
    families, weights, biases = train(rows, args.epochs, args.learning_rate, args.l2)
    args.model.parent.mkdir(parents=True, exist_ok=True)
    write_model(args.model, families, weights, biases)

    metrics = {}
    for name in ("all", "en", "ru", "multi"):
        path = ROOT / f"assets/intent/eval/router-{name}.jsonl"
        metrics[name] = evaluate(families, weights, biases, path)
        print(f"eval {name}: {metrics[name]}")
    meta = {
        "schema_version": 1,
        "feature_dim": DIM,
        "families": families,
        "training_rows": len(rows),
        "training_source": str(args.train.relative_to(ROOT)),
        "model_file": str(args.model.relative_to(ROOT)),
        "algorithm": "hashed_unicode_char_3_5gram_plus_token_multinomial_logistic_regression",
        "l2": args.l2,
        "metrics": metrics,
    }
    DEFAULT_META.write_text(
        json.dumps(meta, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    if metrics["all"]["top3"] < 0.97:
        raise SystemExit("router top-3 eval recall below 0.97 gate")


if __name__ == "__main__":
    main()
