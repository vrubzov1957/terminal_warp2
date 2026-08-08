# Iteration 72 — local Cactus/Needle command tips

Iteration 72 implements the approved `NEXUS_CACTUS_NEEDLE_COMMAND_TIP_TZ.md` as a separate progressive-enhancement layer above the native composer. It does not replace iteration-71 contextual Next Command, completion, PTY state, or the virtual block renderer.

## User contract

- Existing contextual history ghost stays inline and is accepted with Right Arrow.
- A natural-language shell request can produce one compact command tip above the composer.
- `Tab` accepts a current command tip by replacing the whole draft. It never submits.
- `Enter` remains the only ordinary submit action.
- Any draft mutation immediately hides/cancels the old generation.
- Private, remote, foreground/passthrough, IME/paste, modal/overlay, multiline and already-recognized shell-command states suppress Cactus tips.

## Hot-path design

Input change only performs bounded string/cache checks and arms a 180 ms GPUI timer. There is no model call, SQLite query, filesystem scan, HTTP call, or terminal output traversal per keystroke. After debounce, a cache-only dependency check and lexical recipe retrieval reduce the model prompt to at most eight tools.

One process-wide `IntentTipService` owns one dedicated `nexus-cactus-needle` worker. The model is lazy-loaded on the first eligible request, is never created per pane/tab/window, and only one native inference may run at once. Queued requests collapse to the newest generation. A native call that cannot be cancelled safely is allowed to finish, but a generation check makes its result unobservable. Three slow/error calls open a 60-second circuit breaker.

The command tip is an absolute overlay attached to the composer. It does not add timeline height or alter GPUI `ListState`, 24-line output chunks, the 256-item viewport cache, direct output rendering, or iteration-69 repaint coalescing.

## Model boundary

Needle receives only:

- current natural-language query;
- a bounded list of OpenAI-style function schemas selected from the first-party recipe catalog.

It does not receive history, PTY output, files, secrets, CWD text, SSH content, or command templates. Target platform/shell, CWD and dependency state stay typed on the Nexus side.

Needle returns a function name and arguments. Nexus validates those arguments against typed recipe metadata and then renders the actual shell/PowerShell command itself with platform-specific escaping. Model output is never authoritative shell text and never executes directly.

## Recipe catalog

`assets/intent/command-recipes.toml` contains 25 curated actions with macOS, Linux and Windows renderers. It covers port/process inspection, curl/DNS, file search, archives, ffmpeg, ImageMagick, Git, Docker, Python and JSON. Recipes are filtered by platform, shell, Git context and already-cached executable availability before inference.

The first implementation intentionally excludes privilege escalation and destructive system actions. Skills/Mini-Apps have an architectural seam but are not executable through this feature.

## Cactus runtime

The unsafe native boundary is isolated to `nexus-cactus-runtime`; all higher crates stay safe Rust. It dynamically loads the current Cactus Engine FFI and resolves:

- `cactus_init`
- `cactus_complete`
- `cactus_reset`
- `cactus_stop`
- `cactus_destroy`
- `cactus_get_last_error`
- `cactus_log_set_level`
- `cactus_log_set_callback`
- `cactus_telemetry_shutdown`

Cactus logs are bridged into tracing target `nexus::cactus` at INFO+. Nexus shuts down Cactus telemetry before model initialization and passes `auto_handoff=false` for every completion. It rejects any response reporting `cloud_handoff=true`. Upstream Engine documentation describes anonymous telemetry as opt-out, so target acceptance must also verify network behavior for the pinned runtime; the code does not configure Cactus cloud auth and never permits cloud inference handoff.

Every unrelated command-tip request calls `cactus_reset()` after completion, matching the Cactus context-management contract.

## Getting the runtime/model

The source archive deliberately does not vendor generated native binaries or the model. Pinned inputs live in `third_party/cactus/LOCK.toml`.

```bash
NEXUS_ACCEPT_CACTUS_LICENSE=1 ./scripts/setup-cactus-needle.sh
```

The script downloads the official `Cactus-Compute/needle` CQ4 bundle at the pinned Hugging Face revision, verifies its pinned SHA-256, checks out the exact Cactus v2.0.1 commit, builds the native shared library with upstream `cactus build --python`, and stages both under `assets/` where development/runtime discovery and macOS packaging can find them.

Manual overrides are supported:

```bash
NEXUS_CACTUS_LIBRARY=/absolute/path/to/libcactus_engine.dylib \
NEXUS_NEEDLE_MODEL=/absolute/path/to/needle-cq4 \
RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' \
  cargo run -p nexus-app
```

## Logging

Runtime initialization/inference is intentionally visible in console logs. Useful targets:

```text
nexus::cactus
nexus::intent_tip
```

They record runtime/model paths, load duration, native Cactus messages, inference start/end, candidate action IDs, message/tool byte sizes, Cactus confidence, function-call count, prefill/decode metrics, RAM metric, stale drops, validation failures, tip presentation/acceptance and circuit-breaker events. Raw user queries are not logged by default.

## Distribution/legal gate

Needle is MIT licensed. Cactus Engine v2.0.1 is not unconditional MIT: `third_party/cactus/LICENSE-CACTUS` contains personal/non-commercial and organization funding/revenue conditions, with a commercial license requirement outside those conditions. Therefore release engineering must verify that Nexus distribution is licensed before shipping the Cactus runtime. The source integration and model/runtime setup are complete, but this legal gate is intentionally not bypassed by code.

## Platform scope

- macOS and Linux: setup script builds/stages the official native Cactus engine.
- macOS packaging copies staged runtime/model and third-party licenses into the app bundle.
- Windows: catalog/renderers and the runtime loader exist, but the setup path stays feature-gated until official/current Cactus native Windows build is proven in Nexus CI. The terminal itself continues to work normally when Cactus is unavailable.

## Native acceptance

On the target Mac after setup:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' cargo run -p nexus-app
```

Manual examples:

```text
закрой порт 8080
сконвертируй demo.mov в mp4
resize logo.png to 512x512
show docker logs api
найди TODO в rust файлах
```

Verify one inference after typing settles, no inference while rapidly typing known commands, immediate stale-tip disappearance on edits, Tab replacement without submission, Right Arrow iteration-71 ghost behavior, and no regression in huge scrolling or Rich animation CPU/rendering.
