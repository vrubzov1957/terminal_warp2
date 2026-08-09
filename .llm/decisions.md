# Nexus Terminal decisions

## Iteration 55 — 2026-08-05

- The iteration-54 viewport-scoped complete-row `ShapedLine` cache is superseded. `report54log.md` showed hundreds of synchronous misses and same-interval evictions, so it did not remove cold work.
- Ordinary printable-ASCII terminal rows use a fixed-cell renderer backed by a typography-scoped four-variant glyph atlas. Expensive shaping is bounded by font family/size rather than transcript depth.
- Viewport storage remains bounded and contains only cheap row paint plans. Glyph identities survive viewport/model eviction and reset only when glyph typography changes.
- Unicode, wrapping, selection, search, hyperlinks, background/inverse/underline/strike and other contextual rows remain on the rich GPUI renderer.
- Pure output snapshots must not rescan history or poll workspace/catalog/Git/clipboard services. Those services are gated by explicit lifecycle/metadata transitions.
- Normal/medium snapshot cadence remains 32/64 ms; CPU savings must not be obtained by reducing responsiveness.
- If target profiling still shows paint as dominant after shaping is bounded, the next architectural candidate is a single custom/batched terminal viewport element, not a larger row cache.
- No Warp application code is copied; only public architecture patterns are independently adapted because the main Warp repository is AGPL-3.0.

## Iteration 56 — 2026-08-05

- The full supplied Warp source confirms that terminal history is not represented as one UI subtree per row. Warp seeks summarized block heights, clips to visible grid rows and emits cell primitives into a scene. Nexus independently adopts the same granularity principle without copying code.
- `TimelineVirtualModel::typography_signature` and `TimelineVirtualRenderState::glyph_typography_signature` are intentionally distinct. A dependency-free validator checks the struct bodies and every critical use/construction site.
- Ordinary output is virtualized in fixed 24-line chunks. GPUI retains heterogeneous headers/footers and its variable-height list index; Nexus does not introduce a duplicate sum-tree.
- Fast paint plans are flat contiguous buffers. Glyph variants and printable-ASCII glyphs use fixed arrays; per-cell hash lookup is prohibited in the hot path.
- Paint cells store compact color tokens and resolve theme colors at render time. Cached plans therefore remain valid across theme changes and consume substantially less memory than storing `Hsla` per cell.
- A rich-rendering dependency gate is evaluated before any chunk-cache hit. Selection, search, syntax or output-target state can never be hidden by stale fast-path data.
- Item and chunk caches remain capped at 256 virtual items. Increasing cache size is not an accepted response to cold-scroll latency.
- If target profiling remains paint-bound after this batch change, the next step is a single custom GPUI timeline element/scene submission with explicit viewport-height summaries, not another row cache.

## Iteration 57 — display-first terminal timeline

- The iteration-56 target trace is authoritative: zero direct chunk preparations/rows/layers/cache items means the optimization did not participate in the tested frame. Future performance work must prove path activation in telemetry before claiming benefit.
- Rich semantic output is no longer the default display representation. Normal scrolling uses a visual terminal surface; semantic trees are scoped to selection, search, syntax/styled mode or Command-hover over one block.
- Unsupported direct cells use a visual-only fallback, not automatic semantic fallback. URL/path/IP discovery and listeners are interaction dependencies.
- Chunk source preparation is viewport-lazy. Model synchronization must not precompile retained history.
- Source and paint caches share the 256-item resident window. Increasing this bound is not an accepted remedy for cold scrolling.
- Direct paint colors are resolved once per prepared paint chunk because the current palette is static. A future runtime-variable theme must add an explicit paint-style signature and invalidation.
- The supplied Warp source remains architecture reference only. No AGPL source is copied into Nexus.

## Iteration 58 — universal terminal scene renderer

