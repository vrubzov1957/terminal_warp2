# Nexus Terminal — Iteration 72 report

## Status

**PARTIAL**

Source implementation of the approved Cactus/Needle command-tip specification is complete in the iteration-72 candidate, including the native FFI boundary, model/runtime acquisition path, external command-recipe catalog, async/debounced inference state machine, UI tip, Tab acceptance, logging, packaging hooks, validation tooling and documentation.

Promotion remains blocked because the packaging host is Linux and has no Rust toolchain (`cargo`, `rustc`, `rustfmt`, `clippy-driver`) or `zsh`; therefore native compile/Clippy/tests and the macOS GPUI/Cactus runtime cannot be proven here. The external Cactus runtime/model are intentionally staged by the pinned setup workflow rather than committed as generated binaries to the source archive.

## Source basis

- Primary direct predecessor: `nexus-terminal-iteration-71-result.zip`
  - SHA-256: `9864c0f7006635eea45e3e32998139e8689fd9f97d1ae2f139cb3393e8f3a07b`
- Authoritative iteration specification: `nexus-terminal-cactus-needle-command-tip-tz.md`
  - SHA-256: `de1e95f907d1f31edc64d28b255b2135a9a9f7fb5c72aa384110bdc8e2bec77b`
- External integration contract reviewed against current official Cactus Engine FFI documentation and the official `Cactus-Compute/needle` model bundle.

No changes were promoted to `/workspace/projects/nexus-terminal/current` because native verification is not available on this host.

## Work done

### 1. Separate local-intent architecture

Added two new crates so the feature does not leak model/runtime concerns into the terminal renderer:

- `nexus-cactus-runtime` — the only audited native/unsafe C FFI boundary.
- `nexus-local-intent` — safe Rust orchestration for eligibility, recipe retrieval, typed validation, command rendering, worker/circuit breaker and Cactus backend adaptation.

The PTY, terminal projection, semantic block model, virtual timeline and direct renderer are not model-aware.

### 2. Cactus Engine / Needle runtime integration

Implemented dynamic Cactus Engine loading on Unix/macOS/Linux and Windows with a narrow FFI surface:

- `cactus_init`
- `cactus_complete`
- `cactus_reset`
- `cactus_stop`
- `cactus_destroy`
- `cactus_get_last_error`
- `cactus_log_set_level`
- `cactus_log_set_callback`
- `cactus_telemetry_shutdown`

The runtime:

- is loaded lazily on the first eligible request;
- has one model instance per Nexus process, not per pane/tab/window;
- runs only on a dedicated `nexus-cactus-needle` worker thread;
- never runs inference on the GPUI/input/render thread;
- uses a bounded 64 KiB response buffer;
- resets model/session state between unrelated command-tip requests;
- sends `auto_handoff=false` for every completion and rejects any result that reports `cloud_handoff=true`;
- bridges native Cactus INFO/WARN/ERROR messages into Nexus tracing.

Cactus Engine documentation currently describes anonymous telemetry as opt-out. Nexus does not configure Cactus cloud authentication, invokes `cactus_telemetry_shutdown` before model initialization, disables cloud handoff per request, and rejects cloud results. Because the packaging host cannot run the pinned native runtime, target acceptance must still verify actual network behavior with instrumentation before this can be claimed as zero-egress at runtime.

### 3. Detailed console diagnostics

Added two tracing targets:

- `nexus::cactus`
- `nexus::intent_tip`

Default Nexus logging now includes their INFO lifecycle events. Debug logging records the complete operational path without logging raw user queries by default:

- runtime/model discovery paths;
- library load and model initialization;
- Cactus native messages;
- request byte sizes and bounded candidate tool IDs;
- inference start/end;
- confidence and function-call count;
- model TTFT/total-time, prefill/decode TPS and RAM metrics when supplied by Cactus;
- stale result drops;
- argument/render rejection;
- tip presentation and acceptance;
- slow/error circuit breaker transitions.

### 4. External first-party command recipe catalog

Added `assets/intent/command-recipes.toml` instead of hardcoding shell recipes in Rust.

The catalog contains **25 curated actions**, each with macOS, Linux and Windows rendering paths. Current categories include:

