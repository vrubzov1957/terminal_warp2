# Iteration 77 — Cactus semantic-v2 native repair and DevOps recommendation audit

## Scope

This iteration uses iteration 76 as the source candidate, the post-clean target-Mac compiler output
as the native defect inventory, and `nexus-terminal-cactus-devops-semantic-engine-v2-tz.md` as the
quality architecture contract.

The work has four independent goals:

1. repair all known Rust 1.97.1 / Clippy / test failures from the target Mac;
2. make incremental/full Cargo cleanup explicit and safe through Just;
3. restore normal editor multi-click selection semantics;
4. improve Cactus command tips without returning to language-specific keyword rule trees.

## Upstream fit: what Needle should do

Current Cactus material describes Needle as a 26M single-shot tool/function-calling model and
characterizes tool calling as retrieval-and-assembly rather than broad reasoning. Cactus also
explicitly recommends testing/fine-tuning small models against the application's own tool surface.

Sources:

- https://cactuscompute.com/blog/needle
- https://docs.cactuscompute.com/latest/docs/cactus_engine/

That supports the Nexus authority split:

```text
terminal/shell authority
-> language-neutral factual extraction
-> compact learned semantic retrieval
-> bounded actions + nexus_no_match
-> one Needle function call
-> typed/semantic grounding
-> application confidence/risk gate
-> late deterministic OS/shell renderer
-> non-executing tip
```

Needle is not asked to write arbitrary shell, infer missing hosts/PIDs/paths, choose OS syntax, or
perform multi-step DevOps reasoning.

## Why iteration 76 still failed semantically

A family classifier is intentionally broad. `network.connectivity` cannot by itself reliably
separate ping, DNS, route table, traceroute and SSH. Likewise `process.inspect` cannot distinguish
host process listing from `docker ps` when product-name natural language is involved.

The iteration-76 hard top-family veto also meant that a good fine-grained semantic choice could be
suppressed by a coarse family miss.

Iteration 77 therefore uses two learned layers:

```text
FamilyRouter   -> broad top-k semantic context / high recall
ActionRouter   -> exact DevOps operation discrimination / learned abstention
```

Both are compact multinomial logistic classifiers over hashed Unicode char 3–5-grams + token
features. Character subword features are a deliberately lightweight way to handle morphology,
transliteration, misspellings and unseen word forms without copying runtime rules for every human
language. This follows the engineering pattern established by efficient text-classification work
such as fastText, while Nexus ships its own bounded classifier artifact rather than a fastText
runtime.

References:

- https://arxiv.org/abs/1607.01759
- https://arxiv.org/abs/1612.03651

## Semantic pipeline after iteration 77

### E0 — shell/editor ownership

Real shell input, known CLI subcommands, completion, ghost suggestions, IME/paste/private/TUI state
remain ahead of Cactus.

A new distinction matters for product-prefixed natural language:

```text
docker ps        -> known static shell invocation
docker процессы -> learned natural-language action routing
```

This is determined from the existing static CLI specs plus a compact learned action decision, not
from RU/EN word lists.

### E1 — structural eligibility

No human-language verb dictionary. Shell syntax/control/multiline/private/modal/known-command facts
remain deterministic.

### E2 — technical entities

Language-neutral parsing continues to own integers/ports, HostLike, URLs, paths, dimensions and
other factual spans. A bare `8080` is not a host; `8.8.8.8` is HostLike.

### E3 — capability possibility mask

Capability state is now tri-state. An uninitialized cache is **unknown**, not `binary absent`.
Only an authoritative known-missing dependency removes an action.

### E4a — family router

High-recall advisory signal. It no longer vetoes a high-confidence compatible exact action merely
because that action's coarse family is outside top two.

### E4b — action router

New exact semantic signal with learned `other` class. Strong action + margin locks the candidate
set. Strong action with missing mandatory factual anchor fails closed.

Key target outcomes:

```text
ssh + real host          -> remote.ssh_connect
ssh without host         -> other / abstain
traceroute + host        -> net.trace_route
traceroute without host  -> other / abstain
docker processes         -> docker.ps
доккер процессы          -> docker.ps
```

### E5 — bounded Needle call

At most eight Nexus semantic candidates; normal strong decisions are much narrower. Mandatory
`nexus_no_match` is always appended.

Cactus Tool RAG stays disabled (`tool_rag_top_k=0`). Current docs define it as selecting top-k
relevant tools but do not specify a mandatory/pinned tool contract. Enabling it after Nexus already
retrieved candidates could remove the abstention function and would duplicate routing work.

### E6 — semantic/argument consistency

Final call must be inside bounded candidates; slots are typed; model-produced target values must be
grounded in user input or be an explicit deterministic safe default. High-margin ActionRouter vs
Needle disagreement is rejected. State-changing decisions are held to stricter evidence.

### E7 — application confidence / abstention

Cactus raw confidence remains diagnostic input only. The product's visible-tip precision gate is
owned by Nexus.

### E8 — late renderer

Only after semantic selection do platform/shell/dependency renderers produce `traceroute`, `tracert`,
`lsof`, `ss`, PowerShell, etc.

## Traceroute ontology

New `net.trace_route` action:

- read/network-request semantic intent, not route-table inspection;
- HostLike required;
- macOS/Linux -> `traceroute`;
- Windows -> `tracert`;
- explicit confusion set against ping/DNS/routes/SSH.

The catalog now has 43 actions.

## Router quality

Family holdout:

```text
all:   top1=0.9065 top3=0.9928 (139)
EN:    top1=0.9250 top3=1.0000 (40)
RU:    top1=0.9333 top3=0.9778 (45)
multi: top1=0.8704 top3=1.0000 (54)
```

Action reviewed semantic regressions:

```text
rows=73
top1=0.9589
top3=1.0000
critical top1=8/8
```

The action-level metric, not family exact top-1, is the relevant pre-Needle quality signal.

## Cargo clean policy

Per Cargo Book:

- `cargo clean --workspace` cleans workspace-member artifacts;
- bare `cargo clean` removes the complete Cargo target directory.

Just therefore exposes:

```text
just clean        -> clean-recent -> cargo clean --workspace
just clean-recent -> cargo clean --workspace
just clean-full   -> cargo clean
```

No source/asset/model directories are manually deleted.

## Editor multi-click

Composer now normalizes:

```text
double click -> Unicode word
triple click -> entire draft
```

using public InputState/InputAction paths instead of internal selection mutation.

## Native verification status

The target-Mac log proves `cargo check --workspace --all-targets --all-features` passed after the
user's targeted clean, then exposed remaining Clippy/test issues. Those exact source issues are
repaired here.

The packaging host itself has no Rust toolchain, `just`, `zsh`, AppKit or target Cactus runtime, so
iteration 77 remains PARTIAL until a fresh target-Mac run proves:

```text
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
just run
```
