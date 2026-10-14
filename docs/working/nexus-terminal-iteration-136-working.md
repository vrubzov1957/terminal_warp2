# Nexus Terminal — working doc for iteration 136 (working, not a report)

Doc status: **root cause found and reproduced by code inspection; fix implemented; gates pending.**
Update after every finished step so this survives context compression.

---

## 1. Task (input, verbatim in meaning)

The client reports: after long uptime (about a day) new terminal sessions stop connecting and hang
forever in "Warming up terminal"; only restarting Nexus Terminal recovers. The client previously
asked the developers for diagnostics; the diagnostics system (iteration 133) now exists. The client
supplied two captured diagnostics snapshots and the application log from the moment of the hang.

Inputs supplied:

| Input | Path | Role |
|---|---|---|
| Diagnostics snapshot #1 (18:38 local) | `data-136/nexus-diagnostics-1791992364910.json` | primary evidence |
| Diagnostics snapshot #2 (18:40 local) | `data-136/nexus-diagnostics-1791992445770.json` | primary evidence |
| Application log (tail, 4.7 MB) | `data-136/nexus.log` (01:40:17Z → 15:40:54Z UTC) | primary evidence |
| Warp reference sources | `/Users/user/Dev/warp` | reference only |

Acceptance criteria derived from the report:

| # | Criterion | How it is checked |
|---|---|---|
| 1 | The "Warming up terminal" hang has a named, evidence-backed cause, not a guess | §3 hypotheses table, each with the code line and log/snapshot fact that decides it |
| 2 | New terminal sessions keep working after multi-day uptime; no restart needed | fix in `nexus-session/src/bootstrap.rs` + regression tests |
| 3 | The failure mode is removed at the cause, not masked in the UI | the state machine is untouched; only the resource lifetime is repaired |
| 4 | A regression test fails before the fix and passes after | `cargo test -p nexus-session` (new tests listed in §6) |
| 5 | Native gates stay green | §7 verification journal |
| 6 | The next occurrence is directly diagnosable from the log | new `WARN` on rebuild names the directory and the missing files |

---

## 2. What the evidence actually says

### 2.1 Snapshots

Both snapshots are the same process (`pid 64337`, `version 0.3.0`, macOS aarch64) and the same
6-tab workspace. The relevant fact is one tab:

```
index 2, active, title "yt_subs_api18", cwd yt_api, remote false
  bootstrap_phase: "Warming up terminal"      <-- the reported hang
  session_status:  "ready"
  session_attached: true
  terminal_revision: 5     (snapshot #1)  /  4  (snapshot #2)   <-- almost no PTY output
  blocks_total:      87    (snapshot #1)  /  0  (snapshot #2)
```

All six channel gauges on that tab are `depth 0 / saturation 0`. So **nothing is queued and
nothing is backing up**: the PTY reader is not blocked, the projection is not blocked, the UI is
not blocked. A backpressure story is ruled out by the client's own data.

`application.process_uptime_ms = 280_735_984` → **3.249 days** of uptime. This number matters
(§3 H1).

### 2.2 Log

The log covers 01:40:17Z → 15:40:54Z. Only five sessions appear; four are old and healthy
(`ceb86874`, `c62d7ef3`, `9b60a174` and the archived tab). Exactly two `terminal bootstrap
requested` events exist — the client's two reproduction attempts:

| Attempt | Session | Spawned | Outcome |
|---|---|---|---|
| 1 | `0b843f5c-214e-4cb6-9af8-3bc38b3546de` | 15:38:27.377Z | `WaitingForPrompt → ClassicFallbackReady` at 15:38:32.445Z (dwell 5069 ms) |
| 2 | `327d5e21-179d-417d-a942-ceca282f3d0a` | 15:40:30.002Z | `WaitingForPrompt → ClassicFallbackReady` at 15:40:35.021Z (dwell 5019 ms) |

Both attempts behave identically. The last lines of the log are:

```
15:40:35.020Z INFO nexus::bootstrap: terminal bootstrap phase changed
  session_id=327d5e21-… previous=WaitingForPrompt next=ClassicFallbackReady
  previous_phase_dwell_ms=5019 total_elapsed_ms=5019 status=Ready
  interaction_mode=ClassicTerminalFallback attached=true first_snapshot=true blocks=0
15:40:37.017Z WARN nexus::bootstrap: terminal session has not finished starting;
  the shell may be slow or stuck … phase=ClassicFallbackReady … blocks=0 pane_kind=LocalShell
```