- `report57log.md` proves the ASCII-oriented source compiler, not GPUI list virtualization, kept the real workload on `DisplayFallback`; direct-path activation is now a release gate.
- Visual terminal properties are not semantic dependencies. Wrapping, tabs, printable Unicode, backgrounds, inverse and text decorations belong to the default terminal scene.
- Rich GPUI trees remain limited to explicit block interaction. Hyperlinks and semantic discovery do not own the normal scrolling frame.
- Direct output paints into the current scene; a separate `paint_layer` per chunk is prohibited.
- Dynamic glyph shaping is bounded by typography and grapheme identity, not transcript depth.
- Performance telemetry must distinguish source compilation, fallback/rich tree construction and direct scene paint. The old top-level render timer is not evidence about GPUI layout/prepaint/paint cost.
- Workspace topology persistence polling uses a 500 ms recovery cadence only after a change and a 2 s stable cadence; topology and mascot work publish independent cost counters for idle-CPU diagnosis.
- If target data shows >95% direct activation but CPU is still high, the next architectural step is one custom timeline `Element` and one viewport scene submission with cumulative-height seek. More cache tuning is explicitly rejected.

## Iteration 59 — compile repair and render-path audit

- Terminal palette resolution remains `Rgba`; conversion to `Hsla` occurs only at the GPUI paint-cache boundary. Opacity is always applied before that conversion.
- The timeline remains on GPUI `ListState`: its items have heterogeneous heights, so `uniform_list` is not semantically valid. A custom cumulative-height element is deferred until Instruments attributes material CPU to list layout/prepaint.
- List overdraw covers one complete 24-row output chunk on each side. This uses GPUI's documented premeasurement mechanism instead of synchronous first-entry preparation during fast scroll.
- Font variants are shaped lazily. Normal typography establishes cell geometry; bold/italic/bold-italic variants are prepared only when a visible chunk actually references them.
- Already-shaped glyphs continue through `canvas`/`Window::paint_glyph`; normal scrolling does not rebuild semantic text elements.
- Warp remains an architectural reference for visible-range seek, direct scene emission, glyph reuse and summarized heights. No Warp implementation code or AGPL source is copied.
- Increasing caches or replacing GPUI list virtualization without target profiling is rejected. The next structural step, if proven necessary, is one custom viewport element with summarized heights and a single scene submission.

## Iteration 60 — terminal UX and session continuity

- Standard dormant tabs use the application background and selected tabs use the lighter surface. Custom colors preserve the same selected-versus-dormant contrast by dimming only dormant swatches.
- Restored-session history is presented as centered inline context, not a bordered status card. The composer input is part of the shared composer surface and does not own a second rounded background/border.
- The virtual timeline scrollbar is bound directly to GPUI `ListState` and remains visible as the authoritative position indicator; no parallel scroll-position model is introduced.
- Virtual timeline pointer hit testing cannot depend only on a potentially stale render-pipeline requested range. A bounded fallback around the logical list position, including the complete tail window, protects selection and hover at exact-bottom scroll.
- Reconnecting an SSH tab preserves `TabLineageId`, a bounded persisted block snapshot and the draft, but creates a new session instance. A dead remote process is never represented as restored.
- Full-display erase sequences (`CSI 2J`/`3J`) from the PTY are the semantic `clear` signal outside alternate screen. Command strings are not parsed to detect `clear`, and alternate-screen erases never delete shell block history.
- A visual-epoch clear applies to pane-owned restored and mini-app blocks as well as live projection blocks so synthetic history cannot survive a terminal clear by accident.
- Rich semantic output must preserve terminal text decoration supported by the direct renderer. Command-hover may add semantic target affordances but must not erase underline state.
- Local workspace file search is prohibited in SSH panes until a genuine remote search service exists. Returning local filesystem results under an SSH context is considered incorrect, not graceful degradation.
## Iteration 61 — compile repair and modal wheel isolation

- `UniformListScrollHandle::offset` and `set_offset` are trait methods from `gpui_component::scroll::ScrollbarHandle`; iteration 60's split-diff scroll model stays intact and the missing trait is imported explicitly.
- Wheel ownership follows the visible popup surface. Native picker overlays translate vertical wheel motion into their existing selection/visible-window state and always stop propagation before the terminal timeline.
- History wheel navigation accounts for newest-at-bottom painting and is clamped at edges; keyboard picker navigation keeps its existing cyclic behavior.
- Mini-app panels and other popup/review surfaces stop bubbled wheel events after nested GPUI scrollables handle them, preventing a single gesture from moving both popup content and terminal blocks.
- No second global/modal scroll offset is introduced. Existing GPUI `ListState`, picker state, and child `ScrollHandle`s remain authoritative for their own surfaces.


