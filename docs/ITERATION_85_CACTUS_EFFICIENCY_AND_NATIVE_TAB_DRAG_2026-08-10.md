# Iteration 85 — Cactus fallback efficiency and native GPUI tab dragging

**Date:** 2026-08-10  
**Input evidence:** `it84run.md` from the target macOS run of iteration 84.  
**Code baseline:** iteration 84 candidate; no replacement archive was supplied.

## 1. What the target log proves

The iteration-84 trace is now sufficiently complete to distinguish local routing, local Needle inference, network escalation and provider parsing.

For the captured run:

- `debounce completed; enqueueing local Cactus/Needle inference`: **31** local requests;
- actual `starting local Cactus/Needle command-tip inference`: **1**;
- `prepared Cactus online fallback request`: **3**;
- `AI provider turn queued`: **3**;
- provider completions: **3/3**;
- all three network requests were attached to **explicit** command-tip invocations.

The large number of automatic local requests is therefore not a large number of LLM/API calls. Most stop in the learned TipGate/router before the native model. The online fallback remains explicit-only.

The three provider responses are healthy examples of the structured contract:

1. macOS RAM query -> `{"command":"vm_stat"}`; 284 prompt tokens / 6 completion tokens;
2. disk free-space query -> `{"command":"df -h"}`; 286 / 8 tokens;
3. traceroute query -> `{"command":"traceroute 8.8.8.8"}`; 293 / 16 tokens.

In each successful request the trace shows the intended context fields (`request`, `platform`, `shell`, `cwd`), OpenRouter strict JSON Schema, `provider.require_parameters=true`, `reasoning.enabled=false`, HTTP 200, a string `message.content`, local TextDelta normalization and a successful local one-command parser.

### The one avoidable network escalation

The traceroute request had a good local semantic neighborhood and the local Needle engine returned exactly one function call with confidence 1.0. The entire local call took 1421 ms because the lazy runtime/model load itself took roughly 897 ms; the actual completion was roughly 251 ms. The old 250 ms display deadline discarded that otherwise-completed local answer as `Slow`, after which Ctrl+Y escalated to OpenRouter.

That is the only concrete avoidable LLM request demonstrated by this trace.

## 2. Cactus pipeline changes

### 2.1 Different latency budgets for passive and explicit intent

Automatic tips retain `config.slow_deadline_ms`. They must remain cheap and invisible if the local model is not ready quickly.

Explicit Ctrl+Y now uses:

```text
max(config.slow_deadline_ms, 2000 ms)
```

This is long enough for the observed cold model load + inference while still bounded. If local routing immediately says there are no suitable recipe candidates, the online fallback still starts immediately; Nexus does not sleep for two seconds before every LLM request.

The slow-result log now records generation, invocation, elapsed time, actual deadline, function-call count, first selected tool and Needle confidence. Future traces can therefore distinguish a genuinely slow/failed model from a successful cold start that only exceeded a UX budget.

### 2.2 No duplicate in-flight online request for the same draft

Repeated Ctrl+Y while the current generation already has an online fallback in flight is ignored and logged at debug level. Editing the draft changes the generation and makes a new explicit request eligible.

This prevents accidental duplicate provider requests/cost from key-repeat or impatient repeated hotkey presses.

### 2.3 Smaller online output budget

The iteration-84 fix deliberately widened the command output budget because reasoning-capable routes had consumed the old cap before emitting `message.content`. The target trace now proves the OpenRouter command route has reasoning disabled and actual outputs are tiny (6–16 tokens).

Iteration 85 therefore clamps this special path to **128–256 output tokens**. This remains far above the expected structured one-line answer while avoiding the normal chat budget.

The main-chat output budget is unchanged.

## 3. Prompt v4

The one-command contract remains unchanged at the UI boundary: exactly one string field, exactly one line, never executed automatically.

The command-selection policy is expanded carefully:

1. prefer one canonical direct command;
2. if a direct command is insufficient, a short `|` pipeline is allowed;
3. only if still necessary, a short one-line shell expression is allowed.