Three facts to keep:

1. **Spawn itself is healthy.** `opened PTY elapsed_ms=1`, `spawned terminal session
   process_id=Some(82810) spawn_ms=11`, `session runtime workers ready elapsed_ms=13`,
   `received first terminal snapshot elapsed_ms=17`. There is no spawn failure and no error line
   anywhere in the log (`grep -c ERROR nexus.log` → 0).
2. **The new shell never talks.** Session `327d5e21` logs *no*
   `authoritative terminal performance sample` line at all, while `ceb86874` logs one every ~5 s
   right up to the end of the file. That sampler is emitted from the PTY-reader path
   (`crates/nexus-session/src/session.rs:266` via `TerminalPerformanceMetrics::record_read` /
   `report_if_due`). No sample ⇒ **no PTY reads ⇒ the child produced no bytes**, and
   `blocks=0` ⇒ no OSC 633 markers ever arrived.
3. **The timeout is a plain 5 s budget.** `prepared shell integration warm-up policy
   shell=/bin/zsh managed_wrapper=true configured_timeout_ms=1500 effective_timeout_ms=5000`
   (`crates/nexus-session/src/profile.rs:178`). Falling out of the budget means the shell
   integration handshake never completed — not that the shell was "slow".

### 2.3 Where "Warming up terminal" comes from

`crates/nexus-ui/src/pane.rs:4321-4350` — `SessionBootstrapPhase::ClassicFallbackReady.label()`
is literally `"Warming up terminal"`. `bootstrap_phase_for_snapshot` maps
`status == Ready && interaction_mode == ClassicTerminalFallback → ClassicFallbackReady`
(`pane.rs:27089`). `InteractionMode::ClassicTerminalFallback` is what
`ProjectionEngine::integration_timeout()` selects when `started_at.elapsed() >= integration_timeout`
(`crates/nexus-session/src/session.rs:1660`). So the reported hang is:

**shell integration handshake never verified → 5 s budget expires → classic fallback → the phase
label the user sees ("Warming up terminal")**, and because nothing re-runs the handshake, the pane
stays there until the tab is reopened or the app restarts. This matches iteration 133's finding
(`docs/iteration_reports/nexus-terminal-iteration-133-report.md:604`) that "Warming up terminal"
== `ClassicFallbackReady`.

Iteration 133 could not fix it because the hang had never been captured. This log captures it, and
it shows the decisive new fact: **the shell produces no output at all**, so the handshake cannot
even start.

---

## 3. Hypotheses, how each is decided, and the result

| # | Hypothesis | Decisive check | Result |
|---|---|---|---|
| H0 | Session/UI backpressure or a blocked worker | snapshot channel gauges (`depth`, `saturation_percent`) | **Rejected** — all 8 gauges on the stuck tab are 0 |
| H1 | The shell was spawned with a dead `ZDOTDIR`: the shared bootstrap temp directory (or its files) was deleted, so zsh loads neither the user's rc files nor the Nexus integration script | code path in `bootstrap.rs` + macOS temp-purge policy + uptime | **Accepted** (§3.1) |
| H2 | The shell hangs on the user's rc files (e.g. `.zshenv` blocks) | would also break the very first tab of the process | **Rejected** — the same code path spawned the four healthy tabs |
| H3 | Resource exhaustion (fd limit, thread limit) prevents a new session working | spawn is logged *successful*; there is no error line; existing sessions keep reading | **Rejected** as the cause of this failure |
| H4 | `PortablePty`/ConPTY misbehaviour | platform is macOS; the PTY opens in 1 ms and the reader thread exists | **Rejected** |
| H5 | GPUI/UI-thread stall | `render_average_ms ≈ 0.07`, `model_sync` ≈ 0.002, `recent_scene_rejects=[]` right through the hang | **Rejected** — the UI is idle, not stuck |
| H6 | The user's shell is not zsh / integration disabled by config | `shell=/bin/zsh managed_wrapper=true`, `NEXUS_SHELL_INTEGRATION=1` | **Rejected** |

### 3.1 H1 in detail (the accepted cause)

`crates/nexus-session/src/bootstrap.rs` builds a temporary `ZDOTDIR` containing a generated
`.zshenv` wrapper plus `nexus-integration.zsh`, and hands the shell
`ZDOTDIR=<tempdir>`. The wrapper restores the user's real `ZDOTDIR` **only for the duration of its
own sourcing** and then sources `nexus-integration.zsh`, which is what installs every OSC 633
`A`/`B`/`C` marker the pane needs.

