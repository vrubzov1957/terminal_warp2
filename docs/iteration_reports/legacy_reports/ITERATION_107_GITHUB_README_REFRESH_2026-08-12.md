# Iteration 107 — GitHub README refresh

## Scope

Iteration 107 is documentation-only. It replaces the old implementation-dump style root README with a GitHub front page that explains the product before enumerating implementation details.

## Source basis

The README is grounded in:

- the iteration-106 repository state and its current `Justfile` / scripts;
- `docs/ARCHITECTURE.md`, `docs/IMPLEMENTATION_STATUS.md` and recent iteration notes;
- the central product roadmap supplied for the iteration;
- the product mission notes supplied by the user.

No runtime architecture, Rust code, dependency or feature flag was changed.

## README structure

The new Russian README now presents:

1. product icon, screenshot and one-sentence positioning;
2. the "do not replace CLI" product philosophy and latency/local-first priorities;
3. current terminal, composer, semantic highlighting, Cactus, search, Git, SSH, Project Workspace, AI/MCP and Luau Skills capabilities;
4. an explicit "what Nexus does not replace" section;
5. current keyboard shortcuts;
6. the actual repository stack and architecture links;
7. current macOS bootstrap/run/build/QA/package commands from `Justfile` and scripts;
8. semantic/AI trace commands and the warning not to benchmark with per-frame paint TRACE;
9. local-first/privacy boundaries and a compact roadmap direction;
10. contributor-facing engineering invariants.

## Accuracy boundary

The README deliberately distinguishes implemented foundations from full roadmap completion. SSH is described as a foundation rather than a completed Termius-class manager; AI/MCP/Skills are optional layers; target macOS validation remains a release requirement.

## Validation

`scripts/validate-iteration-107.py` verifies that:

- required product/stack/feature sections are present;
- every documented `just` recipe exists in the current `Justfile`;
- repository-local README links and images resolve;
- the root README no longer falls back to the old implementation-dump heading;
- the front page remains bounded in size.

The validator is added to `scripts/check.sh` after iteration 106.
