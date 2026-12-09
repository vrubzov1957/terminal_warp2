# ADR-0066: Retire point-in-time iteration validators from the local gate

**Status:** accepted
**Date:** 2026-12-10
**Iteration:** 156K
**Working document:** `docs/working/nexus-terminal-iteration-156K-working.md`

## Context

`scripts/check.sh` ran every `scripts/validate-iteration-NN.py` from iteration 58 through 127.
Those scripts were written as point-in-time acceptance checks: they assert exact marker strings,
document paths and renderer internals that were true at the end of their iteration. Later
iterations intentionally moved the legacy reports, replaced the composer card, changed the
timeline renderer and renamed UI helpers, so most of the old checks now fail on current code even
though the product works. The gate stopped after iteration 58, which meant `check.sh` was not a
usable local signal for many releases. CI already used only `scripts/static-validate.py` plus the
Rust checks.

Keeping the old scripts in the gate has two bad outcomes: either every iteration spends time
rewriting historical assertions, or the gate is ignored. Neither protects the product.

## Decision

1. The local gate runs `scripts/static-validate.py` and a new `scripts/validate-current.py`.
   `validate-current.py` checks the invariants that still define Nexus: the transport and remote
   client shape, daemon ownership, the thin CLI and its exit codes, remote layout, the dark
   default, the visual harness, packaging and the accepted ADRs.
2. The `validate-iteration-NN.py` files stay in the repository as historical records. They are no
   longer invoked by `check.sh` and must not be used to judge current code.
3. New work adds checks to `static-validate.py` or `validate-current.py`. A per-iteration script is
   allowed as a one-off investigation, but it is not a permanent gate.
4. CI keeps running the static validator and the Rust checks; it does not need the retired scripts.

## Alternatives

- **Rewrite every historical validator for current code.** Rejected: the scripts assert details
  that were deliberately replaced, and the rewrite would cost more than the value it adds.
- **Delete the historical scripts.** Rejected: they are useful evidence of what each iteration
  verified, and deleting them would erase the history.
- **Keep the gate red and rely on CI.** Rejected: a local gate that always fails trains people to
  ignore it, and the 156K remote work needs a reliable pre-merge check.

## Consequences

- `scripts/check.sh` can pass on current code, so a local run means something again.
- Historical validators are preserved but explicitly not authoritative.
- A future change that breaks a current invariant must extend `validate-current.py` or
  `static-validate.py`; adding a new numbered validator is not enough.
