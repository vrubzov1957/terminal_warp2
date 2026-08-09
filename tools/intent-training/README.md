# Nexus local-intent training tooling

These scripts are release/developer tools only. They are never executed by the shipped terminal.

- `build_dataset.py` builds multilingual semantic-family training/eval data. Evaluation is split by whole seed templates **before** augmentation so capitalization/punctuation variants cannot leak across train/eval; `TRAIN_ONLY_SEEDS` contains hard-confusion paraphrases used only for learning.
- `train_router.py` trains the tiny hashed Unicode char/token multinomial-logistic family router and writes `assets/intent/router-v1.bin`. It uses only the Python standard library; the shipped Rust runtime is just a bounded matrix-vector classifier and has no Python dependency.
- `evaluate_router.py` checks the separate reviewed command-tip regression corpus against the shipped router artifact.
- `export_needle_dataset.py` exports reviewed exact action/argument labels from the end-to-end regression corpus plus safe `nexus_no_match` negatives. It deliberately refuses to fabricate final actions from coarse family-level data.
- `calibrate.py` fits the post-hoc application confidence model from real held-out Needle eval observations.

A production Needle DevOps fine-tune requires a reviewed **action-level** corpus with exact typed arguments. Once that corpus exists, feed the exported upstream-compatible JSONL into the pinned official Needle fine-tuning workflow, convert/package CQ4, then update the Needle revision/hash lock and rerun the full eval matrix. Do not generate authoritative command strings as training labels.
