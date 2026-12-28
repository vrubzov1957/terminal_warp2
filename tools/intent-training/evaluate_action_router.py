#!/usr/bin/env python3
"""Evaluate the shipped compact action router against reviewed command-tip regressions."""

from __future__ import annotations

import json
import struct
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))

import train_action_router as trainer  # noqa: E402

MODEL = ROOT / "assets/intent/action-router-v1.bin"
REGRESSIONS = ROOT / "assets/intent/eval/action-router-reviewed.jsonl"
TRAINING = ROOT / "assets/intent/training/action-router-training.jsonl"
MAGIC = b"NXACTR1\0"

CRITICAL_TOP1 = {
    "подключись по ssh к 8.8.8.8": "remote.ssh_connect",
    "трассировка до 8.8.8.8": "net.trace_route",
    "доккер процессы": "docker.ps",
    "docker процессы": "docker.ps",
    "пропингуй адрес 8.8.8.8": "net.ping",
    "кто занимает порт 8080": "net.find_port",
    "сконвертируй demo.mov в mp4": "media.video_mp4",
    "покажи метаданные demo.mp4": "media.probe",
    "уменьши logo.png до 512x512": "image.resize",
    "покажи параметры logo.png": "image.identify",
    "convert report.md to html": "document.convert",
    "сконвертируй report.md в html": "document.convert",
    "convert photo.webp to png": "image.convert",
    "сконвертируй photo.webp в png": "image.convert",
    "why is docker slow": "other",
    "explain ssh keys": "other",
}


def load_model(path: Path):
    data = path.read_bytes()
    if data[: len(MAGIC)] != MAGIC:
        raise SystemExit("invalid action-router magic")
    offset = len(MAGIC)
    dim, label_count = struct.unpack_from("<IH", data, offset)
    offset += 6
    labels: list[str] = []
    for _ in range(label_count):
        size = struct.unpack_from("<H", data, offset)[0]
        offset += 2
        labels.append(data[offset : offset + size].decode("utf-8"))
        offset += size
    biases = list(struct.unpack_from(f"<{label_count}f", data, offset))
    offset += 4 * label_count
    weights: list[list[float]] = []
    for _ in range(label_count):
        row = list(struct.unpack_from(f"<{dim}f", data, offset))
        offset += 4 * dim
        weights.append(row)
    if offset != len(data):
        raise SystemExit("action-router model has trailing bytes")
    return dim, labels, weights, biases


def rank(text: str, dim: int, labels, weights, biases):
    probabilities = trainer.softmax(
        trainer.raw_scores(weights, biases, trainer.features(text, dim))
    )
    return sorted(zip(labels, probabilities), key=lambda item: item[1], reverse=True)


def main() -> None:
    dim, labels, weights, biases = load_model(MODEL)
    rows = [
        json.loads(line)
        for line in REGRESSIONS.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]
    top1 = 0
    top3 = 0
    failures: list[str] = []
    for row in rows:
        expected = row["action"]
        ranking = rank(row["text"], dim, labels, weights, biases)
        predicted = [label for label, _ in ranking]
        top1 += int(predicted[0] == expected)
        top3 += int(expected in predicted[:3])
        if expected not in predicted[:3]:
            failures.append(
                f"top3 miss: {row['text']!r}: expected={expected} got={predicted[:3]}"
            )

    critical_failures: list[str] = []
    for query, expected in CRITICAL_TOP1.items():
        ranking = rank(query, dim, labels, weights, biases)
        if ranking[0][0] != expected:
            critical_failures.append(
                f"critical top1 miss: {query!r}: expected={expected} got={ranking[:3]}"
            )

    training_texts = {
        " ".join(json.loads(line)["text"].strip().lower().split())
        for line in TRAINING.read_text(encoding="utf-8").splitlines()
        if line.strip()
    }
    evaluation_texts = {" ".join(row["text"].strip().lower().split()) for row in rows}
    leakage = sorted(training_texts & evaluation_texts)
    if leakage:
        failures.extend(f"train/eval phrase leakage: {text!r}" for text in leakage[:10])

    total = len(rows)
    metrics = {
        "rows": total,
        "top1": top1 / total,
        "top3": top3 / total,
        "critical_top1": len(CRITICAL_TOP1) - len(critical_failures),
        "critical_total": len(CRITICAL_TOP1),
        "exact_phrase_leakage": len(leakage),
    }
    print(f"action-router reviewed regressions: {metrics}")
    for failure in failures + critical_failures:
        print(f"FAIL: {failure}")
    if metrics["top3"] < 0.97 or failures or critical_failures:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
