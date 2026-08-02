# Iteration 39 — automatic restored sessions, review scrolling and H ergonomics

Date: 2026-08-02

## Scope

This iteration starts from the iteration-38 candidate. It removes the obsolete click-to-activate lifecycle for restored local/project tabs, repairs Search Review and unified Git Review scrolling/wrapping, and implements a bounded first production slice of the H ergonomics addendum.

The implementation deliberately excludes unrestricted `/lua`, `/script` interpreter heuristics and an application auto-updater.

## Restored tab lifecycle

Open topology remains durable and process identity remains honest: archived output belongs to the previous `SessionInstanceId`, while restoration starts a new process.

- The selected restored Local or Project tab starts automatically during workspace construction.
- An inactive restored Local or Project tab stays lightweight until it becomes selected, then starts automatically without a second click.
- New, duplicated and reopened Local/Project tabs follow the same start/focus path.
- Closing a tab persists the new topology and does not affect independently running sibling sessions.
- The archived composer hit target and the “click/press Tab to activate” contract were removed.
- SSH topology remains conservative: an SSH placeholder connects when explicitly selected and still follows current host-key/authentication policy.

## Search Review and Git Review

Search Review navigation is file-scoped and retains its own left-list scroll handle. Selecting another result no longer moves the list to the top. The default sidebar is 164 px and can be narrowed/widened for the lifetime of the review surface.

Search content has one vertical scroll owner. Horizontal scrolling was removed and long source lines wrap, preventing diagonal wheel/trackpad movement.

Unified Git Review also wraps long lines and uses variable-height rows with a dedicated vertical scrollbar. Split Git Review retains fixed-height paired rows and horizontal scrolling so old/new alignment remains deterministic. A dedicated horizontal handle accepts only purely horizontal wheel deltas; vertical gestures remain owned by the virtual diff list.

## SSH ephemeral Bash integration

Enhanced SSH is explicit per host. The host editor exposes an “Enhanced Bash blocks” toggle; it defaults to off.

When enabled:

1. Nexus uses the authenticated OpenSSH ControlMaster to run a fixed, bounded Bash capability probe.
2. On success, the terminal channel starts a fixed outer Bash command.
3. Process substitution is parsed by the inner Bash, not by the account login shell.
4. The final shell is interactive and receives an ephemeral `--rcfile`.
5. The rcfile sources system/user Bash rc files, preserves the existing prompt command string, and emits OSC 7/133 plus a private versioned handshake.
6. No remote dotfile is written.

Probe or launcher preparation failure does not fail the SSH connection. Nexus logs the reason and creates a Classic SSH terminal instead. The terminal panel receives a compact integration/fallback diagnostic.

Known first-slice limits: Bash capability results are not yet persisted in the long-lived compatibility cache; complex array-form `PROMPT_COMMAND` and existing DEBUG traps require target-host matrix testing.

## Native completion

The existing asynchronous completion broker remains the owner. No Node/TypeScript runtime and no shell-completion subprocess per keystroke were added.

The embedded static pack now covers at least 25 high-value command families, including Git, Cargo, Docker, kubectl, npm/pnpm/yarn/bun, GitHub CLI, Homebrew, Go, Python/pip, Terraform, Ansible, Helm, Just, Make, jq, ripgrep, OpenSSH, rsync, systemctl and rustup.

Project-local static providers add:

- `package.json` script names through bounded JSON parsing;
- conservative Just recipes;
- conservative Make targets without invoking `make -qp` or project recipes.

Providers run on the completion worker, preserve generation/cancellation behavior and return provenance as `CompletionSource::Project`.

A pinned build-time Fig/Amazon-Q importer and remote SFTP path provider remain later hardening steps; runtime TypeScript and dynamic generators remain forbidden.

## Typed Mini-App invocation

The existing ordered `[[args]]` schema is extended rather than replaced.

New fields:

```toml
[[args]]
name = "meta"
type = "enum"
values = ["yes", "no"]
default = "yes"
flag = "--meta"
aliases = { meta-no = "no", meta-yes = "yes" }
```

The same manifest model now accepts:

- positional compatibility input;
- `--flag=value`;
- `--flag value`;
- `name=value`;
- boolean bare flags;
- only explicitly declared compact aliases.

Normalization occurs before permission preparation and before the Luau VM starts. Values are returned in manifest order, so CLI, host form, drag/drop paths, global `arg` and `host.context.arguments()` remain consistent. Unknown enum values, duplicate scalar parameters, duplicate flags/aliases and missing required values fail before execution.

No unrestricted `/lua` mode was added. A personal unrestricted script remains an ordinary shell command such as `lua script.lua`.

## Scrollback budget

Terminal configuration now carries both:

```toml
scrollback_lines = 50000
scrollback_max_estimated_mib = 64
```

The GPUI terminal receives the lower effective cap using a conservative per-logical-line estimate. Terminal cells remain owned only by the terminal grid. A cross-pane pressure/LRU manager remains a later stage; this iteration establishes the per-pane dual-budget contract without duplicating output into Blocks.

## Drag and drop

Local and Project shell panes accept external paths and insert shell-family-quoted values at the current cursor as one editor update, without submission. Mini-App forms retain typed file/directory drops. SSH uploads continue to use the existing SFTP browser/TransferService confirmation flow; the terminal pane does not introduce a hidden SCP path.

## OpenRouter preset

Settings exposes an OpenRouter preset over the existing OpenAI-compatible adapter:

- profile ID: `openrouter`;
- base URL: `https://openrouter.ai/api/v1`;
- credentials remain in the existing Keychain path;
- no new runtime, sidecar or silent provider failover.

## Validation

Dependency-free:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-33.py
python3 scripts/validate-iteration-34.py
python3 scripts/validate-iteration-35.py
python3 scripts/validate-iteration-36.py
python3 scripts/validate-iteration-37.py
python3 scripts/validate-iteration-38.py
python3 scripts/validate-iteration-39.py
```

Target macOS:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info,nexus_ssh=debug} cargo run -p nexus-app
```
