# ADR-0023: Git Review, Mascot and Native AI Foundation

**Status:** Accepted for iteration 21

## Decision

1. Git review uses system Git through argv-only child processes and remains read-only.
2. The Git Review snapshot/view is the future canonical approval surface for AI patches; no separate AI diff renderer is introduced.
3. The mascot is a pure projection of existing activity and has no business state or per-pane timer.
4. AI uses a native Rust runtime. The initial adapters are OpenAI Responses, OpenAI-compatible Chat Completions and Anthropic Messages.
5. API keys are stored only in the OS Keychain. **Superseded for AI provider keys by ADR 0025; SSH/MCP credential policy is unchanged.**
6. The first visible AI release is Ask/Analyze only. It has no shell execution, file writes, Git mutation, remote tools or autonomous loop.
7. Provider content and terminal output are untrusted data. Context is bounded/redacted before transmission, and remote scrollback is never included automatically.
8. Later side effects must pass typed validation, permission policy and exact user approval before reusing existing Nexus application services.

## Consequences

Git Review and mascot work without AI. Provider failures cannot affect the terminal core. The implementation establishes provider, permission and tool boundaries without prematurely shipping unsafe autonomy. Full Edit/Agent behavior, persistent thread memory and patch application require later iterations and their own acceptance checks.
