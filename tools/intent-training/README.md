# Nexus local-intent training tooling

These scripts are release/developer tools only. They are never executed by the shipped terminal.
The shipped runtime stays fully offline and uses only compact checked-in linear classifier artifacts
plus Cactus/Needle for one bounded function-calling inference.

## Two learned routing layers

Nexus deliberately uses two tiny classifiers instead of a large embedding/LLM router:

1. `router-v1.bin` is the **family router**. It is a broad, multilingual, high-recall semantic
   neighborhood signal. It must not be treated as exact action authority.
2. `action-router-v1.bin` is the **action router**. It distinguishes close DevOps operations such
   as SSH vs ping vs traceroute, host process vs Docker process listing, inspect vs stop, and
   service status/log/control. It can abstain through the learned `other` class.

Both use hashed Unicode character 3–5 grams plus token features and multinomial logistic
classification. New human languages are added through reviewed training/eval utterances, not
production keyword branches. The Rust runtime has no Python or deep-learning dependency.

## Scripts

- `build_dataset.py` builds multilingual semantic-family training/eval data. Evaluation is split by
  whole seed templates before augmentation so trivial variants cannot leak across train/eval.
- `train_router.py` trains the family router and writes `assets/intent/router-v1.bin` plus metadata.
- `evaluate_router.py` verifies independent EN/RU/multilingual family holdouts. Top-3 recall is the
  hard metric because this layer is advisory/high-recall rather than exact action authority.
- `build_action_dataset.py` builds the action-level corpus from reviewed end-to-end regressions,
  hard-confusion DevOps examples and current semantic action definitions. Incomplete/unsupported
  requests are represented as `other` rather than being forced into a nearby command.
- `train_action_router.py` trains `assets/intent/action-router-v1.bin`.
- `evaluate_action_router.py` is the exact reviewed semantic gate. It requires high top-3 recall
  and explicit top-1 correctness for critical target-device regressions such as SSH, traceroute,
  Docker process listing, ping and local-port inspection.
- `export_needle_dataset.py` exports reviewed exact action/argument labels plus safe
  `nexus_no_match` negatives for the pinned upstream Needle fine-tuning workflow. It deliberately
  refuses to fabricate final actions from coarse family labels.
- `calibrate.py` fits the post-hoc application confidence model from real held-out Needle decision
  observations.

## Production model policy

A production Needle DevOps fine-tune requires a substantially larger reviewed **action-level**
corpus with exact typed arguments and hard negatives. Feed that corpus into the pinned official
Needle fine-tuning workflow, convert/package CQ4, update the model revision/hash lock, then rerun
end-to-end action accuracy, latency, RSS and risk-class precision on target devices.

Do not generate authoritative command strings as model labels. Needle selects semantic functions
and typed arguments; Nexus validates factual grounding and renders the platform/shell command.
