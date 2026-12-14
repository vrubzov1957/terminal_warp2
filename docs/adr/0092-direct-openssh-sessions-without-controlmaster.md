# ADR-0092: OpenSSH sessions fall back to a direct per-pane connection

**Status:** accepted
**Date:** 2026-12-14
**Iteration:** 173
**Working document:** `docs/working/nexus-terminal-iteration-173-working.md`

## Context

Windows kept showing "OpenSSH client not found — install OpenSSH and make sure `ssh` is on PATH"
on the hosts screen while the same machine ran `ssh` from any terminal. Iteration 172 added the
inbox and stand-alone `ssh.exe` locations to the discovery list, and that test passes on the bench,
so discovery was not the failing step.

`ConnectionBroker::new` refused to start unless the discovered client reported `control_master`,
and `control_master` was hard-wired to `cfg!(unix) && multiplex_probe`. On Windows the broker
therefore always failed, the worker answered every `Capabilities` request with "SSH runtime is
unavailable", and the hosts screen formatted that as a missing client. Opening a host could not
work either: there was no broker to connect through.

Two properties are worth separating:

- *Does an OpenSSH client exist?* This is what the advisory reports.
- *Can it share one authenticated master across panes?* This is an optimisation, not a
  prerequisite for running SSH.

## Decision

1. **Discovery answers the advisory.** `ServiceCommand::Capabilities` probes the client directly
   (`discover_openssh`) when the broker could not start, so the toast names the real cause. Only an
   `unable to locate` error produces the "install OpenSSH" advice; other startup errors are shown
   as "Could not check OpenSSH".
2. **A client without multiplexing does not disable SSH.** `ConnectionBroker` records
   `multiplexed = capabilities.control_master` and keeps running when it is false. In that mode
   `direct_terminal_spec` builds the pane command itself: `ssh -tt`, no `-S`, no `BatchMode`, with
   the port, identity file, jump host, host-key policy and timeouts that the master would otherwise
   supply. Authentication happens in the pane's own terminal, which is exactly what a user typing
   `ssh` gets.
3. **The multiplexed path is unchanged.** A POSIX client that supports `ControlMaster` keeps one
   authenticated master, `BatchMode=yes`, SFTP, forwards and the askpass broker. The direct path is
   selected by capability, not by host OS.
4. **Remote files and forwards stay master-only.** Direct mode cannot reuse the pane's session, so
   SFTP, remote edits and port forwards report that they need a ControlMaster-capable client
   instead of a misleading "host is not connected".

The ephemeral Bash probe is shared: with a socket it attaches to the master, without one it runs a
direct `ssh -o BatchMode=yes host <probe>`. Password-only hosts therefore fail the probe fast and
stay in the classic terminal, while key-authenticated hosts can still use the enhanced integration.

## Alternatives

- **Keep requiring ControlMaster and only fix the toast text.** Rejected: the hosts screen would
  still be unable to open a session on Windows, which is the platform the finding came from.
- **Use `ssh -G` to claim multiplexing on Windows.** Rejected: Windows OpenSSH accepts the option
  syntax but cannot host a control socket, so the broker would wait for a socket that never
  appears.
- **Open the terminal from the CLI instead.** Rejected: it would bypass the host record, the
  connection status and the block projection the hosts screen owns.

## Consequences

- Windows hosts can open SSH panes from the hosts screen; the advisory is silent when a client is
  installed.
- SFTP, remote edit and forwards remain unavailable on such clients until a multiplexing transport
  exists; the message says so.
- The direct path is covered by `direct_session_has_no_control_socket_and_keeps_password_auth` and
  `multiplexed_session_attaches_to_the_master_socket`, plus a Windows-only broker start test.