- TCP listeners / process-on-port / close-port;
- HTTP headers and downloads;
- DNS and ping;
- process inspection and stop-PID;
- file search and text search;
- directory size inspection;
- ZIP create/extract;
- ffmpeg video conversion and audio extraction;
- ImageMagick conversion and resize;
- Git status/diff/log;
- Docker list/logs;
- Python venv;
- JSON formatting.

The first catalog intentionally excludes privilege escalation and destructive system actions.

### 5. Typed model boundary

Needle does **not** generate authoritative shell strings.

The pipeline is:

`natural-language draft → bounded recipe retrieval → Needle function call → typed argument validation → platform/shell renderer → non-executing command tip`

Needle sees only:

- the current natural-language query;
- at most eight OpenAI-style first-party tool schemas.

It does not receive terminal history, block output, filesystem contents, secrets, command templates or SSH data.

Target platform, shell, Git state and dependency availability remain Nexus-side typed context.

### 6. Safe argument validation and rendering

Implemented typed argument kinds and bounds for ports, PIDs, paths, URLs, hostnames, dimensions, enums, container names, Git refs, globs and regex literals.

The renderer owns POSIX/PowerShell quoting and rejects unresolved placeholders, control-line breaks and oversized commands. Optional safe output names are derived locally for selected media recipes.

### 7. Cheap eligibility and dependency filtering

The hot input path only performs bounded checks. Cactus is suppressed for:

- disabled provider;
- Private mode;
- remote/SSH sessions in this first release;
- non-NativePrompt input;
- selections, IME/paste/password-like input;
- modal/overlay ownership;
- multiline/oversized drafts;
- an already-available iteration-71 inline ghost;
- already recognized shell commands;
- strongly shell-like input.

Dependency checks reuse the existing completion/shell/PATH caches. There is no synchronous PATH/filesystem scan on every keystroke.

A lexical RU/EN retriever then reduces the catalog to at most 8 tools before inference.

### 8. Async/debounce/cancellation behavior

Implemented:

- 180 ms configurable debounce;
- physical cancellation of superseded debounce timers;
- generation IDs and stale-result rejection;
- a process-wide single worker;
- queued request collapse to the latest request;
- at most one native inference in flight;
- 250 ms default UI display deadline;
- 3 slow/error events → 60-second circuit breaker;
- graceful degradation to the existing Nexus ergonomics path when Cactus/model is unavailable.

An already-running native FFI call is not force-killed because the current safe contract does not guarantee cooperative cancellation; its result simply becomes stale and cannot surface in UI.

### 9. Composer UX

Added a compact one-line command tip as an **absolute overlay above the native composer**.

It does not add timeline height and therefore does not participate in `ListState` geometry or block virtualization.

Key contract:

- `Tab` with a current valid Cactus tip replaces the entire draft and moves back through the normal editor update path;
- `Tab` never submits the suggested command;
- `Tab` without a Cactus tip keeps the existing completion behavior;
- Right Arrow remains exclusively the iteration-71 inline ghost acceptance path;
- ordinary `Enter` remains command submission;
- any input mutation immediately hides the previous tip.

### 10. Existing Next Command preserved

Iteration 71 remains a separate local statistical/history predictor. Cactus does not replace or call it.

Priority is deliberately:

1. existing inline/contextual ghost;
2. normal completion/overlay ownership;
3. Cactus natural-language command tip.

### 11. Runtime/model acquisition and pinning

Added `third_party/cactus/LOCK.toml` with exact revisions/hashes.

Pinned Cactus Engine:

- version: `2.0.1`
- Git revision: `7e7eada40c387736dec138db003ab38f028f3a15`

Pinned Needle CQ4:

- repository: `Cactus-Compute/needle`
- revision: `5f89b43`
- bundle: `needle-cq4.zip`
- SHA-256: `a3423af7d7bd2a35e08ba1f262c4796f4e97963da0a3fbe124d3a8eaae9e4098`

The official CQ4 bundle is approximately 16 MB and is the small production model used by the setup path, rather than the much larger BF16/training artifacts.

Added:

```bash
NEXUS_ACCEPT_CACTUS_LICENSE=1 ./scripts/setup-cactus-needle.sh
```

