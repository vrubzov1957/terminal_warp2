# ADR-0091: Command validity follows the shell family; remote Tab mirrors the host line buffer

**Status:** accepted
**Date:** 2026-12-14
**Iteration:** 172
**Working document:** `docs/working/nexus-terminal-iteration-172-working.md`

## Context

Three remote/highlighting reports shared one question: which interpreter decides whether a word is
a command?

- PowerShell suggested `WATCH` for `w`; accepting it inserted the uppercase word and painted it red,
  while typing `watch` by hand was green and ran normally. PowerShell and cmd resolve command names
  without case; POSIX shells do not.
- On the Linux server, `hto` was green as a prefix but the exact `htop` turned white (no semantic
  span), and the same happened to `cat`. The exact curated command was treated as unverifiable
  `Unknown`, even though the curated dictionary is the only remote platform evidence the client
  has. The local machine's PATH was deliberately not authoritative, which is correct, but it left
  exact remote words unpainted.
- In enhanced SSH the composer owns the draft. The remote line editor has not received it, so
  forwarding a lone Tab would run remote completion on an empty line. Sending the draft and Tab
  works only if Nexus can read back the buffer the host completed to; otherwise the visible line
  and the composer diverge.

## Decision

1. **Case sensitivity is a property of `ShellFamily`, not of the host OS.** PowerShell and cmd
   compare command names case-insensitively for highlighting, catalog membership and dictionary
   lookups. Zsh, Bash, Fish and remote POSIX shells stay case-sensitive, including a Bash shell on
   a Windows SSH host.
2. **Completion canonicalizes the inserted command name for case-insensitive shells.** A candidate
   that came from a catalog with uppercase spelling is inserted and displayed in lowercase under
   PowerShell or cmd; a case-sensitive shell keeps the original spelling. This removes the
   `WATCH` → red sequence without discarding the catalog entry.
3. **Exact curated commands are known words on remote hosts.** A new
   `CommandValidityState::KnownDictionary` distinguishes "present in the curated remote dictionary"
   from "verified executable on this machine". It paints exact like a local executable, while
   `KnownPrefix` remains a prefix hint. The local PATH can never color a remote word, and an
   unknown remote word stays neutral rather than red.
4. **Enhanced-SSH Tab mirrors the host Readline buffer over a private marker.** The integration
   advertises `line-report`; Nexus writes one ordered sequence — line reset, draft, Tab, and a
   private report key — to the remote PTY. The remote Readline completes synchronously, then the
   report binding emits `633;Nexus;...;event=line;line=<base64>`. The projection decodes it into
   `ShellIntegrationInfo::line_report` with a monotonic generation. The UI applies it only when the
   generation advanced past the one seen at the request and the composer draft is unchanged, so a
   late or stale reply is dropped. Submissions already reset the remote line before injecting
   command bytes, so mirroring never double-types a command. The binding is installed at the first
   prompt and advertised only on Bash 4+; Bash 3.2 reports a success but loses `READLINE_LINE`, so
   it keeps the local selector. Classic/capture SSH forwards Tab as before.

## Alternatives

- **Lowercase every command everywhere.** Rejected: Bash and Zsh are case-sensitive; changing what
  the user typed would be wrong and could run a different binary.
- **Treat every dictionary word as an executable.** Rejected: the dictionary says the command
  exists on the platform, not that it is installed. `KnownDictionary` is a distinct presentation
  from `KnownExecutable`.
- **Fall back to the local PATH for remote words.** Rejected in ADR-0084 and still rejected: the
  Mac's `htop` must not color a remote `htop`.
- **Forward Tab in enhanced SSH without a read-back channel.** Rejected: the remote line editor
  completes, but the composer cannot learn the result, so the next Enter submits the old draft and
  the two surfaces disagree. The private `line` report is the missing channel; it is implemented
  now, and a shell that cannot answer it stays on the local selector.
- **Reconcile by scraping the prompt row.** Rejected: prompt text, wrapping and wide cells make the
  buffer start ambiguous, and every host renders it differently. The shell knows its own buffer.

## Consequences

- PowerShell/cmd suggestions and highlighting agree with the interpreter that will run the command.
- Remote exact commands and prefixes are visually useful without pretending to verify installation.
- Enhanced-SSH Tab runs the host's own completion and mirrors the completed buffer into the
  composer; a shell without the capability keeps the previous local selector, with no split brain.
- The line report is presentation input only: it never grants trust, never changes block metadata
  and is bounded to 8 KiB of decoded text from a verified session.