The prompt explicitly rejects multiline scripts, heredocs, function definitions, loops, deep nesting, generated code and package installation. It prefers commands that are normally available in the supplied OS/shell baseline. Optional third-party executables are not invented unless the user explicitly asked for that tool.

The request now includes a bounded `known_available_commands` positive hint. This list is intentionally labelled `cactus-recipe-dependencies`: Nexus currently checks availability only for the recipe dependency set, not for every executable on PATH. Absence from this hint must therefore **not** be interpreted as proof that a base OS utility is missing.

The strict local parser remains the final authority after provider structured output. No provider response is executed; accepting with Tab only inserts the command into the draft.

## 4. Trace formatting

The very wide gaps before `main` were not semantic indentation. They came from `tracing-subscriber` thread-name column alignment: the short `main` thread was padded to the width of long worker names such as projection UUID threads.

`NEXUS_AI_TRACE=1` still enables:

- tracing target;
- source file;
- source line;
- generation and provider `turn_id` fields;
- bounded payload/response diagnostics.

It no longer enables the padded thread-name column. This keeps the same useful correlation information without dozens of spaces on most lines.

## 5. GPUI 0.2.2 tab drag design

Iteration 81/82 used a hand-built press/mouse-move state machine because the transparent macOS title bar had been stealing gestures. Target testing showed that this recovered click selection but still did not produce real tab drag/drop.

Iteration 85 replaces that workaround with the APIs provided by the pinned GPUI **0.2.2** interactivity model:

- `StatefulInteractiveElement::on_drag` starts a typed drag and creates a rendered drag preview;
- `InteractiveElement::on_drag_move<T>` receives the typed drag movement and drives live tab-slot reordering;
- `InteractiveElement::drag_over<T>` gives the target tab visual feedback;
- `InteractiveElement::on_drop<T>` closes/logs the typed drop path;
- `DragMoveEvent<T>::drag(&App)` retrieves the typed payload;
- `WindowControlArea::Drag` remains only on explicit blank title-bar surfaces.

Reference API pages used for this implementation:

- `https://docs.rs/gpui/0.2.2/gpui/trait.StatefulInteractiveElement.html`
- `https://docs.rs/gpui/0.2.2/gpui/trait.InteractiveElement.html`
- `https://docs.rs/gpui/0.2.2/gpui/struct.DragMoveEvent.html`
- `https://docs.rs/gpui/0.2.2/gpui/enum.WindowControlArea.html`

### Gesture ownership

- left press on a tab selects it immediately but deliberately does **not** stop propagation, because GPUI's own `on_drag` must see the gesture;
- movement past GPUI's drag threshold creates `TabDragPreview` and reorders terminal tabs live as the pointer crosses slots;
- a tab under the drag is highlighted through `drag_over`;
- right press is still tab-owned and stops propagation before opening the context menu;
- the blank window gap/tab-strip gap remains a platform window drag region;
- tabs themselves are not `WindowControlArea::Drag` regions.

The old `TabDragState`, raw `pressed_button` polling and synthetic-click suppression fields are removed. There is now one framework-owned drag gesture instead of competing tab/window/manual drag state machines.

## 6. Expected target-Mac verification

Run:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just run-ai-trace
```

Manual checks:

1. Type a natural-language request and confirm passive typing does not produce `AI provider turn queued` lines.
2. Press Ctrl+Y on a recipe-supported cold-start query (for example traceroute) and confirm the local result may take up to 2 s but prevents an unnecessary online fallback when valid.
3. Press Ctrl+Y repeatedly while an online request is already in flight and confirm only one provider turn is queued for that generation.
4. Confirm prompt payload contains the verified current OS/shell/CWD and the bounded positive command hint, never a credential.
5. Click inactive tabs: selection must remain immediate.
6. Press-drag a tab horizontally: a drag preview must appear, neighboring tab slots must reorder live, and a drop-target highlight must appear.
7. Drag empty title-bar space: the application window, not a tab, must move.
8. Right-click a tab: context menu behavior must remain unchanged.
