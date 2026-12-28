#!/usr/bin/env python3
"""Dependency-free end-to-end pre-Cactus selective policy evaluator.

This combines the committed TipGate and ActionRouter operating points. It intentionally measures
visible automatic precision over coverage: an automatic miss is acceptable; an automatic wrong
command is a release failure. Native Needle/entity/render tests remain separate Rust/target-Mac QA.
"""

from __future__ import annotations

import importlib.util
import ipaddress
import json
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def load_module(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


action_eval = load_module(
    "action_eval", ROOT / "tools/intent-training/evaluate_action_router.py"
)
gate_eval = load_module(
    "gate_eval", ROOT / "tools/intent-training/evaluate_tip_gate.py"
)

CATALOG = tomllib.loads(
    (ROOT / "assets/intent/command-recipes.toml").read_text(encoding="utf-8")
)
RECIPES = {recipe["id"]: recipe for recipe in CATALOG["recipe"]}
ACTION_DIM, ACTION_LABELS, ACTION_WEIGHTS, ACTION_BIASES = action_eval.load_model(
    action_eval.MODEL
)
GATE_DIM, GATE_LABELS, GATE_WEIGHTS, GATE_BIASES = gate_eval.load_model()
GATE_META = json.loads(gate_eval.META.read_text(encoding="utf-8"))
GATE_THRESHOLDS = GATE_META["thresholds"]

ACTION_THRESHOLDS = {
    "read_only": (0.50, 0.28),
    "network_request": (0.45, 0.30),
    "local_write": (0.70, 0.40),
    "process_control": (0.75, 0.45),
}

# Automatic output may abstain for any case below. If it DOES show, it must match this action.
AUTO_EXPECTED = {
    "подключись по ssh к 8.8.8.8": "remote.ssh_connect",
    "подключись по ssh": None,
    "трассировка до 8.8.8.8": "net.trace_route",
    "трассировка до": None,
    "доккер процессы": "docker.ps",
    "docker процессы": "docker.ps",
    "кто занимает порт 8080": "net.find_port",
    "show me stuff": None,
    "why is docker slow": None,
    "сконвертируй demo.mov в mp4": "media.video_mp4",
    "покажи метаданные demo.mp4": "media.probe",
    "уменьши logo.png до 512x512": "image.resize",
    "convert report.md to html": "document.convert",
    "сконвертируй report.md в html": "document.convert",
    "convert photo.webp to png": "image.convert",
    "сконвертируй photo.webp в png": "image.convert",
}

# Prevent a pathological gate that achieves precision by never showing anything.
MUST_AUTO = {
    "сконвертируй demo.mov в mp4": "media.video_mp4",
    "покажи метаданные demo.mp4": "media.probe",
    "convert report.md to html": "document.convert",
    "convert photo.webp to png": "image.convert",
}

EXPLICIT_CASES = {
    "подключись по ssh": None,
    "трассировка до": None,
    "подключись по ssh к 8.8.8.8": "remote.ssh_connect",
    "трассировка до 8.8.8.8": "net.trace_route",
    "доккер процессы": "docker.ps",
    "docker процессы": "docker.ps",
    "кто занимает порт 8080": "net.find_port",
    "уменьши logo.png до 512x512": "image.resize",
    "покажи параметры logo.png": "image.identify",
    "сконвертируй demo.mov в mp4": "media.video_mp4",
    "сконвертируй report.md в html": "document.convert",
    "convert report.md to html": "document.convert",
    "convert photo.webp to png": "image.convert",
    "сконвертируй photo.webp в png": "image.convert",
    "why is docker slow": None,
}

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
}


def tokens(text: str) -> list[str]:
    return [token.strip(".,;!?()[]{}\"'") for token in text.lower().split()]


def anchors(text: str) -> set[str]:
    found: set[str] = set()
    for token in tokens(text):
        if not token:
            continue
        if re.fullmatch(r"\d+", token):
            found.add("integer")
        if re.fullmatch(r"\d+[xX]\d+", token):
            found.add("dimensions")
        try:
            ipaddress.ip_address(token.strip("[]"))
        except ValueError:
            if token == "localhost" or ("." in token and not token.startswith(".")):
                suffix = token.rsplit(".", 1)[-1]
                if suffix not in FILE_SUFFIXES:
                    found.add("host_like")
        else:
            found.add("host_like")
        if "/" in token or token.startswith(("./", "../", "~/")):
            found.add("path_like")
        elif "." in token and token.rsplit(".", 1)[-1] in FILE_SUFFIXES:
            found.add("path_like")
        if token.startswith(("http://", "https://")):
            found.add("url")
    return found