Commit `1a17de4` ("instant session bootstrap", iteration 13) replaced the original *per-session*
directory with a **process-lifetime cache**:

```rust
static ZSH_BOOTSTRAP: OnceLock<Arc<TempDir>> = OnceLock::new();
```

`cached_bootstrap` returns that cached directory **without ever checking that it still exists**.
The same applies to both bash variants (`BASH_LOGIN_BOOTSTRAP`, `BASH_INTERACTIVE_BOOTSTRAP`).

The directory lives in `$TMPDIR` (`tempfile::Builder::…tempdir()`, no `tempdir_in`). On macOS the
`dirhelper` daemon, started by the `com.apple.periodic-daily` launch job, deletes files under the
per-user temporary directory that have not been accessed for **three days** — a long-standing,
documented system behaviour (see §5 references).

Consequences, and how they line up with the captured evidence:

* Every session spawned **after** the purge still receives `ZDOTDIR=<dead path>`. zsh then finds no
  `.zshenv`/`.zprofile`/`.zshrc`/`.zlogin` under `ZDOTDIR` at all — it does **not** fall back to
  `$HOME`, because `ZDOTDIR` is explicit. So the shell starts (pid exists, spawn logs succeed) but
  produces a bare, integration-free prompt: no OSC 633, hence `blocks=0` and no verified prompt.
* Wait: the wrapper file is what sets everything up — worth being precise. Two sub-cases exist and
  **the fix must cover both**: the whole `nexus-zdotdir-*` directory may be gone, or only the files
  inside it may be gone, in which case `ZDOTDIR` still resolves to an empty directory. Both end in
  "no user rc, no Nexus integration".
* Nothing ever rebuilds the cache, so the failure is permanent and process-wide: **exactly the
  reported "until I restart Nexus Terminal"**.
* Uptime in the snapshot is **3.249 days**, i.e. just past the documented three-day threshold, and
  the app had been left with six long-lived tabs — consistent with the directory not being accessed
  for the purge window.
* Existing tabs are unaffected because their shells started long ago; only *new* sessions are
  broken. That asymmetry is visible in the log: four old sessions healthy, both new ones stuck.

**Honest limitation.** The snapshot contains no record of the bootstrap directory path, and the log
line `managed_wrapper=true` cannot distinguish "cached directory is fine" from "cached directory is
gone" — both go through `cached_bootstrap`. So H1 is established by the code path plus an exact
match on the OS threshold, uptime, the failure asymmetry and the elimination of H0/H2-H6; it is not
yet confirmed by a direct "the directory was missing" line, because no such line is emitted today.
Criterion #6 in §1 adds that line, so the next occurrence proves it outright. The fix is correct
regardless of which agent removed the directory: no code may treat an OS-managed temporary path as
immortal.

---

## 4. Code map

| File | Role | Change |
|---|---|---|
| `crates/nexus-session/src/bootstrap.rs` | builds the shared `ZDOTDIR`/`BASH_ENV` bootstrap directory; **the bug lives here** | cache becomes validity-checked and self-healing |
| `crates/nexus-session/src/profile.rs` | turns the bootstrap into a `SessionCommand`; logs the 5 s warm-up policy | untouched (contract markers `MIN_MANAGED_INTEGRATION_WARMUP`, `Duration::from_secs(5)` preserved) |
| `crates/nexus-session/src/session.rs` | owns `_bootstrap_guard: Option<Arc<TempDir>>` for the session's lifetime; emits the 5 s performance sample | untouched |
| `crates/nexus-session/src/session.rs:1660` | `integration_timeout()` → classic fallback | untouched — this is the *symptom* reporter, not the cause |
| `crates/nexus-ui/src/pane.rs:4321-4350`, `:27089` | phase enum, labels, snapshot→phase mapping, watchdog | untouched (labels are pinned by `static-validate.py` iteration-24 and `validate-iteration-4x`) |
| `crates/nexus-ssh/src/runtime.rs`, `askpass.rs`, `openssh.rs` | separate temp directories for ControlMaster sockets / askpass; `private_tempdir` deliberately uses short `/tmp` paths | **not changed this iteration** — same *class* of risk, see §5 |

---

## 5. Decisions, risks, things that must not break

Decisions:

