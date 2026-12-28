#!/usr/bin/env python3
"""Validate committed pre-Cactus model hashes, exact dense-matrix size and total size budget."""

from __future__ import annotations

import hashlib
import json
import struct
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ASSETS = ROOT / "assets/intent"
BUNDLE = ASSETS / "model-bundle-v1.json"
TOTAL_MODEL_BUDGET = 4 * 1024 * 1024
MODEL_META = {
    "assets/intent/router-v1.bin": ASSETS / "router-v1.json",
    "assets/intent/action-router-v1.bin": ASSETS / "action-router-v1.json",
    "assets/intent/tip-gate-v1.bin": ASSETS / "tip-gate-v1.json",
}


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def expected_dense_model_bytes(path: Path, meta_path: Path) -> int:
    data = path.read_bytes()
    if len(data) < 14:
        raise SystemExit(f"model is truncated: {path}")
    dimension, label_count = struct.unpack_from("<IH", data, 8)
    meta = json.loads(meta_path.read_text(encoding="utf-8"))
    labels = meta.get("labels", meta.get("families"))
    if dimension != meta["feature_dim"] or label_count != len(labels):
        raise SystemExit(f"model/meta dimension mismatch: {path}")
    label_bytes = sum(2 + len(label.encode("utf-8")) for label in labels)
    return 8 + 4 + 2 + label_bytes + 4 * label_count + 4 * dimension * label_count


def main() -> None:
    bundle = json.loads(BUNDLE.read_text(encoding="utf-8"))
    artifacts = {item["path"]: item for item in bundle["artifacts"]}
    total = 0
    for relative, item in artifacts.items():
        path = ROOT / relative
        if not path.exists():
            raise SystemExit(f"model-bundle artifact missing: {relative}")
        actual_size = path.stat().st_size
        actual_hash = sha256(path)
        if actual_size != item["bytes"] or actual_hash != item["sha256"]:
            raise SystemExit(f"model-bundle hash/size mismatch: {relative}")
        total += actual_size
        if relative in MODEL_META:
            expected = expected_dense_model_bytes(path, MODEL_META[relative])
            if actual_size != expected:
                raise SystemExit(
                    f"unexpected dense model size: {relative}: actual={actual_size} expected={expected}"
                )
            print(f"{relative}: {actual_size} bytes (exact dense f32 layout)")
    if bundle.get("total_artifact_bytes", total) != total:
        raise SystemExit("model-bundle total_artifact_bytes mismatch")
    if total > TOTAL_MODEL_BUDGET:
        raise SystemExit(
            f"pre-Cactus model bundle exceeds {TOTAL_MODEL_BUDGET} byte budget: {total}"
        )
    print(
        f"pre-Cactus artifact bundle: {total} bytes / {total / (1024 * 1024):.3f} MiB (budget 4 MiB)"
    )


if __name__ == "__main__":
    main()
