# Nexus Terminal — iteration 136 report

Status: **PARTIAL** — the defect that produces the reported permanent "Warming up terminal" hang is
found, fixed and covered by tests that fail against the previous behaviour. What is *not* proven is
the last link of the diagnosis: the capture shows a dead shell-integration bootstrap directory but
cannot name the agent that removed it, because the old code logged nothing about that path. §6 gives
the one experiment that settles it on the target machine.

Working document: `docs/working/nexus-terminal-iteration-136-working.md`.
Decision record: `docs/adr/0027-shell-integration-bootstrap-directory-lifetime.md`.

---

## 1. Baseline and the role of the input material

* **Source of truth:** the working tree at `/Users/user/Dev/terminal_warp2`, branch `main`, HEAD
  `2f7d129`. Only `docs/working/`, `docs/adr/`, `docs/iteration_reports/`, `CHANGELOG.md`,
  `.llm/project.json` and `crates/nexus-session/src/bootstrap.rs` were touched.
* **Input of this iteration (primary evidence):** the client's in-place directory `data-136/`,
  containing
  * `nexus-diagnostics-1791992364910.json` and `nexus-diagnostics-1791992445770.json` — diagnostics
    snapshots taken at 18:38 and 18:40 local time,
  * `nexus.log` — the application log covering `2026-10-14T01:40:17Z … 15:40:54Z` (UTC; the client's
    local time is UTC+3, so 18:38/18:40 local is 15:38/15:40 UTC).
* **Prior context (statements to be checked, not facts):**
  `docs/iteration_reports/nexus-terminal-iteration-133-report.md` and
  `docs/iteration_reports/nexus-terminal-iteration-133-stage2-data-collection.md` had already
  established that the phase shown as "Warming up terminal" is `ClassicFallbackReady`, and had
  explicitly left the root cause open because no capture had ever been taken *while* a tab was
  wedged. `.llm/project.json` listed that as deferred work:
  *"frozen-tab / Warming-up hang remediation: the snapshot must be taken while a tab is wedged."*
  This iteration had exactly that capture, so iteration 133's deferred item is now actionable.
* **Reference only:** the Warp sources at `/Users/user/Dev/warp` (consulted for context; no Warp code
  was copied).
* **Not supplied:** a running application copy or a database; the Warp reference was not needed to
  decide anything.

### 1.1 What the input actually shows

Both snapshots describe one process (`pid 64337`, `version 0.3.0`, macOS aarch64, **uptime
3.249 days**) and one 6-tab workspace. Tab 2 is the reported hang:

```
index 2, active, cwd yt_api, remote false
  bootstrap_phase:  "Warming up terminal", session_status: "ready", session_attached: true
  terminal_revision: 5 / 4        blocks_total: 87 / 0
  all 8 channel gauges: depth 0, saturation_percent 0
```

The log contains exactly two `terminal bootstrap requested` events — the client's two reproduction
attempts — and **both fail identically**:

| Attempt | Session | Spawned | Fell out of the integration budget |
|---|---|---|---|
| 1 | `0b843f5c-…` | 15:38:27.377Z | 15:38:32.445Z, dwell 5069 ms → `ClassicFallbackReady` (blocks 87) |
| 2 | `327d5e21-…` | 15:40:30.002Z | 15:40:35.021Z, dwell 5019 ms → `ClassicFallbackReady` (blocks 0) |

Three decisive observations:

1. **Nothing is blocked and nothing failed.** Both spawns succeed (`opened PTY elapsed_ms=1`,
   `spawned terminal session process_id=Some(82810) spawn_ms=11`, `received first terminal snapshot
   elapsed_ms=17`) and `grep -c ERROR nexus.log` is 0. Every queue gauge on the stuck tab is empty,
   so backpressure, a blocked worker and a stalled UI thread are all excluded.
2. **The new shell never talks.** Session `327d5e21` emits **no**
   `authoritative terminal performance sample` line at all in the 24 s after spawn, while the
   long-lived session `ceb86874` emits one every ~5 s right to the end of the file. That sampler is
   driven by the PTY-reader path (`session.rs:266`), so its absence means the PTY produced no
   bytes; `blocks=0` means no OSC 633 markers either.
3. **The 5 s budget is a plain timeout, not a "slow shell".** `prepared shell integration warm-up
   policy shell=/bin/zsh managed_wrapper=true configured_timeout_ms=1500 effective_timeout_ms=5000`
   (`profile.rs:178`). Expiry means the handshake never completed.

