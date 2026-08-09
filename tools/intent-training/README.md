# Nexus intent ML training

This directory owns **developer/release tooling only**. Nexus itself never launches Python and does
not download datasets at runtime.

## What ships in Git

The small release models under `assets/intent/` **are committed to Git**:

- `tip-gate-v1.bin` — 3-way `AUTO_TIP / EXPLICIT_ONLY / NO_TIP` pre-Cactus product gate;
- `router-v1.bin` — coarse semantic-family router;
- `action-router-v1.bin` — concrete action reranker;
- `confidence-v1.json` — post-Cactus application confidence policy.

Committing these artifacts is intentional: `nexus-local-intent` uses `include_bytes!`/`include_str!`,
so every checkout/build is offline, deterministic, and does not need a training environment.

Raw third-party repositories, generated weak corpora, and the Python venv are ignored via
`.gitignore` (`.intent-data/`, `.venv-intent/`). The curated Nexus training/eval JSONL and model
metadata remain tracked so release quality can be audited.

## Environment

The normal pipeline uses only Python stdlib. `uv` is recommended for an isolated interpreter:

```bash
uv venv .venv-intent --python 3.11
uv sync --project tools/intent-training
source .venv-intent/bin/activate
```

No GPU is required. The optional `benchmark` extra is reserved for comparing scikit-learn
classifiers; it is not required to build release models.

## One-command model build

Bundled/curated data only (fully offline):

```bash
just intent-ml-train
```

Fetch the optional public corpora first and train with conservatively mapped weak examples:

```bash
just intent-ml-train-external
```

The external path performs:

1. clone/update `tldr-pages/tldr`, `withfig/autocomplete`, and `TellinaTool/nl2bash` into
   `.intent-data/sources/`;
2. record exact resolved Git commits in `.intent-data/provenance.json`;
3. map only high-confidence command structures into **existing** Nexus actions;
4. down-weight weak external rows during linear-model training so they enrich recall without swamping curated Nexus examples;
5. build Family Router / Action Router / TipGate datasets;
6. train all three tiny linear models;
7. run router, gate, and selective-tip evaluations;
8. export the Needle DevOps fine-tune dataset;
9. write `assets/intent/model-bundle-v1.json` with release artifact hashes.

External data never creates a command recipe or renderer. Unmapped commands are ignored. Fig is
currently used as a command-capability inventory, not direct NL training authority.

To reproduce a previously committed external-data snapshot after `source-provenance.json` contains
resolved source commits:

```bash
python3 tools/intent-training/sync_datasets.py --locked
python3 tools/intent-training/train_pipeline.py --use-cached-external
```

`--locked` fetches the exact recorded commits instead of moving branch heads. The currently shipped
iteration-79 model bundle records `bundled_curated_only` provenance because this packaging host
cannot fetch the optional public corpora; target/release training can opt into them explicitly.

## Manual training steps

```bash
python3 tools/intent-training/sync_datasets.py
python3 tools/intent-training/build_external_corpus.py
python3 tools/intent-training/build_dataset.py
python3 tools/intent-training/build_action_dataset.py
python3 tools/intent-training/build_tip_gate_dataset.py
python3 tools/intent-training/train_router.py
python3 tools/intent-training/train_action_router.py
python3 tools/intent-training/train_tip_gate.py
python3 tools/intent-training/evaluate_router.py
python3 tools/intent-training/evaluate_action_router.py
python3 tools/intent-training/evaluate_tip_gate.py
python3 tools/intent-training/evaluate_tip_policy.py
```

## Release checks

The model build must not be accepted only because training loss improved. Check:

- TipGate thresholded **automatic visible precision**;
- action-router top-3 recall and critical top-1 regressions;
- exact train/eval phrase leakage is zero;
- command-tip selective policy never turns known ambiguous/unsupported input into a wrong command;
- Rust tests still validate entities, target OS, semantic grounding, renderer safety, and Cactus
  bounded-tool behavior without requiring the native Needle model.

Then run the native project gates:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

Finally run `just run` on the target Mac and manually test automatic vs explicit (`Cmd+Enter`)
command tips.

## External source policy

`tldr` content is CC-BY-4.0; Fig autocomplete specs are MIT; NL2Bash `data/bash` is separately MIT
licensed. `dataset_sources.json` documents roles/licenses. Before redistributing a derived corpus or
new model trained with external data, review attribution requirements and keep the generated source
provenance alongside the release model metadata.
