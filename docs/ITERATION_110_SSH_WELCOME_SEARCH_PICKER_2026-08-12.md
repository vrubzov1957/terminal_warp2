# Iteration 110 — SSH welcome recovery and workspace-search picker polish

## Scope

Iteration 110 continues from the iteration-109 result ZIP. `it109run.md` is the target-macOS runtime diagnostic and `curr-109-1.png` is the UI reference for the workspace-search clipping defect. The user-reported Rust exhaustiveness fix for SSH prompt-history navigation is incorporated directly.

## Runtime findings from iteration 109

The target log proves that Enhanced SSH reaches `SSH enhanced Bash integration selected` and then `bootstrap-prompt-ready` without an observable welcome payload in between. Iteration 109 correctly preserved OpenSSH connection-level `Banner` bytes, but that does not cover the common Ubuntu `Welcome to Ubuntu ...` login/PAM MOTD path. The ControlMaster is started with `-N` (no remote session), while the Bash capability probe and Enhanced launcher use explicit remote commands; sshd/PAM is therefore allowed to suppress the ordinary interactive MOTD.

## SSH welcome correction

Enhanced Remote now augments the existing capability probe with a bounded, read-only welcome source:

- honor `~/.hushlogin`;
- prefer the already-generated `/run/motd.dynamic` used by Ubuntu/Debian PAM;
- fall back to `/etc/motd`;
- never execute `/etc/update-motd.d`, `run-parts`, package hooks, or arbitrary user commands;
- keep the existing 32 KiB startup-output bound;
- preserve the existing connection-level SSH `Banner` capture and merge it with probe welcome bytes;
- transport the result through `SshTerminalSpec -> SessionCommand::startup_output -> ProjectionEngine` into the existing `Remote server welcome` startup card;
- emit payload-size diagnostics only, never welcome contents.

Classic SSH is unchanged: because it opens the ordinary interactive remote session rather than the Enhanced explicit command, its real PTY startup output remains authoritative.

## Workspace search picker presentation

`Cmd+Shift+F` result rows now use the two-line information hierarchy requested by the runtime review:

### Content match

- first line: a bounded excerpt from the matching source line, centered around the match when truncation is required;
- the matched query range receives a background highlight;
- second muted line: relative path plus `line:column`;
- source badge (`rg` / `scan`) remains separate.

### Path match

- first line: only the leaf file or directory name, not the full relative path;
- query characters are highlighted when the leaf itself carries the fuzzy/path match;
- second muted line: parent directory path; ancestor-only path matches can highlight there instead;
- source badge remains `path`.

The pure row-presentation helper owns truncation/range remapping so the renderer does not guess byte offsets after clipping.

## Picker clipping correction

The picker already materialized a stable six-row window for Workspace Search, but its list container forced `max_h(220px)` while the materialized Workspace Search rows were `6 * 48px = 288px`. The selection model could therefore move to rows 13/14 even though the last one or two materialized rows were clipped below the visible list.

The stale 220 px cap is removed. The list height is now exactly the height of the currently materialized row window; the outer overlay retains its own global maximum. This keeps keyboard navigation and visual materialization in the same geometry model.

## Compile correction

`navigate_prompt_history` now explicitly handles `(PaneKind::Ssh { .. }, None) => Vec::new()`. A missing stable SSH template cannot fall back to local/global history, and the match is exhaustive on Rust 1.97.1.

## Manual target acceptance

1. Build with the full native Rust gate set.
2. Connect to an Ubuntu Enhanced SSH host that normally shows `Welcome to Ubuntu ...` and does not have `~/.hushlogin`.
3. Confirm the target log reports non-zero `probe_welcome_bytes` / `startup_output_bytes` and the UI shows one separate `Remote server welcome` card before the first command.
4. Create `~/.hushlogin` on a test host and verify cached MOTD is not synthesized by Enhanced mode.
5. Verify a server-configured SSH `Banner` is still shown and local `Permanently added ...` diagnostics are not mislabeled as server welcome.
6. Open `Cmd+Shift+F`, search source content and verify first-line excerpt + background query highlight, with `path · line:column` below.
7. Search a filename/path and verify leaf name on the first line and parent directory below.
8. Produce at least 14 results, navigate through 13 and 14, and verify every selected row remains fully visible rather than being clipped behind the composer/footer.