## Iteration 62 — private history, focus, tail selection, Warp transition and block filters

- Privacy is attached to the semantic block at submission time. Later UI toggle changes cannot retroactively decide whether a command belongs in application history.
- Private commands remain visible in the current transcript but never enter Nexus history, Up/Down live-session history, or history-backed fallback suggestions. PTY transport, not semantic command text, receives one leading space; shell integrations own the corresponding ignore-space policy.
- NativePrompt remains the default keyboard focus owner after ordinary terminal timeline interaction. Explicit text-owning surfaces such as picker/filter inputs, mini-app UI and foreground terminal programs are exceptions.
- GPUI exact-tail hit-testing may not rely solely on the logical item index because the list uses an item-count sentinel. A bounded cache of layout-proven visible bounds is an accepted fallback and is invalidated with the virtual item cache.
- Block filtering reuses the existing per-block search state and filters the displayed output model rather than adding a second transcript model. The popup is overlay geometry and must not change virtual-list height.
- The Warp-style composer-to-running transition is treated as one visual baseline: prompt-column inset and running-block footer reserve are coupled UX constants and have regression contracts.
## Iteration 63 — compile repair and compact regex block filter

- Per-block filter visibility (`active_search_block`) is transient UI state; query text, case mode and regex mode remain pane-owned RAM state keyed by `BlockId`. Dismissing the popover must not clear an applied filter.
- Outside-click dismissal must not unconditionally restore composer focus because the click may target another explicit text owner. Ordinary timeline mouse-up retains responsibility for returning focus to NativePrompt.
- A valid non-empty filter is visible in block chrome even when its popover is closed. The funnel button uses the theme accent as the applied-state surface, not merely an accent-colored glyph.
- Regex mode is an orthogonal per-block filter option, off by default. It reuses the workspace-pinned Rust `regex` crate rather than shell execution or ad-hoc pattern parsing.
- Regex compilation occurs once per filtering pass, not per output line. Case sensitivity applies consistently to literal and regex modes.
- Invalid regex input is non-destructive: original output remains visible, the UI reports an invalid-regex warning, and the filter is not represented as successfully applied.
- Filter popover geometry is explicitly bounded so terminal chrome cannot inherit oversized default input dimensions.
## Iteration 64 — exact-tail selection and block actions

- GPUI's item-count `ListState` sentinel is treated as a transient framework representation, not an application interaction state. Nexus normalizes exact-tail scroll to the final real item and preserves a bounded layout-proven hit-test cache across the transition.
- The timeline position scrollbar must remain derived from the same `ListState`. A presentation adapter may clamp impossible reported offsets to measured maximums, but a parallel scroll-position model is prohibited.
- Transcript character selection and block selection are independent pane-local states. Text drag never implies whole-block selection; plain click, Command and Shift own block-selection semantics.
- Context-menu activation on a selected block preserves the current selected block set. Three-dot controls stop mouse-down propagation before opening the menu so root timeline dismissal cannot race the control.
- Block copy UX has one precedence rule: explicit text selection first for `Copy`; otherwise selected blocks in timeline order. `Copy commands` always serializes commands only. Redundant copy variants are removed rather than kept as aliases.
- Per-block filtering remains RAM-only and output-model based. Applied state is represented by the accent funnel; verbose retained-line filter notices are not part of terminal chrome.


## Iteration 65 — compile repair and native exact-tail sentinel

