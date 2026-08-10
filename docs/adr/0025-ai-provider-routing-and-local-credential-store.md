# ADR 0025 — AI provider routing, protected local credentials and Cactus diagnostics

**Status:** Accepted, 2026-08-10. This ADR supersedes ADR 0023 decision 5 **for AI provider API keys only**. SSH/MCP credential policy is unchanged.

## Context

Iteration 81 introduced named OpenRouter/OpenAI-compatible profiles and independent Main/Cactus selectors. Target testing showed three problems: assignment was awkward to understand, the online Cactus handoff was not observable enough to diagnose, and macOS Keychain prompts were undesirable for ordinary AI-provider keys.

## Decisions

1. Provider definitions remain a separate list of named profiles, but each profile exposes direct `Use for Main` and `Use for Cactus` actions and the page shows the current routing summary. `None` remains an explicit supported route for both consumers.
2. Cactus stays local-first and network fallback stays **explicit Ctrl+Y only**. The LLM request happens only after the local Cactus path yields no usable command or is unavailable.
3. The online fallback receives a bounded structured object with `request`, verified `platform`, `shell`, and `cwd`, plus a fixed instruction that asks for exactly one single-line command in `{ "command": "..." }`. OpenRouter profiles request strict JSON Schema; generic OpenAI-compatible profiles use the same prompt contract and local strict parser.
4. Normal info logs expose the whole state transition and safe metadata: local rejection reason, generation/turn id, provider profile/model/endpoint, platform/shell/CWD, request/response sizes, HTTP status/content type, timeout/failure/cancel and parser outcome. `nexus::ai_payload=debug` additionally logs the exact system instruction, structured user payload and structured provider text. Authorization headers/API keys are never logged.
5. AI provider API keys move from OS Keychain to an application-local protected credential store under `AppConfig::data_dir()/credentials`. Values are AES-256-GCM encrypted, written atomically, and on Unix the directory/file modes are restricted to `0700`/`0600`. A random per-install encryption key is stored separately from the ciphertext in the same private application-data directory.
6. The local credential store is a **convenience/basic at-rest protection**, not a replacement for OS credential isolation. A process/user that can read both files can recover the secret. This trade-off is deliberate to avoid Keychain interaction for AI providers. Portable TOML/config still never contains API keys.
7. Existing iteration-81 Keychain AI entries are not automatically read or migrated. Users re-enter provider keys once. This avoids silently reintroducing the Keychain dependency after opting out of it.

## Consequences

- Provider routing is explicit and inspectable without cycling through hidden selector states.
- A future test log can prove whether local Cactus abstained, whether an LLM request was sent, which OS/shell/CWD were sent, and why the response was accepted/rejected.
- AI secrets have weaker same-user compromise resistance than Keychain, but remain absent from plain config/logs and encrypted at rest.
- SSH and MCP continue to use their existing stronger credential mechanisms.
