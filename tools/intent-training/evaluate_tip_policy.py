#!/usr/bin/env python3
"""Dependency-free selective command-tip policy regression evaluator.

This evaluates the shipped action router plus the conservative automatic display gate. It does not
pretend to replace Needle/device QA; it freezes the high-value decision boundary before Cactus.
"""
from __future__ import annotations

import importlib.util
import ipaddress
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
EVALUATOR = ROOT / "tools/intent-training/evaluate_action_router.py"
spec = importlib.util.spec_from_file_location("action_eval", EVALUATOR)
action_eval = importlib.util.module_from_spec(spec)
assert spec.loader is not None
spec.loader.exec_module(action_eval)

CATALOG = tomllib.loads((ROOT / "assets/intent/command-recipes.toml").read_text(encoding="utf-8"))
RECIPES = {recipe["id"]: recipe for recipe in CATALOG["recipe"]}
DIM, LABELS, WEIGHTS, BIASES = action_eval.load_model(action_eval.MODEL)

THRESHOLDS = {
    "read_only": (0.45, 0.28),
    "network_request": (0.45, 0.30),
    "local_write": (0.70, 0.40),
    "process_control": (0.75, 0.45),
}

AUTO_CASES = {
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
    # Mutating/transforming requests can be intentionally held for explicit invocation when
    # the action classifier is not strong enough.
    "уменьши logo.png до 512x512": None,
    "convert report.md to html": "document.convert",
    "сконвертируй report.md в html": None,
    "convert photo.webp to png": "image.convert",
    "сконвертируй photo.webp в png": None,
}

EXPLICIT_CASES = {
    "подключись по ssh": None,
    "трассировка до": None,
    "уменьши logo.png до 512x512": "image.resize",
    "покажи параметры logo.png": "image.identify",
    "сконвертируй demo.mov в mp4": "media.video_mp4",
    "сконвертируй report.md в html": "document.convert",
    "convert report.md to html": "document.convert",
    "convert photo.webp to png": "image.convert",
    "сконвертируй photo.webp в png": "image.convert",
}

FILE_SUFFIXES = {
    "log", "txt", "md", "markdown", "json", "toml", "yaml", "yml", "xml", "csv",
    "png", "jpg", "jpeg", "webp", "gif", "svg", "mov", "mp4", "mkv", "avi", "mp3",
    "wav", "flac", "zip", "tar", "gz", "html", "htm", "docx", "pdf", "rs", "py",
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
                # A dotted file is also path-like; host-like is only used where the action router
                # already selected a network action, matching the Rust extractor's bounded role.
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


def ranking(text: str):
    return action_eval.rank(text, DIM, LABELS, WEIGHTS, BIASES)


def automatic_action(text: str) -> str | None:
    ranked = ranking(text)
    action, probability = ranked[0]
    if action == "other" or action not in RECIPES:
        return None
    margin = probability - ranked[1][1]
    min_probability, min_margin = THRESHOLDS[RECIPES[action]["risk"]]
    if probability < min_probability or margin < min_margin or not anchor_compatible(action, text):
        return None
    return action


def explicit_action_contract(text: str) -> str | None:
    ranked = ranking(text)
    # Explicit mode can inspect a broader neighborhood, but a recognizable action missing its
    # factual target must abstain rather than substituting a different tool.
    if ranked[0][0] == "other":
        likely = next(((action, probability) for action, probability in ranked[1:] if action != "other" and probability >= 0.20), None)
        if likely is None or not anchor_compatible(likely[0], text):
            return None
    for action, _ in ranked[:6]:
        if action != "other" and action in RECIPES and anchor_compatible(action, text):
            return action
    return None


def main() -> None:
    failures: list[str] = []
    for text, expected in AUTO_CASES.items():
        actual = automatic_action(text)
        if actual != expected:
            failures.append(f"automatic {text!r}: expected={expected!r} got={actual!r} top={ranking(text)[:3]}")
    for text, expected in EXPLICIT_CASES.items():
        actual = explicit_action_contract(text)
        if actual != expected:
            failures.append(f"explicit {text!r}: expected={expected!r} got={actual!r} top={ranking(text)[:3]}")
    reviewed = [
        __import__("json").loads(line)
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
    if visible_precision < 0.98:
        failures.append(
            f"reviewed automatic visible precision below 0.98: {visible_precision:.4f}"
        )

    print(
        f"tip policy regressions: auto={len(AUTO_CASES)} explicit={len(EXPLICIT_CASES)} "
        f"reviewed_visible_precision={visible_precision:.4f} "
        f"reviewed_coverage={visible_coverage:.4f} failures={len(failures)}"
    )
    for failure in failures:
        print(f"FAIL: {failure}")
    if failures:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