- `ScrollbarHandle` implementations use the dependency's exact typed geometry contract: `Point<Pixels>` for offsets and `Size<Pixels>::width/height` for maxima. Unparameterized geometry types are not accepted at GPUI boundaries.
- Iteration 64's render-time normalization of `logical_scroll_top.item_ix == item_count` is superseded. In a bottom-aligned GPUI `ListState`, that value is the native tail-pinned representation and must not be rewritten merely to make hit testing convenient.
- Exact-tail pointer interaction is derived from bounds recorded during each materialized item's real GPUI prepaint pass. These bounds are frame-local, cleared before the next frame and never become an independent scroll-position model.
- The timeline scrollbar remains a thin adapter over the same `ListState`; only its exposed pixel offset is clamped to the measured maximum so the thumb cannot leave the track at the tail sentinel.
- `scroll_to_reveal_item(last)` is reserved for an explicit jump from older history. If the list is already tail-pinned, Nexus preserves GPUI's native bottom-follow semantics.
- Historical dependency-free contracts may be amended when they encode a disproven implementation mechanism. Their user-visible behavior remains mandatory; validators 62/64 now assert prepaint-backed exact-tail interaction instead of the superseded stale-bounds/sentinel-normalization mechanism.
- Private surface palette members remain live through the active Private button; no dead-code suppression is added. New iteration-65 helpers are private, used in production code and `Debug`-covered where structurally required.

## Iteration 66 — block interaction and display-first click invariant

- A plain timeline mouse-down is not a transcript text selection. It records only a pending block/pointer origin and must stay on the iteration-59 display-first render path.
- Transcript text selection becomes active only after an actual pointer drag crosses the small selection threshold; only then may full-transcript/rich-selection work be paid.
- Whole-block selection remains separate state. Plain click selects one block across header, command, output and footer; Command/Shift variants alter the block set without changing the renderer.
- Block chrome owns its pointer events. Filter, syntax, menu and floating scroll controls must not click through into block selection.
- Clipboard priority is one state machine: selected composer text, then selected transcript text, then selected whole blocks. Whole-block keyboard copy uses the same command/output formatter as the context menu.
- Foreground PC `Ctrl+C` may copy an explicit Nexus selection, but it still sends the terminal interrupt. macOS `Cmd+C` copies without interrupting.
- Explicit bulk tab close includes SSH session tabs. Local running/unsaved safety remains; SSH transfer/forward lifecycle stays broker-owned and is not reimplemented in the tab UI.
- The iteration-59 virtual timeline remains authoritative: 24-line output chunks, 256-item bounded viewport caches and the direct renderer are unchanged. Selected-block and pending-click state must never invalidate direct chunks.
- Rich semantic hover remains scoped to the platform modifier and one hovered block. Actual render-mode transitions are logged with previous/next state and reason; ordinary mouse movement is not logged.

## Iteration 67 — live output keeps stable geometry across erase/redraw

- A running block's semantic snapshot may expose an intermediate erase between two PTY read chunks. That transient state is not allowed to structurally delete already-materialized virtual rows and make the Warp-style bottom anchor jump.
- Live `TimelineOutputStorage::Live` therefore keeps a bounded materialized high-water extent. Rewritten and blank rows are patched in place; lower advertised totals are presentation hints while the block remains live, not immediate `ListState` shrink commands.
- Block completion is the synchronization barrier. The first non-running snapshot replaces live storage with the exact retained `Arc<Vec<StyledLine>>`, so high-water stabilization never changes the final transcript.
- The authoritative VT/grid remains `alacritty_terminal`. GPUI does not reimplement or special-case ANSI cursor/erase sequences to solve live animation flicker; the fix belongs at the semantic projection/presentation boundary.
- `ByteRange` remains a domain wrapper and is not made a string slice index. Call sites convert it to `start..end` after boundary validation.
- Iteration-59 performance constraints remain mandatory: 24-line chunks, 256-item bounded viewport cache, incremental live merging and display-first direct rendering. A stability fix may remove list splices but may not materialize whole history to hide flicker.

## Iteration 68 — coalesce transient live-row shrink and give floating scroll controls pointer ownership

