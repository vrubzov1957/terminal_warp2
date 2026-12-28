#!/usr/bin/env python3
"""Train Nexus' compact action-level router with Python stdlib only."""

from __future__ import annotations

import argparse
import json
import math
import random
import struct
import unicodedata
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_TRAIN = ROOT / "assets/intent/training/action-router-training.jsonl"
DEFAULT_EVAL = ROOT / "assets/intent/eval/action-router-reviewed.jsonl"
DEFAULT_MODEL = ROOT / "assets/intent/action-router-v1.bin"
DEFAULT_META = ROOT / "assets/intent/action-router-v1.json"
MAGIC = b"NXACTR1\0"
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


FILE_SUFFIXES = {
    "log",
    "txt",
    "md",
    "markdown",
    "json",
    "toml",
    "yaml",
    "yml",
    "xml",
    "csv",
    "png",
    "jpg",
    "jpeg",
    "webp",
    "gif",
    "svg",
    "mov",
    "mp4",
    "mkv",
    "avi",
    "webm",
    "mp3",
    "wav",
    "flac",
    "zip",
    "tar",
    "gz",
    "html",
    "htm",
    "docx",
    "pdf",
    "rs",
    "py",
    "js",
    "ts",
    "tsx",
    "jsx",
    "sh",
    "zsh",
    "bash",
    "conf",
    "ini",
}


def canonicalize_action_text(text: str) -> str:
    """Remove volatile technical values while preserving the user's semantic wording."""
    normalized = normalize(text)
    output: list[str] = []
    for raw in normalized.split():
        token = raw.strip(",;!?()[]{}\"'")
        if not token:
            continue
        lower = token.lower()
        if lower.startswith(("http://", "https://")):
            output.append("__url__")
            continue
        parts = lower.replace("X", "x").split("x")
        if len(parts) == 2 and all(part.isascii() and part.isdigit() for part in parts):
            output.append("__dimensions__")
            continue
        if lower.isascii() and lower.isdigit():
            output.append("__number__")
            continue
        dotted = lower.split(".")
        if len(dotted) >= 2 and all(
            part and len(part) <= 3 and part.isdigit() for part in dotted
        ):
            output.append("__host__")
            continue
        suffix = lower.rsplit(".", 1)[-1] if "." in lower else ""
        path_like = (
            lower.startswith(("./", "../", "~/", "/"))
            or "/" in lower
            or suffix in FILE_SUFFIXES
        )
        if path_like:
            output.append(
                f"__path_ext_{suffix}__" if suffix in FILE_SUFFIXES else "__path__"
            )
            continue
        hostname_signal = (
            "." in lower or "-" in lower or any(ch.isdigit() for ch in lower)
        )
        if (
            hostname_signal
            and lower.isascii()
            and "/" not in lower
            and suffix not in FILE_SUFFIXES
        ):
            output.append("__host__")
            continue
        output.append(lower)
    return " ".join(output)


def features(text: str, dim: int = DIM) -> dict[int, float]:
    text = canonicalize_action_text(text)
    chars = ["^"] + list(text) + ["$"]
    counts: dict[int, float] = {}
    for size in (3, 4, 5):
        for start in range(max(0, len(chars) - size + 1)):
            value = "C:" + "".join(chars[start : start + size])
            index = fnv1a64(value.encode("utf-8")) % dim
            counts[index] = counts.get(index, 0.0) + 1.0
    for token in tokenize(text):
        index = fnv1a64(("T:" + token).encode("utf-8")) % dim
        counts[index] = counts.get(index, 0.0) + 1.5
    norm = math.sqrt(sum(value * value for value in counts.values())) or 1.0
    return {index: value / norm for index, value in counts.items()}


def read_jsonl(path: Path) -> list[dict[str, str]]:
    return [
        json.loads(line)
        for line in path.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]


def raw_scores(
    weights: list[list[float]], biases: list[float], feats: dict[int, float]
) -> list[float]:
    output = biases.copy()
    for action, row in enumerate(weights):
        output[action] += sum(row[index] * value for index, value in feats.items())
    return output