### 1.2 The code path behind the symptom

`SessionBootstrapPhase::ClassicFallbackReady.label()` is literally `"Warming up terminal"`
(`pane.rs:4321-4350`); `bootstrap_phase_for_snapshot` maps
`status == Ready && interaction_mode == ClassicTerminalFallback` onto it (`pane.rs:27089`); and
`ClassicTerminalFallback` is what the projection engine selects when the integration budget expires
(`session.rs:1660`). So:

**shell integration handshake never verified → 5 s budget expires → classic fallback → the phase
the user reads as "Warming up terminal"**, and nothing ever re-runs the handshake, so it stays
there until the tab is reopened or the application restarts.

## 2. Root cause

`crates/nexus-session/src/bootstrap.rs` gives every local tab shell integration by starting the
shell with `ZDOTDIR` (zsh) or `--rcfile` (bash) pointing at a generated directory that holds a
wrapper rc file and `nexus-integration.{zsh,bash}`. Commit `1a17de4` ("instant session bootstrap",
iteration 13) replaced the original per-session directory with a **process-lifetime cache**:

```rust
static ZSH_BOOTSTRAP: OnceLock<Arc<TempDir>> = OnceLock::new();   // + two bash variants
```

and `cached_bootstrap` returned that entry **without ever checking that it still existed**. The
directory lives under `$TMPDIR` (`tempfile::Builder::…tempdir()`), i.e. in a location the operating
system is documented to purge — on macOS `/etc/periodic/daily/110.clean-tmps` deletes temporary
entries that have not been accessed for **three days**, and `dirhelper` applies the same policy to
the per-user `$TMPDIR`.

Once that directory (or just the files inside it) is gone, every later session still receives
`ZDOTDIR=<dead path>`. zsh then finds no `.zshenv`/`.zprofile`/`.zshrc`/`.zlogin` under `ZDOTDIR` —
it does **not** fall back to `$HOME`, because `ZDOTDIR` is explicit — so it starts as a bare shell
with no user configuration and no Nexus integration:

* the process spawns fine and a pid exists → "spawn is healthy" in the log;
* no OSC 633 traffic → `blocks=0` and no verified prompt → the 5 s budget expires;
* nothing ever rebuilds the cache → **process-wide and permanent**, exactly the reported "only a
  restart of Nexus Terminal helps";
* long-lived tabs are unaffected, because their shells started before the purge — the exact
  asymmetry visible in the capture (four old sessions healthy, both new ones stuck).

This also explains why iteration 133 could not close it: with a *healthy* capture the transition
through `ClassicFallbackReady` takes ~1 ms, and the warm-up log line `managed_wrapper=true` is true
for both a healthy and a dead cache, so nothing in the earlier data could distinguish the two.

**Confidence and its limit.** Which agent removed the directory is *not* directly observed, because
no code logged that path. The macOS three-day temporary-file policy is the prime candidate — the
process had been up 3.249 days, i.e. just past that threshold — and the symptom shape
(works at first → breaks permanently → only a restart recovers) is the signature of a shared
resource that silently vanished. The fix is deliberately agnostic to the remover: any mechanism
that deletes a temporary path (a cleanup daemon, a `/tmp` reaper, disk-pressure reclamation, a
container reset) is covered. §6 contains the experiment that turns this inference into an
observation.

## 3. What was done

### 3.1 The shared bootstrap directory is now a lease, not an asset

`crates/nexus-session/src/bootstrap.rs`:

* The three process-global caches changed from `OnceLock<Arc<TempDir>>` to
  `Mutex<Option<Arc<TempDir>>>` so an unusable entry can be replaced instead of being frozen for
  the process lifetime.