- A running semantic block may quarantine shrink-only rewrites of an already-materialized row across a bounded erase/partial-redraw sequence. Different still-shorter intermediates replace the pending presentation; an identical repeated shorter row or a non-shrinking redraw ends quarantine. This is a presentation rule for PTY chunk boundaries, not a change to the authoritative terminal grid; completion always restores the exact final transcript.
- Pending live-row rewrites are bounded by the same live-output retention window. They may not create an unbounded animation-history cache or a timer/background task.
- A floating timeline control owns its own hover/pointer state. Parent hover exit must not clear child-owned hover while the pointer is on an absolute/occluding child, and the control must cancel deferred block-click state before mouse-up selection logic runs.
- GPUI overdraw/materialization is not proof that an item is visible. UI affordance visibility must prefer measured visible range or real bounds; overdraw remains a rendering optimization only.
- Programmatic reveal of an unmeasured variable-height footer may stage the final output chunk with `ListOffset` and use a bounded number of repaint/reveal passes. Calling `measure_all` or constructing a parallel scroll-position model is rejected because it would undermine iteration-59 virtualization.

## Iteration 69 — merge every PTY delta, repaint only changed presentation

- Ordered running-output snapshots remain lossless model input. Repaint coalescing is allowed only after each snapshot has been merged into the persistent virtual timeline.
- `sync_timeline_virtual_model` reports whether GPUI-visible presentation changed. A live erase/partial-redraw publication quarantined by iteration 68 is a model update but not a frame request.
- Near-tail position alone is no longer sufficient to repaint an output-only snapshot. Near-tail plus `presentation_changed` is required unless lifecycle, semantic service work, explicit tail navigation, text selection or active search independently needs a frame.
- No-op model syncs do not recalculate variable-list item starts. Geometry is recomputed only when typography or virtual items actually change.
- This optimization must not reduce the meaningful snapshot cadence. The existing 32/64/125/250 ms adaptive publication intervals remain unchanged.
- Performance samples expose `snapshot_unchanged_presentation_updates` so target profiling can distinguish transport/model publications from real GPUI frame requests.
- The supplied Warp source is architecture reference only. Nexus adopts the lossless-model/coalesced-wakeup principle without copying Warp code or replacing the iteration-59 GPUI `ListState`/24-row/256-cache/direct-render architecture.


## Iteration 70 — exact submit-tail and terminal grapheme width

- Native composer submission is an explicit navigation action and may jump directly to GPUI's exact-bottom `ListState` sentinel. This is separate from ordinary `pending_scroll_to_tail` reveal behavior.
- The exact-submit jump must remain O(1): no `measure_all`, full-history scan, parallel scroll offset or whole-transcript materialization.
- UTF-8 byte length and Unicode scalar count are never terminal display width. Printable terminal layout is measured by extended grapheme clusters with a grid width of 1 or 2 cells; tabs remain column-relative.
- The semantic transcript and UI direct renderer must share the same 1..=2 grapheme-cell invariant so projection, wrapping, painting and hit mapping cannot drift.
- Font shaping is not used to decide terminal grid width on the hot path. It remains a cached paint concern only.
- Warp source remains architecture-only reference: the transferable principle is storing/using grapheme cell width independently from grapheme byte length, not copying Warp code.
- Iteration-59 24-row chunks, 256-item cache bounds and direct renderer, plus iteration-69 repaint coalescing, remain release invariants.

## Iteration 71 — local contextual Next Command