def softmax(values: list[float]) -> list[float]:
    peak = max(values)
    exp = [math.exp(value - peak) for value in values]
    total = sum(exp)
    return [value / total for value in exp]


def train(rows: list[dict[str, str]], epochs: int, learning_rate: float, l2: float):
    labels = sorted({row["action"] for row in rows})
    label_index = {label: index for index, label in enumerate(labels)}
    prepared = [
        (
            features(row["text"]),
            label_index[row["action"]],
            float(row.get("weight", 1.0)),
        )
        for row in rows
    ]
    weights = [[0.0] * DIM for _ in labels]
    biases = [0.0] * len(labels)
    rng = random.Random(77)
    for epoch in range(epochs):
        rng.shuffle(prepared)
        lr = learning_rate / (1.0 + 0.035 * epoch)
        correct = 0
        loss = 0.0
        for feats, truth, sample_weight in prepared:
            probabilities = softmax(raw_scores(weights, biases, feats))
            predicted = max(range(len(labels)), key=lambda index: probabilities[index])
            correct += int(predicted == truth)
            loss -= sample_weight * math.log(max(probabilities[truth], 1e-9))
            for label, probability in enumerate(probabilities):
                error = sample_weight * ((1.0 if label == truth else 0.0) - probability)
                biases[label] += lr * error
                row = weights[label]
                for index, value in feats.items():
                    row[index] += lr * (error * value - l2 * row[index])
        if epoch in {0, epochs - 1} or (epoch + 1) % 5 == 0:
            print(
                f"epoch {epoch + 1:02d}: accuracy={correct / len(prepared):.4f} loss={loss / len(prepared):.4f}"
            )
    return labels, weights, biases


def evaluate(labels, weights, biases, path: Path) -> dict[str, float]:
    rows = read_jsonl(path)
    index = {label: position for position, label in enumerate(labels)}
    top1 = 0
    top3 = 0
    for row in rows:
        truth = index[row["action"]]
        values = raw_scores(weights, biases, features(row["text"]))
        ranking = sorted(
            range(len(values)), key=lambda item: values[item], reverse=True
        )
        top1 += int(ranking[0] == truth)
        top3 += int(truth in ranking[:3])
    return {"rows": len(rows), "top1": top1 / len(rows), "top3": top3 / len(rows)}


def write_model(path: Path, labels: list[str], weights, biases) -> None:
    with path.open("wb") as handle:
        handle.write(MAGIC)
        handle.write(struct.pack("<IH", DIM, len(labels)))
        for label in labels:
            encoded = label.encode("utf-8")
            handle.write(struct.pack("<H", len(encoded)))
            handle.write(encoded)
        handle.write(struct.pack(f"<{len(biases)}f", *biases))
        for row in weights:
            handle.write(struct.pack(f"<{DIM}f", *row))


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--train", type=Path, default=DEFAULT_TRAIN)
    parser.add_argument("--eval", type=Path, default=DEFAULT_EVAL)
    parser.add_argument("--model", type=Path, default=DEFAULT_MODEL)
    parser.add_argument("--epochs", type=int, default=28)
    parser.add_argument("--learning-rate", type=float, default=0.10)
    parser.add_argument("--l2", type=float, default=0.00005)
    args = parser.parse_args()

    rows = read_jsonl(args.train)
    labels, weights, biases = train(rows, args.epochs, args.learning_rate, args.l2)
    write_model(args.model, labels, weights, biases)
    metrics = evaluate(labels, weights, biases, args.eval)
    print(f"reviewed eval: {metrics}")
    DEFAULT_META.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "feature_dim": DIM,
                "labels": labels,
                "training_rows": len(rows),
                "algorithm": "canonicalized_technical_entities_plus_hashed_unicode_char_3_5gram_token_multinomial_logistic_regression",
                "role": "action-level semantic reranker fused with family router before Needle",
                "training": {
                    "epochs": args.epochs,
                    "learning_rate": args.learning_rate,
                    "l2": args.l2,
                    "shuffle_seed": 77,
                },
                "metrics": metrics,
            },
            ensure_ascii=False,
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    if metrics["top3"] < 0.97:
        raise SystemExit("action-router reviewed top-3 below 0.97 gate")


if __name__ == "__main__":
    main()