The script:

1. requires explicit acknowledgement of the vendored Cactus license text;
2. downloads the exact Needle CQ4 bundle;
3. verifies its SHA-256;
4. atomically stages the model under `assets/models/needle-cq4`;
5. checks out the exact Cactus commit;
6. verifies the Git revision;
7. runs upstream `cactus build --python` to build the native shared FFI library;
8. stages the resulting dylib/so under `assets/cactus/<platform>/<arch>`.

Users are not expected to install Python/Cactus/model manually for a packaged release: release packaging is designed to stage the pinned artifacts once and bundle them into Nexus. The source candidate deliberately excludes generated model/native binaries.

### 12. macOS packaging

`package-macos.sh` now copies staged:

- Needle CQ4 model bundle;
- Cactus native runtime;
- Cactus license;
- Needle license.

If the optional artifacts were not staged, packaging emits an explicit warning and the terminal remains usable with local command tips unavailable.

### 13. Platform handling

- **macOS:** runtime loader, setup/build path, model discovery, recipe renderers and packaging are implemented.
- **Linux:** runtime loader, setup/build path and recipe renderers are implemented.
- **Windows:** runtime loader and all 25 PowerShell renderers are present, but automatic Cactus setup remains intentionally feature-gated until the current upstream native Windows desktop runtime is proven in Nexus CI. Existing terminal behavior is unaffected.

### 14. Fine-tune/eval groundwork

The product path uses base Needle and does not require fine-tuning.

Added `scripts/export-needle-reference-dataset.py`, which exports the curated RU/EN recipe examples into JSONL-compatible seed/evaluation rows. Current catalog produces **50 seed rows**. They are explicitly marked `seed_only` and are not mislabeled as a complete training corpus.

Automatic background training on shell history was not introduced. History commands do not provide the required natural-language-query → typed-tool-call supervision.

### 15. Settings/configuration

Added `[ergonomics.autosuggestions.intent_tip]` with bounded defaults:

- enabled: true;
- provider: `cactus-needle`;
- debounce: 180 ms;
- max input: 512 bytes;
- max rendered tip: 1024 bytes;
- max tools: 8;
- confidence: 0.72;
- process-control confidence: 0.80;
- display deadline: 250 ms;
- circuit breaker: 3 failures / 60 seconds.

Settings UI adds a single user-facing `Local command tips` toggle. Tuning knobs stay configuration/debug level.

## Performance/architecture decisions

The feature was deliberately kept outside the terminal/render hot path.

Untouched critical contracts include:

- iteration-59 `TIMELINE_OUTPUT_CHUNK_LINES = 24`;
- iteration-59 viewport cache limit = 256;
- GPUI `ListState` remains the timeline scroll authority;
- direct output renderer remains display-first;
- no full transcript construction for normal huge-output rendering;
- iteration-69 ordered snapshot merge/no-op repaint coalescing remains intact;
- no Cactus timers/polling when the user is not editing an eligible draft;
- no model inference while a Rich/progress application merely updates terminal output.

Cactus does not receive a dedicated Metal selection in this iteration because the currently documented C FFI does not expose the CLI backend selector. The implementation uses the supported runtime default rather than binding an undocumented symbol. Target profiling must decide whether a later backend-control extension is warranted.

## Modified/new files

### New

- `assets/cactus/README.md`
- `assets/intent/command-recipes.toml`
- `assets/models/README.md`
- `crates/nexus-cactus-runtime/Cargo.toml`
- `crates/nexus-cactus-runtime/src/lib.rs`
- `crates/nexus-local-intent/Cargo.toml`
- `crates/nexus-local-intent/src/backend.rs`
- `crates/nexus-local-intent/src/catalog.rs`
- `crates/nexus-local-intent/src/eligibility.rs`
- `crates/nexus-local-intent/src/lib.rs`
- `crates/nexus-local-intent/src/render.rs`
- `crates/nexus-local-intent/src/retrieve.rs`
- `crates/nexus-local-intent/src/validate.rs`
- `crates/nexus-local-intent/src/worker.rs`
- `docs/ITERATION_72_CACTUS_NEEDLE_COMMAND_TIPS_2026-08-08.md`
- `docs/NEXUS_CACTUS_NEEDLE_COMMAND_TIP_TZ.md`
- `scripts/export-needle-reference-dataset.py`
- `scripts/setup-cactus-needle.sh`
- `scripts/validate-iteration-72.py`
- `third_party/cactus/LICENSE-CACTUS`
- `third_party/cactus/LOCK.toml`
- `third_party/cactus/README.md`
- `third_party/needle/LICENSE-NEEDLE`

