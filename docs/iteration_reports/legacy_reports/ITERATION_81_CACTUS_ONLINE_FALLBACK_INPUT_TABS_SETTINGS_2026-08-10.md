# Iteration 81 — Cactus online fallback, composer polish, tab drag and AI settings

**Date:** 2026-08-10  
**Source of truth:** `archive_v80.zip`  
**Project:** Nexus Terminal / Rust + GPUI

## Scope

Iteration 81 keeps the local terminal and local Cactus/Needle pipeline authoritative, while closing four UX gaps and adding an explicit network fallback for a user-requested Cactus command tip.

The changes are deliberately narrow:

- fix one-line composer wheel ownership and align the prompt marker with the text baseline;
- prevent `Run command` from overlapping a contextual zero-state suggestion;
- preserve iteration-70 terminal grapheme-cell handling for complex emoji and add iteration-level regression protection around it;
- let tab gestures reorder tabs while reserving blank titlebar regions for native window dragging;
- add an optional explicit-only LLM fallback after local Cactus/Needle abstains;
- split Review/Search settings from AI/Cactus settings;
- replace the single mutable LLM endpoint form with named provider profiles and independent selectors for main chat and Cactus fallback.

No terminal renderer, PTY, block projection, completion, SSH transport or Cactus model dependency is replaced.

## 1. Composer placeholder and wheel ownership

`Run command` is no longer owned by `gpui_component::Input::placeholder`. It is rendered as a Nexus overlay inside the editor surface only when all of the following are true:

- the command editor is empty;
- no history/next-command inline ghost is visible;
- no local/online Cactus tip is visible;
- Workspace Search is not active.

This removes the previous visual conflict where an empty-buffer next-command recommendation and the native placeholder could occupy the same pixels.

The pinned `gpui-component 0.5.1` input implementation was audited before changing this path. Its CodeEditor deliberately contributes a bottom scroll margin, so even an empty/one-line editor can have a non-zero vertical scroll range. A parent bubble handler is too late because Input can consume and apply the wheel first. Nexus therefore installs a bounds-scoped GPUI **capture-phase** wheel listener over fitted (up to three explicit rows) composers and stops propagation before Input receives the event. Drafts beyond the row cap keep the established internal-scroll behavior.

The prompt marker column now uses the same explicit editor height, terminal font size and line height as the input surface instead of relying on incidental flex baseline behavior.

## 2. Emoji width audit

No new emoji-width algorithm was introduced because the repository already contains the correct terminal-side invariant from iteration 70:

- an extended grapheme cluster is measured independently from UTF-8 byte length and Unicode scalar count;
- printable terminal graphemes occupy a bounded 1..=2 terminal cells;
- transcript projection and direct GPUI rendering share that cell-width model.

Existing Rust regressions explicitly cover several composed emoji in one row (`🧑🏿‍🦰👩‍🦲🧔🏿‍♂️`) and verify source cell columns `[0, 2, 4]`. Iteration 81's dependency-free validator now treats those regressions as a release invariant. If a Rich/Python application still misaligns after the native target checks, that case should be reduced to exact emitted terminal bytes before changing Nexus width logic again.

## 3. Tab reorder vs native window drag

The tab strip already had reorder state and pointer-move logic. The missing ownership boundary was the transparent macOS titlebar hit test: a left press on a tab could continue into native window dragging before Nexus completed the reorder gesture.

Iteration 81 stops propagation on a tab's left mouse-down before entering `TabDragState`. Window dragging remains explicitly available from:

- the fixed blank leading titlebar region;
- the flexible blank `workspace-tab-gap` region.

The gap is marked with `WindowControlArea::Drag`; tab elements are not. This keeps the normal desktop rule: drag a tab to reorder it, drag empty titlebar space to move the window.

## 4. Where the online fallback belongs

The network fallback is placed **after** the existing local Cactus/Needle pipeline, not before Needle and not in the automatic recommendation path.

Reasons:

1. The local pipeline already owns privacy-preserving, low-latency, deterministic recommendation attempts.
2. Sending every eligible draft before Needle would turn an optional fallback into the primary semantic router, increasing data exposure, latency and cost.
3. The product already has a meaningful abstention signal (`NoMatch`/`Unavailable`) that is a clean escalation boundary.
4. The user explicitly invokes the wider search with `Ctrl+Y`; that is the correct moment to permit configured network use.
5. Automatic command tips must remain local-only so typing does not silently create provider traffic.
6. A closed/rejected local result channel is treated as local model unavailability for an explicit request, so the configured fallback still receives the same bounded escalation opportunity instead of leaving the tip in limbo.

Pipeline:

