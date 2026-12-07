# Iteration 21 — Git Review, Mascot and Native AI MVP

## Scope

This iteration implements three independently degradable features:

1. A read-only Git Review surface opened from the Git dirty-count chip above the native composer.
2. A compact mascot in the global top bar, derived from existing terminal and AI activity.
3. An opt-in native Rust AI Ask/Analyze foundation with a deliberately narrow provider/runtime boundary.

The implementation follows the local-first and terminal-compatibility constraints of the existing architecture. None of the new services owns the PTY, executes Git through a shell, or mutates project files.

## Git Review

`nexus-git-review` owns system-Git process execution, parsing and immutable snapshots. Commands are argv-based, clear the inherited environment except for an allowlist, disable credential prompts/network-adjacent interaction, use bounded output readers and have hard timeouts.

The first UI release supports:

- all local changes, unstaged changes and staged changes;
- untracked text files within a configurable size cap;
- renamed, copied and binary-file metadata;
- unified hunks, old/new line numbers and no-newline markers;
- bounded word-level emphasis for adjacent removal/addition pairs;
- soft/hard line and byte limits;
- refresh, file selection, open-file and Escape close.

The service is independent of AI. AI patch proposal/review can reuse this surface in a later iteration.

## Mascot

`nexus-mascot` contains only immutable activity input, a pure priority projection and frame selection. The workspace owns one shared timer; idle/static states do not trigger repaint. Reduced Motion forces a static frame. The mascot is optional and clicking it opens the AI/activity panel.

The mascot does not own terminal, job or AI state and cannot trigger side effects by itself.

## AI foundation

`nexus-ai` is native Rust and has no sidecar. It provides:

- provider-neutral messages/events and turn cancellation;
- OpenAI Responses, OpenAI-compatible Chat Completions and Anthropic Messages adapters;
- HTTP/HTTPS endpoint validation, native-root TLS, no redirect layer, bounded response/SSE processing and total request deadlines;
- API keys stored through the OS Keychain;
- bounded local context composition with assignment-secret redaction;
- Ask mode with no automatic pane context;
- Analyze mode with minimal local CWD/Git metadata and an explicitly opt-in latest completed block;
- no automatic remote command/output context;
- permission-policy and read-only tool-registry domain foundations.

The visible MVP does not execute tools. It cannot run a command, modify a file, stage/commit Git changes, access SSH, or bypass existing application services. Edit and Agent modes remain domain placeholders for the later permission-gated implementation.

## Degradation

- Git unavailable or no repository: the terminal remains usable and the viewer reports a local error.
- AI disabled/unconfigured/offline: terminal, Git Review and mascot remain functional.
- Keychain failure: the provider request is rejected before network execution.
- Oversized diff/context: processing stops or truncates according to explicit limits rather than blocking the UI.
- Remote pane: AI receives no automatic remote scrollback or path context.

## Deferred work

- syntax-language highlighting inside diff lines;
- a fully virtualized variable-height diff list beyond the current bounded render window;
- branch-vs-base and conflict/submodule-specific cards;
- persistent AI threads and FTS5 memory;
- typed read tools connected to workspace services;
- patch proposal/apply, approval UI and Agent Actions sessions;
- command execution, loop watchdog, token/cost budgets and audit persistence;
- AI proposed/applied patch modes in Git Review.