### Modified

- `.gitignore`
- `.llm/decisions.md`
- `.llm/project.json`
- `BUILD_AND_VALIDATION_NOTE.md`
- `CHANGELOG.md`
- `Cargo.lock`
- `Cargo.toml`
- `Justfile`
- `MANIFEST.sha256`
- `Makefile`
- `config/nexus.example.toml`
- `crates/nexus-app/src/main.rs`
- `crates/nexus-domain/src/config.rs`
- `crates/nexus-ergonomics/src/lib.rs`
- `crates/nexus-ui/Cargo.toml`
- `crates/nexus-ui/src/pane.rs`
- `crates/nexus-ui/src/services.rs`
- `crates/nexus-ui/src/workspace.rs`
- `scripts/check.sh`
- `scripts/package-macos.sh`
- `scripts/validate-iteration-71.py` (historical metadata check made future-safe; behavioral contracts unchanged)

No source files were deleted.

## Checks

| Command / check | Result | Notes |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | 446 repository files; workspace manifest fingerprint `0b1af90636bb` |
| validators 58–70 | **passed** | all historical performance/UX/architecture contracts retained |
| `python3 scripts/validate-iteration-71.py` | **passed 13/13** | historical metadata assertion made future-safe, behavior unchanged |
| `python3 scripts/validate-iteration-72.py` | **passed 12/12** | Cactus/Needle integration contracts |
| `python3 -m py_compile scripts/*.py` | **passed** | generated Python cache removed afterward |
| `bash -n scripts/setup-cactus-needle.sh` | **passed** | setup syntax |
| `bash -n scripts/package-macos.sh` | **passed** | packaging syntax |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | **passed** | historical shell integration syntax |
| `python3 scripts/export-needle-reference-dataset.py --out /tmp/nexus72-needle-reference.jsonl` | **passed** | 50 curated seed rows |
| `sha256sum -c MANIFEST.sha256` | **passed** | 445/445 payload entries before final ZIP packaging |
| `./scripts/check.sh` | **failed at native stage** | all dependency-free validators pass, then line 20: `cargo: command not found`; exit 127 |
| `cargo fmt --all -- --check` | **not run** | `cargo`/`rustfmt` absent on packaging host |
| `cargo check --workspace --all-targets --all-features` | **not run** | `cargo`/`rustc` absent |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **not run** | `cargo`/`clippy-driver` absent |
| `cargo test --workspace --all-features` | **not run** | Rust toolchain absent |
| `cargo build -p nexus-app --release` | **not run** | Rust toolchain absent |
| target macOS GPUI run | **not run** | packaging host is Linux |
| real Cactus/Needle FFI inference | **not run** | native Cactus/model artifacts are not staged on packaging host |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | **not run** | `zsh` absent |

The packaging host identifies as Linux x86_64 and has no `cargo`, `rustc`, `rustfmt`, `clippy-driver` or `zsh` in PATH.

## Exact target-Mac setup/build/run commands

From the project root:

```bash
# 1. Review the Cactus license shipped in the repository.
cat third_party/cactus/LICENSE-CACTUS

# 2. Fetch the pinned ~16 MB Needle CQ4 bundle, verify its hash,
#    build the pinned Cactus native runtime and stage both under assets/.
NEXUS_ACCEPT_CACTUS_LICENSE=1 ./scripts/setup-cactus-needle.sh

# 3. Native quality gates.
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release

# 4. Run with complete Cactus/intent diagnostics.
RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' cargo run -p nexus-app
```

Alternative manual runtime/model locations:

```bash
NEXUS_CACTUS_LIBRARY=/absolute/path/to/libcactus_engine.dylib \
NEXUS_NEEDLE_MODEL=/absolute/path/to/needle-cq4 \
RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' \
  cargo run -p nexus-app
```