```text
Ctrl+Y
  -> normal eligibility/safety boundary
  -> local pre-Cactus routing + Needle
     -> confident local Suggestion: show it
     -> NoMatch / runtime unavailable:
          if online_fallback_enabled AND fallback provider selected
             -> show `Cactusing...`
             -> one bounded LLM request
             -> parse exactly one command
                -> show command, Tab inserts only
                -> timeout/error/empty/invalid: show failure text
          else
             -> keep local abstention
```

Ordinary automatic Cactus scheduling never enters this route.

## 5. Provider request contract

The fallback asks for **one** command because the command-tip UI has one acceptance target and `Tab` inserts one draft. Requesting multiple alternatives would require a new ranking/choice UI and creates no benefit for the current interaction.

The user content is serialized as a small JSON object containing:

- `request` — the user's natural-language request;
- `platform` — local platform or the verified Enhanced-SSH remote platform;
- `shell` — current shell family;
- `cwd` — current command working directory.

The system instruction requires one JSON object with exactly one `command` string and an empty command when required information is missing or confidence is insufficient. The parser is local and rejects:

- non-object responses;
- extra fields;
- an empty command;
- CR/LF/NUL in the command;
- command payloads over 4096 bytes.

For the OpenRouter preset the request also uses an OpenAI-compatible JSON Schema response format. A generic OpenAI-compatible profile keeps prompt-constrained JSON for broader server compatibility. A narrow fenced-JSON wrapper is tolerated by the local parser, but prose and extra fields are still rejected.

The online request is bounded independently from the main chat profile:

- timeout is clamped to 5–20 seconds;
- maximum output is capped at 128 tokens;
- streamed response accumulation is capped at 8 KiB;
- stale editor generations are dropped;
- editor changes/Escape cancel the active turn via `AiTurnControl`;
- there is no provider failover or automatic retry.

A returned command is a suggestion only. `Tab` inserts it into the native editor; it is never submitted automatically.

## 6. Provider profiles and credential ownership

`AiConfig` now supports a bounded list of named provider profiles. A profile contains portable metadata only:

- stable profile id;
- display name;
- type (`OpenRouter` or `OpenAI-compatible`);
- endpoint where applicable;
- model id;
- whether the transport expects an API key.

Credentials remain in the existing OS Keychain service and are keyed by the generated profile id. They are not serialized into TOML.

Two independent optional selectors choose:

- provider for the main AI chat;
- provider for the Cactus online fallback.

`None` is a first-class state for both selectors. Legacy single-provider fields remain readable for main-chat migration only when no named provider list exists; the Cactus fallback never silently uses the legacy profile.

## 7. Settings split

The former mixed Git Review + AI surface is replaced by two sections:

### Review & search

- Git Diff Viewer;
- word-level diff presentation;
- Workspace Search file preview toggle.

### AI & Cactus

- main AI assistance toggle;
- local Cactus command-tip toggle;
- `Ctrl+Y` footer-hint toggle;
- online Cactus fallback toggle;
- named provider list/add/remove flow;
- provider type/model/endpoint/API-key form;
- independent main-chat and Cactus-fallback selectors;
- main-assistant system prompt.

The `Ctrl+Y` footer hint is only rendered when both local Cactus tips and the hint toggle are enabled.

## 8. Compatibility decisions

- No new Rust dependency was added.
- Existing `AiProviderKind` adapters are retained; named OpenRouter/OpenAI-compatible profiles resolve onto the hardened OpenAI-compatible transport rather than creating a second HTTP stack.
- OpenRouter's empty profile endpoint resolves to `https://openrouter.ai/api/v1`.
- Existing main-chat legacy fields remain migration-compatible.
- Classic SSH remote sessions do not guess a Linux target for online Cactus. A verified Enhanced-SSH remote platform is required.
- Iteration-59 bounded rendering, iteration-69 repaint coalescing, iteration-70 grapheme width and iteration-80 precision-first local Cactus gates remain unchanged.

## 9. Validation strategy

A new `scripts/validate-iteration-81.py` checks the source-level contracts for:

- overlay placeholder ownership and overlap suppression;
- composer wheel ownership/alignment markers;
- complex emoji width regressions;
- tab/window drag ownership;
- explicit-only local-first fallback;
- bounded structured provider request and parser;
- provider profiles/selectors and Keychain flow;
- settings split and preview/hint toggles;
- valid example TOML;
- future-compatible iteration metadata wiring.

The historical iteration-80 metadata validator is made future-compatible so advancing `.llm/project.json` no longer invalidates an otherwise completed iteration-80 regression gate.

Native Rust and live GPUI/macOS checks remain mandatory on the target machine when the packaging environment does not provide the Rust toolchain or macOS UI runtime.