* `cached_bootstrap` now takes the list of files the wrapper promises to the shell
  (`ZSH_BOOTSTRAP_FILES` / `BASH_BOOTSTRAP_FILES`) and verifies the cached directory before reuse.
  A failing entry is **rebuilt and swapped in**, under the lock (so concurrent tab spawns cooperate
  on one winner) with the replaced guard dropped after the lock is released (so deleting the stale
  directory cannot delay another tab's spawn).
* `bootstrap_directory_is_intact` requires the directory to exist **and** every promised file to
  exist and be non-empty. Both shapes of a purge are caught: the directory vanishing, and the
  directory surviving with its contents wiped. A truncated file is caught too.
* Rebuilding emits a `WARN` naming the directory. This is what closes the diagnostic blind spot
  described in §2 — the next occurrence will be provable from the log instead of inferred.
* The initialisers were extracted into `initialize_zsh` / `initialize_bash` so the cache logic is
  directly testable without spawning a shell.
* A poisoned cache lock is taken back rather than turned into a failed spawn: the cache holds no
  invariant an unwinding writer could break.

Deliberately unchanged: the sharing optimisation itself (its purpose — not rewriting identical files
per tab — is still valid), the phase names and labels, the UI, the bootstrap state machine, and the
5 s warm-up policy. Automatic retry/kill was **not** added: it would hide the cause, and
`scripts/validate-iteration-25.py` explicitly forbids reintroducing an automatic timed terminal
handoff.

### 3.2 Tests

Six tests added to `crates/nexus-session/src/bootstrap.rs`:

| Test | Purpose |
|---|---|
| `intact_cached_bootstrap_directory_is_reused` | the sharing optimisation still holds (`Arc::ptr_eq`) |
| `purged_cached_bootstrap_directory_is_rebuilt_instead_of_reused` | directory removed → rebuilt, and the new wrapper points at the **new** directory, not the purged path |
| `wiped_cached_bootstrap_files_are_rebuilt_instead_of_reused` | directory survives, files removed → still detected |
| `truncated_bootstrap_file_is_not_treated_as_intact` | non-empty requirement |
| `missing_bootstrap_directory_is_not_treated_as_intact` | existence requirement |
| `bash_bootstrap_is_validated_with_its_own_files` | the bash variants get the same protection |

They drive `cached_bootstrap` with a **local** cache cell, so they cannot disturb the existing
`immutable_zsh_bootstrap_is_reused_between_sessions` contract (which still passes).

**They fail against the previous behaviour.** With the validation temporarily removed (i.e. the old
unconditional `return Ok(Arc::clone(existing))`), `purged_…`, `wiped_…` and
`bash_bootstrap_is_validated_…` all fail:

```
test bootstrap::tests::purged_cached_bootstrap_directory_is_rebuilt_instead_of_reused ... FAILED
test bootstrap::tests::bash_bootstrap_is_validated_with_its_own_files ... FAILED
test bootstrap::tests::wiped_cached_bootstrap_files_are_rebuilt_instead_of_reused ... FAILED
test result: FAILED. 9 passed; 3 failed
```

The change was restored afterwards and re-verified.

## 4. Changed and new files

| Path | Change |
|---|---|
| `crates/nexus-session/src/bootstrap.rs` | the fix: validated/self-healing bootstrap cache, extracted initialisers, names for the wrapper files, rebuild `WARN`, six tests |
| `docs/adr/0027-shell-integration-bootstrap-directory-lifetime.md` | **new** — the decision, the evidence, the alternatives rejected, the remaining same-class risk |
| `docs/working/nexus-terminal-iteration-136-working.md` | **new** — working doc: task, evidence, hypotheses and their outcomes, code map, decisions, verification journal |
| `docs/iteration_reports/nexus-terminal-iteration-136-report.md` | **new** — this report |
| `CHANGELOG.md` | new `# Iteration 136 — …` entry at the top, in the existing style |
| `.llm/project.json` | `iteration` 133 → 136, `candidate_path` → `iteration-136-work`, source note for this input, iteration scope (done/deferred), two new `known_limitations` entries |
| `MANIFEST.sha256` | **regenerated** — the documented repository checksum manifest was stale (see §5.1 item 4). 733 entries, verified 733/733 |

Nothing else in the tree was modified (`git diff --stat` shows `bootstrap.rs` plus the docs above),
no build artefacts, caches, logs or secrets were added, and the client's own `data-136/`
evidence directory was left untouched (it is untracked; it is not committed).

## 5. Checks

Toolchain: this host has Homebrew `cargo`/`clippy` 1.99.0 on `PATH`, which resolves past
`rust-toolchain.toml`. Every gate below was therefore run with the pinned rustup toolchain first
(`export PATH="/Users/user/.rustup/toolchains/1.97.1-aarch64-apple-darwin/bin:$PATH"` → `cargo
1.97.1`, `clippy 0.1.97`), as `.llm/project.json` already prescribes.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | **PASS** (only `bootstrap.rs` needed formatting) |
| `bash scripts/cargo-nexus.sh check -p nexus-session --all-targets --all-features` | **PASS** |
| `bash scripts/cargo-nexus.sh clippy -p nexus-session --all-targets --all-features -- -D warnings` | **PASS** |
| `bash scripts/cargo-nexus.sh test -p nexus-session --all-features` | **PASS** — 60 passed, 0 failed |
| `bash scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | **PASS** (exit 0, `Finished dev profile … in 3m 52s`) |
| `bash scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** (exit 0) |
| `bash scripts/cargo-nexus.sh test --workspace --all-features` | **PASS** — 52 result blocks, 679 passed, 0 failed, exit 0 |
| reuse/purge tests with the validation removed (pre-fix behaviour) | **3 expected FAILURES** — proves the regression tests bite; restored afterwards |
| `python3 scripts/static-validate.py` | **FAIL (pre-existing)** — one error, `iteration-22 contract: shared mascot breathing clock lost marker 'current.face != next.face'` |
| `sha256sum -c MANIFEST.sha256` | **PASS** — `MANIFEST_CHECK_EXIT=0`, 733 `: OK` lines, 0 `FAILED`, and the entry count equals `git ls-files` minus the manifest itself |
| `python3 scripts/validate-iteration-78.py` | **PASS** |
| `python3 scripts/validate-iteration-31.py`, `-52.py`, `-104.py`, `-105.py`, `-106.py` | **FAIL (pre-existing)** — identical counts with the change stashed (`git stash push -- crates/nexus-session/src/bootstrap.rs`): 31 → exit 1, 52 → 7 FAIL, 104 → 1 FAIL, 105 → 1 FAIL, 106 → 1 FAIL |
| `scripts/check.sh` (`just qa`) | **did not complete** — it is `set -euo pipefail` and stops at the pre-existing `static-validate.py` error on line 6, so iterations 58+ never run. Same state iteration 135 recorded. |
| live GUI / packaged `.app` run | **not run** — no interactive desktop session is available in this environment; §6 is the manual acceptance step |

### 5.1 Pre-existing failures (not caused by this iteration)

1. `scripts/static-validate.py` — the iteration-22 mascot marker `current.face != next.face`, which
   `crates/nexus-ui/src/workspace.rs` deliberately no longer contains. Already recorded as
   pre-existing in `docs/working/nexus-terminal-iteration-135-working.md` §9; unrelated to this
   change and failing on macOS before it.
2. `scripts/validate-iteration-31/52/104/105/106.py` — proven pre-existing by stashing the change
   and re-running with identical results. None of them reads `bootstrap.rs` except 104/105, whose
   `bootstrap.rs` assertions (the named wrapper tests and `ZSH_INTEGRATION`) still pass.
3. Under the *unpinned* Homebrew toolchain, clippy additionally reports four `assert_is_empty`
   lints in `terminal_surface.rs` / `session.rs`. These are a 1.99 lint that the pinned 1.97.1
   toolchain does not have; they disappear under the pinned toolchain and are not this iteration's.
4. `MANIFEST.sha256` was stale **before** this iteration and was repaired here (documentation
   describing something other than the tree is a defect in its own right). It was last regenerated
   in iteration 132, so it was missing the 13 files added by iterations 133-135
   (`crates/nexus-logging`, `crates/nexus-ui/src/diagnostics.rs`, four iteration reports, two working
   docs, `scripts/lib/*`, `scripts/package-windows.sh`) and carried stale hashes for the 47 files
   those iterations modified. Regenerating added the 16 missing entries (13 pre-existing + this
   iteration's ADR/report/working doc) and refreshed those 47 hashes; no entry was removed. The
   generation rule was confirmed empirically before rewriting anything: the manifest is exactly
   `LC_ALL=C sort` of `git ls-files` minus `MANIFEST.sha256` itself, with no files containing
   spaces in their names; regenerating reproduced that path list byte for byte.
   The three new docs were added to the git index (`git add`, **no commit**) because the manifest
   covers tracked files; `git restore --staged` undoes that if the client prefers.

### 5.2 Workspace test run

`bash scripts/cargo-nexus.sh test --workspace --all-features` → **PASS**: 52 result blocks,
**679 passed, 0 failed**, exit 0. The count grew from iteration 135's 662 by the crate's new tests.
Only `nexus-session` was modified, so the crate-level gates above are the ones that actually cover
the change; the workspace runs confirm nothing else regressed.

## 6. Manual acceptance step (the decisive experiment)

This is the experiment that converts the diagnosis in §2 from inference into observation. It can be
run on the target Mac at any time, without waiting three days:

1. Start Nexus Terminal and confirm a normal local tab reaches a verified prompt (`Ready`, not
   "Warming up terminal").
2. With the application still running, delete the shared bootstrap directory:
   `rm -rf "$TMPDIR"/nexus-zdotdir-* "$TMPDIR"/nexus-bashrc-*`
   (This is exactly what a purge leaves behind.)
3. Open a new local tab.
4. **Expected after this fix:** the tab reaches a verified prompt within the remaining warm-up
   budget, and the log contains
   `shared shell integration bootstrap directory is no longer usable; rebuilding it so new terminals
   can still load the shell integration` with the purged `path=…`.
5. **To see the old behaviour**, check out the parent commit and repeat: the tab settles into
   "Warming up terminal" and stays there until the application is restarted.

Step 5 is the falsification test for the whole report: if the old build *does* recover on its own
after step 2, the diagnosis is wrong and §2 must be revisited with a fresh capture.

## 7. Build, run and test commands

```
# build
bash scripts/cargo-nexus.sh check --workspace --all-targets --all-features
bash scripts/cargo-nexus.sh build -p nexus-app --release

# run
just run          # development run with stderr tracing
just dev          # macOS dev script

# the gates that cover this change
cargo fmt --all -- --check
bash scripts/cargo-nexus.sh check   -p nexus-session --all-targets --all-features
bash scripts/cargo-nexus.sh clippy  -p nexus-session --all-targets --all-features -- -D warnings
bash scripts/cargo-nexus.sh test    -p nexus-session --all-features

# whole-workspace gates
bash scripts/cargo-nexus.sh check  --workspace --all-targets --all-features
bash scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
bash scripts/cargo-nexus.sh test   --workspace --all-features

# repository integrity (documented manifest convention)
sha256sum -c MANIFEST.sha256
```

On this host put the pinned toolchain first (`export
PATH="$HOME/.rustup/toolchains/1.97.1-aarch64-apple-darwin/bin:$PATH"`), otherwise the Homebrew
cargo/clippy 1.99.0 resolves past `rust-toolchain.toml` and reports lints the project does not have.

## 8. Not done, and limitations

1. **The removing agent is not directly proven** (see §2 and §6). The capture predates the `WARN`
   that now names the directory, so the diagnosis rests on the code path plus the match between the
   three-day macOS policy, the 3.249-day uptime and the "works → breaks permanently" signature,
   with the alternatives (backpressure, rc-file hang, resource exhaustion, UI stall, wrong shell)
   individually excluded by the client's own data. §6 settles it.
2. **No live verification.** The fix is covered by unit tests and by code inspection, but a real
   "open a new tab after a purge" run on the packaged application was not possible here.
3. **A tab that is already wedged when the purge happens is not repaired in place** — its shell was
   launched against the dead path long ago. Reopening the tab recovers it, and that now works.
   In-place recovery was left out deliberately (§3.1).
4. **The same class of defect exists in `nexus-ssh`** and was *not* changed:
   `ConnectionBroker::socket_directory` and `AskpassBroker::_directory` are `TempDir`s held for
   long-lived owners and would break new ControlMaster connections after a purge in the same way.
   It was not observed in this capture (every tab in both snapshots has `remote: false`), so it was
   recorded in ADR 0027 and in `.llm/project.json` as follow-up work instead of widening this fix.
5. **The diagnostics snapshot still does not expose the bootstrap-directory state.** Adding a
   `shell_integration` section to `nexus-terminal.diagnostics/1` would let the client's own workflow
   prove such a failure without reading logs, but it changes a versioned format and its tests, so it
   was left out of an otherwise narrowly scoped fix.
6. **`just qa` remains red on the pre-existing iteration-22 mascot marker** (§5.1), so it cannot be
   used as an acceptance gate until that contract is brought back in line with
   `crates/nexus-ui/src/workspace.rs`.

## 9. What matters for the next iteration

* Run the §6 experiment on the target Mac. It either confirms the fix or disproves the diagnosis —
  in the latter case, capture again with the new `WARN` in place; the log will now say whether the
  bootstrap directory was the thing that went missing.
* Give `nexus-ssh` the same lease treatment for its socket directories (same class, same signature).
* Consider surfacing the shell-integration bootstrap/directory state in the diagnostics snapshot so
  this kind of failure is provable without log reading.
* If the hang reappears *with* a healthy bootstrap directory in the log, the next suspect is the
  shell's own startup (user rc files) rather than the transport, and a capture should include the
  shell's first bytes.
