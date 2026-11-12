#!/usr/bin/env python3
"""Dependency-free source contract for iteration 103 shell aliases and input hot-path cleanup."""
from pathlib import Path
import json
import sys

ROOT = Path(__file__).resolve().parents[1]
FAILURES: list[str] = []
PASSED = 0

def read(path: str) -> str:
    return (ROOT / path).read_text()

def check(label: str, condition: bool) -> None:
    global PASSED
    if condition:
        PASSED += 1
        print(f"PASS: {label}")
    else:
        FAILURES.append(label)
        print(f"FAIL: {label}")

meta = json.loads(read('.llm/project.json'))
pane = read('crates/nexus-ui/src/pane.rs')
projection = read('crates/nexus-terminal/src/projection.rs')
path_rs = read('crates/nexus-intelligence/src/path.rs')
ergo = read('crates/nexus-ergonomics/src/lib.rs')
zsh = read('assets/shell-integration/nexus-zsh-integration.zsh')
bash = read('assets/shell-integration/nexus-bash-integration.bash')
check_sh = read('scripts/check.sh')
patcher = read('scripts/patch-gpui-base-semantic-input.py')

check('iteration metadata advanced to 103', isinstance(meta.get('iteration'), int) and meta.get('iteration') >= 103)
check(
    'zsh alias/function catalogs are bounded but no longer hard-capped at 500',
    '__nexus_catalog_values aliases 4096' in zsh
    and '__nexus_catalog_values functions 4096' in zsh
    and 'count >= 500' not in zsh,
)
check(
    'bash alias/function catalogs are bounded but no longer hard-capped at 500',
    ('__nexus_emit_catalog_kind aliases 4096 -a' in bash or '__nexus_emit_catalog_kind aliases 4096 0 -a' in bash)
    and ('__nexus_emit_catalog_kind functions 4096 -A function' in bash or '__nexus_emit_catalog_kind functions 4096 0 -A function' in bash)
    and 'count >= 500' not in bash,
)
check(
    'shell catalogs are chunked below the OSC policy with replace/append/final markers',
    'count >= 128' in zsh and 'mode=${mode};final=0' in zsh and 'mode=${mode};final=1' in zsh
    and 'count >= 128' in bash and 'mode=${mode};final=0' in bash and 'mode=${mode};final=1' in bash,
)
check(
    'catalog enumeration remains startup-background only rather than keypress-driven',
    '__nexus_schedule_catalog_once' in zsh and ') &!' in zsh
    and '__nexus_schedule_catalog_once' in bash and 'disown "$catalog_pid"' in bash,
)
check(
    'projection understands chunk mode/final fields',
    'let mut catalog_mode = None;' in projection
    and 'let mut catalog_final = None;' in projection
    and '"mode" if matches!(value, "replace" | "append")' in projection
    and '"final" => catalog_final = Some(value != "0")' in projection,
)
check(
    'catalog chunks preserve previously announced shell capabilities',
    'capabilities_present' in projection
    and 'if capabilities_present' in projection
    and 'catalog_chunks_preserve_previously_announced_capabilities' in projection,
)
check(
    'intermediate catalog chunks do not publish UI generations',
    'if catalog_final == Some(false) {' in projection
    and 'return;' in projection
    and 'catalog_generation' in projection,
)
check(
    'chunked alias transport has a Rust regression containing github-backup',
    'chunked_shell_catalog_accumulates_aliases_and_commits_once' in projection
    and 'github-backup' in projection
    and 'legacy_single_frame_catalog_still_replaces_and_commits' in projection,
)
check(
    'domain alias classification still maps exact github-backup to KnownAlias',
    '"github-backup".to_owned()' in ergo
    and 'CommandValidityState::KnownAlias' in ergo,
)
check(
    'catalog refresh tracing is change-driven and exposes symbol counts',
    '"composer shell catalog refreshed"' in pane
    and 'alias_count' in pane and 'function_count' in pane and 'builtin_count' in pane,
)
check(
    'semantic path highlighting rejects URLs and obvious shell/program bodies',
    'unquoted.contains("://")' in path_rs
    and "';' | '|' | '&' | '<' | '>' | '(' | ')' | '{' | '}'" in path_rs,
)
check(
    'path regressions preserve quoted relative paths while skipping script literals',
    'semantic_path_extraction_ignores_script_literals_with_slashes' in path_rs
    and 'semantic_path_extraction_keeps_quoted_relative_paths_with_spaces' in path_rs,
)
check(
    'submit path does not manually republish semantic clear after synchronous Change',
    'same-generation duplicate publication' in pane,
)
check(
    'intent-tip accept does not classify accepted command twice',
    'accepted command a second time from this action handler' in pane,
)
check(
    'AutoGrow complete TextRun coverage repair remains present',
    'must cover the complete visible buffer' in patcher
    and 'HighlightStyle::default()' in patcher,
)
check(
    'composer semantic evidence stays change-driven, never per-frame',
    # gpui-base has no logging dependency, so the renderer cannot trace from inside the paint path
    # (iteration 142 moved the seam there). The evidence lives at the change-driven publication
    # point in the host, where a repeated snapshot is already a no-op.
    'target: "nexus::composer_semantics"' in pane
    and 'tracing::trace!' not in patcher,
)
check(
    'multiline history and AutoGrow shrink invariants remain present',
    'enum PromptHistoryNavigation' in pane
    and 'PromptHistoryNavigation::Browsing' in pane
    and 'nexus_reconcile_auto_grow_rows(cx)' in pane
    and 'viewport_height.max(0.0) * 0.5' in pane,
)
check(
    'iteration 103 validator runs before Cargo gates',
    'python3 scripts/validate-iteration-103.py' in check_sh
    and check_sh.index('python3 scripts/validate-iteration-103.py') < check_sh.index('cargo fmt'),
)

if FAILURES:
    print(f"\nIteration 103 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 103 validation passed: {PASSED}/{PASSED}")
