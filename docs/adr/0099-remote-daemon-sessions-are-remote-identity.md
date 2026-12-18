# ADR-0099: Remote-daemon sessions are remote by backend, and remote Tab completion is host-side

**Status:** accepted
**Date:** 2026-12-18
**Iteration:** 176
**Working document:** `docs/working/nexus-terminal-iteration-176-working.md`

## Context

A pane attached to a remote daemon looked and behaved like a local session: it was listed under
"This Mac" in the session switcher, its header showed no host, and its shell started in `/` instead
of the server home. The daemon always spawns `PaneKind::LocalShell`, so the client could not tell a
remote-owned pane from a local one after the fact. Two causes were found:

1. `new_with_command_and_backend` computed `session_start_cwd` from local fallbacks (session
   command, archived cwd, config, `NEXUS_INITIAL_CWD`, process cwd, `/`) and started the bootstrap
   thread with it *before* `new_remote_at_cwd` replaced it, so an empty remote cwd never reached
   `spawn_pane_io` and the daemon spawned the shell in `/`.
2. Every "is this remote?" check in the UI looked at `PaneKind::Ssh`, which a remote-daemon pane
   never has.

Tab completion had the same blind spot: the host-side completion protocol was gated on
`PaneKind::Ssh { Enhanced }`, so Tab in a remote-daemon pane fell into the local filesystem
selector.

## Decision

1. **The backend is the authority for remote identity.** `SessionBackend::is_remote()` marks the
   pane remote on init, on every snapshot, on attach and on restore (`snapshot.cwd_is_remote`).
   `PaneView::is_remote_session()` / `remote_host_id()` replace the `PaneKind::Ssh` checks in AI
   context, the startup card, intent-tip support, history template/prefetch and hot history.
2. **Remote panes start in the daemon's home.** Remote constructors pass
   `session_start_cwd_override` (empty for a new remote session), so the spawn spec carries an empty
   cwd and the daemon falls back to its own `HOME`.
3. **The UI groups remote sessions by host.** `tab_remote_identity` drives the remote icon and title
   for remote-daemon tabs in every strip/rail path; the pane header takes `remote` from
   `is_remote_session()` and falls back to the integration-reported `remote_platform`; the session
   switcher renders local sessions first and then remote sessions under their host rows.
4. **Remote Tab completion uses the host shell.** With a Nexus-verified integration that advertises
   `line-clear` and `line-report`, the existing host-side Readline protocol runs and the completed
   buffer is mirrored. Otherwise — classic SSH, or an integration without those capabilities — the
   raw Tab key (preceded by the line-clear sequence and the current draft) is forwarded to the
   remote PTY. A remote pane never opens the local filesystem selector.
5. **Standard integrations advertise the protocol.** The bundled bash/zsh integrations bind
   `\e\C-_` to `__nexus_report_line` (bash `bind -x` at the first prompt, zsh ZLE widget in
   `precmd`) and add `line-report` to their capability string only after the binding exists; they
   also report `platform=` (os-release ID, else lowercase `uname -s`).

## Consequences

- Wire compatibility is untouched: `PaneKind` and the spawn spec keep their shape, and the new
  capability strings are additive.
- A remote pane whose shell lacks the Nexus integration still completes, through the remote shell's
  own completion, instead of showing local paths.
- The remote helper must be rebuilt and redeployed for the new integration script to take effect,
  because the daemon embeds it.