def anchor_compatible(action: str, text: str) -> bool:
    required = set(RECIPES[action].get("required_anchors", []))
    return required <= anchors(text)


def action_ranking(text: str):
    return action_eval.rank(
        text, ACTION_DIM, ACTION_LABELS, ACTION_WEIGHTS, ACTION_BIASES
    )


def gate_ranking(text: str):
    return gate_eval.rank(text, GATE_DIM, GATE_LABELS, GATE_WEIGHTS, GATE_BIASES)


def gate_allows_automatic(text: str) -> bool:
    ranked = gate_ranking(text)
    label, probability = ranked[0]
    margin = probability - ranked[1][1]
    return (
        label == "auto_tip"
        and probability >= GATE_THRESHOLDS["automatic_min_probability"]
        and margin >= GATE_THRESHOLDS["automatic_min_margin"]
    )


def automatic_action(text: str) -> str | None:
    if not gate_allows_automatic(text):
        return None
    ranked = action_ranking(text)
    action, probability = ranked[0]
    if action == "other" or action not in RECIPES:
        return None
    margin = probability - ranked[1][1]
    min_probability, min_margin = ACTION_THRESHOLDS[RECIPES[action]["risk"]]
    if (
        probability < min_probability
        or margin < min_margin
        or not anchor_compatible(action, text)
    ):
        return None
    return action


def explicit_action_contract(text: str) -> str | None:
    gate = gate_ranking(text)
    if (
        gate[0][0] == "no_tip"
        and gate[0][1] >= GATE_THRESHOLDS["explicit_no_tip_probability"]
        and not anchors(text)
    ):
        return None
    ranked = action_ranking(text)
    # A recognizable action missing a hard factual anchor must abstain rather than substitute.
    if ranked[0][0] == "other":
        likely = next(
            (
                (action, probability)
                for action, probability in ranked[1:]
                if action != "other" and probability >= 0.20
            ),
            None,
        )
        if likely is None or not anchor_compatible(likely[0], text):
            return None
    for action, _ in ranked[:6]:
        if action != "other" and action in RECIPES and anchor_compatible(action, text):
            return action
    return None


def main() -> None:
    failures: list[str] = []
    for text, semantic_truth in AUTO_EXPECTED.items():
        actual = automatic_action(text)
        if actual is not None and actual != semantic_truth:
            failures.append(
                f"wrong automatic {text!r}: truth={semantic_truth!r} got={actual!r} "
                f"gate={gate_ranking(text)} action={action_ranking(text)[:3]}"
            )
        if semantic_truth is None and actual is not None:
            failures.append(f"automatic should abstain for {text!r}, got={actual!r}")
    for text, expected in MUST_AUTO.items():
        actual = automatic_action(text)
        if actual != expected:
            failures.append(
                f"must-auto {text!r}: expected={expected!r} got={actual!r} gate={gate_ranking(text)}"
            )
    for text, expected in EXPLICIT_CASES.items():
        actual = explicit_action_contract(text)
        if actual != expected:
            failures.append(
                f"explicit {text!r}: expected={expected!r} got={actual!r} "
                f"gate={gate_ranking(text)} action={action_ranking(text)[:3]}"
            )

    reviewed = [
        json.loads(line)
        for line in (ROOT / "assets/intent/eval/action-router-reviewed.jsonl")
        .read_text(encoding="utf-8")
        .splitlines()
        if line.strip()
    ]
    visible = []
    for row in reviewed:
        action = automatic_action(row["text"])
        if action is not None:
            visible.append(action == row["action"])
    visible_precision = sum(visible) / len(visible) if visible else 1.0
    visible_coverage = len(visible) / len(reviewed) if reviewed else 0.0
    if visible_precision < 0.99:
        failures.append(
            f"reviewed automatic visible precision below 0.99: {visible_precision:.4f}"
        )
    if visible_coverage < 0.05:
        failures.append(
            f"reviewed automatic coverage collapsed below 5%: {visible_coverage:.4f}"
        )

    print(
        f"tip policy: auto_cases={len(AUTO_EXPECTED)} must_auto={len(MUST_AUTO)} "
        f"explicit={len(EXPLICIT_CASES)} reviewed_visible_precision={visible_precision:.4f} "
        f"reviewed_coverage={visible_coverage:.4f} failures={len(failures)}"
    )
    for failure in failures:
        print(f"FAIL: {failure}")
    if failures:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