- Next Command remains an editor-side prediction projection, not a second owner of command text. Candidates are converted into the existing `Suggestion`; Right Arrow inserts and Enter separately executes.
- Do not add ONNX/ORT/Candle for Next Command. The researched Warp client uses deterministic history/completion locally and reserves remote AI for fallback. Iteration 71 implements only deterministic local prediction.
- The local transition query is bounded to 25 examples and uses normalized command/shell/local-vs-remote/success-class hard constraints with session/tab/workspace/cwd/git/recency scoring. Candidate thresholds start at 2 observations + 0.25 zero-state and 1 observation + 0.10 prefix.
- Exact repeated invocations needed for transition statistics live in a bounded RAM cache. Do not add a separate persistent behavioral-learning database; after restart the existing deduplicated history hot cache is only a conservative fallback.
- A deduplicated persistent history row contributes exactly one transition observation. Its `repeated_count` describes the command row, not proof that the same A → B pair repeated. Exact same-process pair frequency comes only from the bounded invocation cache.
- The schema-v4 `remote_context` column is backfilled only where legacy Nexus metadata already proves an SSH session via the `ssh:<host-id>` template namespace; do not guess remote identity from command text or cwd.
- Prefix prediction must reuse the cached zero-state context and must not perform SQLite/network/model work per keystroke.
- Private and sensitive commands are absolute prediction-context boundaries. Private commands never enter transition history and enabling Private clears cached prediction/feedback immediately. Local and SSH histories must not mix.
- Private mode suppresses every history-backed ghost source, including the pre-existing ordinary prefix-history fallback; contextual gating alone is not sufficient.
- Future provider integration must reuse the existing `nexus-ai` redaction/transport boundary. Iteration 71 only builds a bounded/redacted hypothetical context preview at explicit debug logging and makes no network request.
- Prediction context collection may never call full transcript materialization. Iteration-59 24-line chunks/256-item bounded caches/direct renderer and iteration-69 repaint coalescing remain unchanged release gates.

## Iteration 72 — local Cactus/Needle command tips

- Cactus/Needle is a separate semantic-command-tip provider, not a replacement for iteration-71 contextual Next Command or shell completion. Right Arrow remains history ghost acceptance; Tab accepts a current Cactus tip into the draft and never submits it.
- Needle is treated only as a bounded function-calling parser. It receives the current query plus at most eight curated tool schemas and never receives PTY output, history, files, secrets, CWD text, SSH content or authoritative command templates.
- Nexus owns command authority: typed arguments are validated and platform/shell commands are rendered deterministically from `assets/intent/command-recipes.toml` with explicit escaping.
- One process-wide worker owns one lazy Cactus model and at most one native inference. UI changes cancel debounce generations; already-running native calls finish but stale results are unobservable. Repeated slow/errors open a bounded cooldown circuit breaker.
- Runtime absence/failure is progressive degradation and must never affect terminal startup, completion, history ghost, PTY or rendering.
- Cactus native unsafe code is isolated to `nexus-cactus-runtime`; the rest of the workspace keeps `unsafe_code = forbid`.
- Cactus native logging is bridged to tracing. The documented telemetry subsystem is shut down before model initialization and cloud handoff is disabled per request; any reported cloud handoff is rejected.
- Runtime/model artifacts are version/hash pinned and acquired by an explicit setup/release step. No runtime HTTP server, Python inference sidecar or background model download is introduced into app startup.
- The Cactus v2.0.1 license is a release gate, not silently treated as MIT. Needle is MIT. Production bundling requires eligibility/commercial-license review.
- The documented Cactus C FFI currently does not expose the CLI's backend selector, so Nexus uses the supported engine default rather than binding undocumented symbols merely to force CPU.
- Skills/Mini-Apps remain a future typed seam and are not executable from this command-tip path.
- Terminal performance invariants from iterations 59/69 remain untouched; tip rendering is outside timeline geometry.
## Iteration 73 — polish and iteration-72 QA repair

