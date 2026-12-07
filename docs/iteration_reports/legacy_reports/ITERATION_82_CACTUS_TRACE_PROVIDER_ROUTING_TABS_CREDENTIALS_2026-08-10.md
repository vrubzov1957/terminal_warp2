# Iteration 82 — target-log repair: Cactus trace, provider routing, tabs and AI credentials

## Source and evidence

- Baseline: `nexus-terminal-iteration-81-result.zip`, the exact candidate tested by the user.
- Runtime/native QA evidence: `it81run.md` (supplemental, not packaged as application source).

The log proves that local Cactus can both produce validated tips and reject a native function call at the application layer, but iteration 81 did not log the rejection reason or the subsequent provider transport. It also proves target-Mac test-scope imports and Clippy warnings that were not runnable in the packaging environment.

## Repairs

### Cactus / online fallback

- Explicit requests now log the concrete local outcome (`Validated`, `NoMatch(reason)`, or unavailable) before deciding about network escalation.
- The LLM fallback uses `request + verified platform + shell + cwd`; local macOS sessions send `macos`, not guessed Linux.
- The fixed instruction requests one runnable command as strict one-field JSON and includes platform-specific examples.
- OpenRouter uses JSON Schema when supported by the configured model; generic OpenAI-compatible endpoints remain prompt-constrained and are validated by the same local one-command parser.
- Structured command fallback is non-streaming and bounded to 5 s connect / 15 s total / 128 output tokens.
- Provider transport and Cactus parsing now have correlated turn/generation logs. `just run-ai-trace` enables exact safe payload diagnostics without ever logging API keys.

### AI settings and credentials

- Named profiles are managed as one list. Each row directly assigns itself to Main and/or Cactus; a routing summary exposes both current choices and explicit clear actions.
- AI provider keys are stored outside config in an application-local AES-256-GCM store with atomic writes and private Unix permissions. This intentionally avoids macOS Keychain prompts.
- This is basic at-rest protection, not same-user isolation. Existing iteration-81 Keychain AI secrets are not silently migrated; re-enter them once.

### Tabs

- A left press on a normal tab is handled in capture phase so the transparent macOS titlebar cannot turn it into a window drag.
- Selection is applied immediately on that captured press; it no longer depends on a later synthesized click that can be suppressed by propagation control.
- Reorder tracks the held-left-button state plus the tab-owned drag state rather than GPUI's unreliable `dragging()` bit on this AppKit/titlebar path. Empty header surfaces remain the only native `WindowControlArea::Drag` regions.

### QA-log compile/lint repair

- Restored the missing test-scope imports in `workspace.rs` and removed the obsolete selector-cycle test dependency.
- Fixed every first-party Clippy diagnostic recorded in `it81run.md`, including doc Markdown/URL formatting, clone assignments and the unused GPUI canvas context argument.
- The shell-integration warm-up deadline now logs an INFO timeout only if it actually transitioned the engine into fallback. A deadline that fires after `Ready` is DEBUG-only.

## Target-Mac diagnostic run

```bash
just run-ai-trace
```

For an explicit Ctrl+Y request that requires online fallback, a useful trace should contain, in order:

1. local Cactus result or `NoMatch(reason)`;
2. `prepared Cactus online fallback request` with platform/shell/CWD/profile/model;
3. `AI provider turn queued` / `HTTP request prepared` / `sending`;
4. HTTP status/content type and response size;
5. provider completion and Cactus parser outcome.

With `NEXUS_AI_TRACE=1`, debug lines also contain the exact fixed instruction, structured request payload and returned structured text, but never the Authorization header/API key.