1. **Fix the lifetime, not the label.** Renaming "Warming up terminal" or adding an automatic
   retry/kill to the pane watchdog would mask the cause, and
   `scripts/validate-iteration-25.py` explicitly forbids reintroducing an automatic timed terminal
   handoff (`SHORT_COMMAND_CAPTURE_GRACE` / `LOCAL_BOOTSTRAP_FALLBACK_GRACE`). The reported hang
   disappears once the directory survives.
2. **Keep the sharing optimisation, make it conditional.** The iteration-13 change was made to
   avoid rewriting identical files for every tab. That intent is worth keeping; it just has to be
   verified per spawn. `metadata()` on two small files is negligible next to a full shell spawn.
3. **Rebuild, do not refuse.** When the cache is unusable, create a fresh directory and switch the
   cache to it (the project's lifecycle rule: free the old, switch to the new). Sessions that still
   hold the old `Arc<TempDir>` are unaffected.
4. **Cover both purge shapes.** Validity requires the directory to exist *and* every wrapper file
   it promises to the shell to exist and be non-empty. A purge that leaves an empty directory is
   caught just like one that removes the directory.
5. **Do not touch the parity of existing validators.** `scripts/validate-iteration-78.py` forbids
   the `'r#"if [[ -r'` literal and one specific `.map(PathBuf::from)\n        .unwrap_or_else(…)`
   spelling in `bootstrap.rs`; `validate-iteration-104.py` / `-105.py` require the named wrapper
   tests and `ZSH_INTEGRATION`; `static-validate.py` (iteration-24/25) requires the phase label and
   the warm-up policy markers. All are preserved.

Risks / must-not-break:

* zsh and bash both go through `cached_bootstrap`; both caches must behave identically.
* `prepare()` must stay a pure "compute a command" function — no shell process is started and no
  behaviour change for `ShellIntegrationMode::Disabled` or a non-empty `args` (SSH re-entry) path.
* The temporary directory still must be removed when the process exits (`TempDir` drop semantics
  must not be lost by the caching layer).
* Tests must not fight over the process-global cache: the new tests drive
  `cached_bootstrap` with a **local** cache cell, so they cannot disturb the existing
  `immutable_zsh_bootstrap_is_reused_between_sessions` contract test.

Open, not fixed (recorded for the next iteration):

* `nexus-ssh` `ConnectionBroker::socket_directory` / `AskpassBroker::_directory` are the same class
  of resource: a `TempDir` held for a long-lived owner. A purge there would break *new* SSH
  ControlMaster connections in the same way. Not observed in this capture (every tab in both
  snapshots has `remote: false`) and not fixed, to keep this iteration's change auditable.

---

## 6. Plan and status

| # | Step | Status |
|---|---|---|
| 0 | Recon: snapshots + log + code path + prior iterations | ✅ done (§2, §3) |
| 1 | This working doc | ✅ done |
| 2 | `cached_bootstrap`: validate the cached directory, rebuild and swap when unusable | ✅ done |
| 3 | Extract `initialize_zsh` / `initialize_bash` so the cache can be tested directly | ✅ done |
| 4 | Warn on rebuild with the path, so the next capture proves H1 directly | ✅ done |
| 5 | Regression tests: missing directory, missing file, intact reuse (local cache cell) | ✅ done |
| 6 | `CHANGELOG.md`, ADR 0027, `.llm/project.json` iteration 136 + scope | ✅ done |
| 6b | `MANIFEST.sha256` regenerated (was stale since iteration 132) and verified with `sha256sum -c` | ✅ done |
| 7 | Gates: fmt-check, check/clippy/test for the affected crate, workspace check/clippy, static validators | ✅ done (§7) |
| 8 | Report `docs/iteration_reports/nexus-terminal-iteration-136-report.md` | ✅ done |

Outcome: report status is **PARTIAL**. Everything asked for is implemented and verified by tests;
the only open item is the last link of the diagnosis — *which* agent removed the directory — because
the capture predates the `WARN` that now names it. Report §6 gives the one experiment that settles
it on the target machine.

---

## 7. Verification journal

Toolchain note: this host has Homebrew `cargo`/`clippy` 1.99.0 on `PATH`, which resolves past
`rust-toolchain.toml`. All gates below were run with the pinned rustup toolchain first:
`export PATH="/Users/user/.rustup/toolchains/1.97.1-aarch64-apple-darwin/bin:$PATH"`
(`cargo 1.97.1`, `clippy 0.1.97`). Under 1.99.0 clippy reported four extra lints
(`assert_is_empty` in `terminal_surface.rs`/`session.rs`) plus one genuine one in the new code;
the extra lints are a toolchain artifact and disappear under the pinned toolchain.

| Command | Result |
|---|---|
| `grep -c ERROR data-136/nexus.log` | **0** — no application error accompanies either stuck session |
| `grep 'authoritative terminal performance sample'` (session `327d5e21`) | **absent** — the new PTY produced no reads |
| `cargo fmt --all -- --check` | **PASS** (only `bootstrap.rs` was reformatted; no other file drifted) |
| `bash scripts/cargo-nexus.sh check -p nexus-session --all-targets --all-features` | **PASS** (exit 0) |
| `bash scripts/cargo-nexus.sh clippy -p nexus-session --all-targets --all-features -- -D warnings` | **PASS** (exit 0) |
| `bash scripts/cargo-nexus.sh test -p nexus-session --all-features` | **PASS** — 60 passed, 0 failed (6 new bootstrap tests included) |
| new reuse/purge tests with the validation temporarily removed (simulating the pre-fix code) | **FAILED as intended** — `purged_…`, `wiped_…`, `bash_bootstrap_is_validated_…` all failed; restored afterwards |
| `python3 scripts/static-validate.py` | **FAIL (pre-existing)** — one error, `iteration-22 contract: shared mascot breathing clock lost marker 'current.face != next.face'`; unrelated to this change (see below) |
| `python3 scripts/validate-iteration-78.py` | **PASS** (exit 0) |
| `python3 scripts/validate-iteration-31.py`, `-52.py`, `-104.py`, `-105.py`, `-106.py` | **FAIL — pre-existing**, identical failure counts with this change stashed (`git stash push -- crates/nexus-session/src/bootstrap.rs`): 31 → exit 1, 52 → 7 FAIL, 104 → 1 FAIL, 105 → 1 FAIL, 106 → 1 FAIL |
| `scripts/check.sh` (`just qa`) | **not run to completion** — it is `set -euo pipefail` and stops on the pre-existing `static-validate.py` error at line 6, so iterations 58+ never execute. This is the state iteration 135 already recorded. |
| `bash scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | **PASS** (exit 0, `Finished dev profile … in 3m 52s`) |
| `bash scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** (exit 0) |
| `bash scripts/cargo-nexus.sh test --workspace --all-features` | **PASS** — 52 result blocks, 679 passed, 0 failed, exit 0 |
| `sha256sum -c MANIFEST.sha256` (after regeneration) | **PASS** — exit 0, 733 `: OK`, 0 `FAILED`; entries == `git ls-files` minus the manifest. It was stale before this iteration (last regenerated in it132): 13 missing files from it133-135 and 47 stale hashes. |

### Pre-existing failures (not caused by this iteration)

1. `scripts/static-validate.py` — the iteration-22 mascot marker `current.face != next.face`, which
   `crates/nexus-ui/src/workspace.rs` no longer contains by design. Already recorded as pre-existing
   in `docs/working/nexus-terminal-iteration-135-working.md` §9. Fails on macOS too.
2. `scripts/validate-iteration-31/52/104/105/106.py` — verified pre-existing by stashing the change
   and re-running; identical results. None of them reads `bootstrap.rs` except 104/105, whose
   `bootstrap.rs` assertions (the named wrapper tests and `ZSH_INTEGRATION`) still pass.

---

## 8. References

* `crates/nexus-session/src/bootstrap.rs` — `cached_bootstrap`, `prepare_zsh`, `prepare_bash`.
* `crates/nexus-session/src/profile.rs:178` — the warm-up policy log line.
* `crates/nexus-session/src/session.rs:1660` — `integration_timeout()` → `ClassicTerminalFallback`.
* `crates/nexus-ui/src/pane.rs:4321-4350`, `:27089`, `:6118` — phase enum, label, mapping, watchdog.
* `git show 1a17de4` — the commit that introduced the process-lifetime cache.
* macOS temporary-directory purge (three days without access, `dirhelper` /
  `com.apple.periodic-daily`):
  * <https://developer.apple.com/forums/thread/71382>
  * <https://magnusviri.com/what-is-var-folders>
  * <https://til.codeinthehole.com/posts/how-temp-files-are-removed-on-macos/>
* `docs/iteration_reports/nexus-terminal-iteration-133-report.md` — established that
  "Warming up terminal" == `ClassicFallbackReady` and that the root cause was still unknown.