## Manual UX acceptance matrix

1. Type `закрой порт 8080`, stop typing and verify exactly one inference after the debounce.
2. Verify the compact tip appears above the composer without moving the timeline.
3. Press `Tab`: the tip must replace the draft with a validated command and **must not execute it**.
4. Press ordinary `Enter` afterward to submit normally.
5. Change one character while a tip is visible: the tip must disappear immediately; an old result must never reappear.
6. Type rapidly: no inference should start on every character; only the settled generation should be useful.
7. Type a recognized command such as `cargo check`, `git status`, `ffmpeg -i ...`: the existing completion/ghost path should remain authoritative and Cactus should not run.
8. Verify Right Arrow still accepts iteration-71 ghost text and does not accept the Cactus tip.
9. Enable Private mode: no Cactus request should be scheduled.
10. Open SSH: command tips remain suppressed in this first release.
11. Temporarily remove/rename the staged Cactus library/model: terminal/completion/history features must continue normally, with an explicit diagnostic that local command tips are unavailable.
12. Test `сконвертируй demo.mov в mp4`, `resize logo.png to 512x512`, `show docker logs api`, and `найди TODO в rust файлах` when corresponding executables are available.
13. Verify invalid/missing dependencies do not produce unusable tips.
14. Verify console logging shows Cactus load/inference lifecycle and metrics without raw query text by default.
15. With a network monitor/firewall, verify the pinned runtime does not produce undesired telemetry/network egress in Nexus usage; cloud inference handoff must remain absent.

## Performance acceptance matrix

Re-run the previously established baselines:

- static idle CPU;
- huge block-list scrolling;
- large-output selection/copy;
- Python/Rich animated progress workload;
- known-command rapid typing;
- natural-language rapid typing.

Required behavior:

- Cactus does zero inference while terminal output alone is changing;
- no per-frame/per-PTY-snapshot Cactus work;
- no inference per keystroke during continuous typing;
- at most one native inference in flight;
- huge-scroll/direct-render performance remains equivalent to iteration 71;
- warm inference should be profiled for P50/P95 latency and RSS on the actual target Mac before promotion.

## Known limitations / release gates

1. Native Rust compile/format/Clippy/tests are not proven on this packaging host.
2. The macOS GPUI application and real Cactus v2.0.1 / Needle CQ4 inference were not runnable here.
3. Cactus Engine v2.0.1 is governed by the vendored `LICENSE-CACTUS`, which is **not an unconditional MIT license**. Production redistribution must satisfy that license or obtain the required commercial rights. Needle itself is MIT licensed.
4. Cactus Engine upstream documentation describes anonymous telemetry as opt-out. Nexus explicitly disables cloud inference handoff and does not configure Cactus cloud auth, but target runtime network instrumentation is still required before claiming zero telemetry egress.
5. Windows command recipes and loader are implemented, but the current Cactus native Windows desktop build must be proven in Nexus CI before enabling the provider there.
6. Backend selection is left to the documented Cactus engine default because the current C FFI does not expose the CLI `cpu|metal` selector. Do not bind undocumented private symbols just to force CPU.
7. Real-model quality thresholds (`0.72`, `0.80` for process control) are initial conservative values and must be calibrated against the actual eval corpus before broad release.
8. The 50 exported examples are curation/eval seeds, not a complete fine-tuning dataset. Fine-tuning remains optional and offline.
9. Skills/Mini-App execution is intentionally not wired to Tab command tips; the schema remains extensible for a future separately approved authority/permission design.
10. Candidate is not promoted to `current` until target native gates pass.

## Next iteration guidance

If iteration 72 compiles and real Needle inference works on the target Mac, the next iteration should be driven by measured results rather than new architecture:

- fix any Rust/FFI compile or ABI mismatches first;
- collect cold-load, warm P50/P95, RSS and CPU measurements;
- run the 25-recipe RU/EN eval set and record false-positive rate;
- tune only recipe descriptions/keywords/retrieval/confidence where data shows a problem;
- verify no render/scroll/Rich-animation regression;
- verify network behavior of the pinned Cactus runtime;
- only then consider remote-session support, larger catalogs, personalization priors or optional fine-tuning.