- `archive_v72.zip` is the authoritative iteration-73 source; `it72cargo.md` is treated as the exact native failure inventory, while the roadmap/Cactus documents are context only.
- Accidental suggestion duplication is blocked at the final inline-suggestion safety boundary rather than deleting or rewriting history: a whole-buffer continuation equal to the current draft (including whitespace-normalized equality) is never shown as ghost text.
- Initial GPUI window creation must be followed by `App::activate(true)`, matching the GPUI 0.2.2 native application lifecycle; reopen keeps its existing activation. No custom macOS traffic lights or frameless replacement are introduced.
- The floating down action has two semantics by position: for the newest block it is an explicit exact-tail/follow action using GPUI's native `item_ix == item_count` sentinel; for older blocks it remains a bounded block-footer reveal. `ListState` remains the only scroll model.
- Cactus command tips own plain Tab only while a current validated tip is visible, including GPUI's captured `IndentInline` action path. Otherwise completion behavior is unchanged; Right Arrow remains history-ghost-only and Tab never submits.
- Cactus retrieval is semantic-first. Numeric hosts/ports and file extensions may boost an already semantically matched recipe but cannot create a candidate alone. The raw natural-language query is not stripped before Needle, so IPv4-like dotted tokens survive.
- `remote.ssh_connect` is a local shell-command recipe using the system `ssh` binary, not Enhanced Remote/SSH session authority. It only inserts visible shell text and therefore stays within the iteration-72 command-tip contract.
- The first-party command-tip catalog grows from 25 to 26 recipes; historical iteration-72 validation now checks its baseline as `>=25` and later project iterations without freezing future catalog growth.
- Iteration-59 output chunk/cache/direct-render invariants and iteration-69 lossless merge/repaint-coalescing remain untouched.
## Iteration 74 — target-Mac feedback repair

- `it73log.md` is authoritative runtime evidence for this iteration: the query passed eligibility and selected `net.ping`; failure occurred because the Cactus runtime/model staging was absent after source replacement. Do not compensate by broadening heuristics or adding fake deterministic tips.
- Generated Cactus/Needle artifacts have two layers: a durable per-user cache survives repository/archive replacement; `assets/models/needle-cq4` and `assets/cactus/<platform>/<arch>` are disposable gitignored staging for packaging. The exact pinned legacy iteration-72 build may be migrated only after revision/hash validation.
- Cache recovery is not fresh acquisition. It performs no network/build/license acceptance. Fresh Cactus acquisition remains behind explicit `LICENSE-CACTUS` consent.
- Optional runtime absence is `Unavailable`, not an inference-health strike. It cannot open the slow/error circuit breaker; the backend periodically rediscovers artifacts so setup/recovery can take effect without an application restart.
- Escape owns command-tip dismissal when no higher-priority modal/selection surface consumes it. Dismissal persists by text-edit latch, not editor generation, because focus/semantic refresh can advance generations without user input.
- The red `Interrupt` requirement applies to the pinned running-command bar; reuse the existing `interrupt_action_button` instead of changing action semantics or adding a second danger palette.
- macOS application recognition should use GPUI's supported application lifecycle: activate + `set_menus` before the first window. Do not introduce raw AppKit, frameless replacement or custom traffic lights while GPUI 0.2.2 provides native menu ownership directly.
- The iteration-59/69 terminal hot path and iteration-71/73 suggestion ownership remain release invariants.


## Iteration 75 — Cactus/Needle DevOps semantic engine v2

- Human-language keyword dictionaries are no longer production authority for command-tip routing. Deterministic code owns shell syntax/facts/capabilities; learned components own semantic routing.
- A bare integer is not a host. SSH actions require a `host_like` technical entity; dotted numeric hosts remain distinct from strict IPs so inputs such as `8.8.8` remain useful.
- The learned family router is deliberately tiny and only narrows the semantic neighborhood. It never renders or executes commands and cannot override platform/dependency/entity constraints.
- Cactus/Needle remains exactly one single-shot function-call inference. `nexus_no_match` is always present so `force_tools=true` can abstain safely.
- Raw Cactus confidence is diagnostic input only. Visible tips pass typed grounding, semantic consistency and an application confidence/risk gate first.
- Platform filtering before Needle is a possibility mask only; concrete executable/shell selection and escaping remain after semantic action selection in the deterministic renderer.
- Human languages are added through training/eval utterances, not duplicated runtime rule sets. English is primary; Russian is explicit; additional language claims require their own eval slice.
- Cactus Tool RAG is experimental and disabled by default until target-device quality measurements prove it improves the Nexus corpus.
- Do not fabricate action-level Needle labels from coarse family labels. A future Needle DevOps CQ4 fine-tune requires reviewed exact action + typed-argument examples and target-Mac eval before the model lock is changed.
- The iteration-59 24-line chunks/256-item viewport cache/direct renderer, iteration-69 repaint coalescing and iteration-71/74 suggestion input ownership remain release invariants.
