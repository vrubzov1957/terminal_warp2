# ADR-0102: Coding-agent state uses OSC 7501, a CLI report and a separate tab ring

**Status:** accepted
**Date:** 2026-12-19
**Iteration:** 178

## Context

Nexus Terminal needs to work with the popular coding agents (OpenCode, Claude Code, Codex, Gemini
CLI, Pi) without depending on private agent internals. Following the Rex model, an agent is a normal
PTY program that gets a skill, optional start context and a terminal protocol. The tab must show the
agent session title and live agent state without hiding the existing shell command activity dot
(running / succeeded / failed).

## Decision

1. **One snapshot field carries agent state.** `AgentStatus` (`state`, `app`, `title`, `message`,
   `kind`, `progress`, `session_id`) is added to `ProjectionSnapshot`. States are `idle`, `working`,
   `done`, `blocked`, `error`; `idle` hides the marker and does not override the title.
2. **Programs use Rex-compatible OSC 7501.** The terminal projection parser accepts
   `OSC 7501;key=value:...` with base64 UTF-8 `title` and `msg`, ignores unknown states, supports
   `state=clear` and answers `OSC 7501;?` with supported states and kinds. Prompt start clears
   transient `working`/`blocked` state; `done` stays until replaced. `OSC 7501` replies flow back to
   the PTY.
3. **Agents and hooks use `nexus agent report`.** The CLI forwards a report through the daemon
   `PaneCommand::ReportAgent` to the same projection worker and snapshot field as the PTY parser.
   `PaneInfo.agent_status` exposes the record to `nexus inspect`.
4. **CLI manages the skill and hooks.** `nexus skill setup/status/remove/show` installs the tiny
   `~/.agents/skills/nexus/SKILL.md` stub (Claude uses its own config dir) that runs
   `nexus __internal skill`; hooks are merged idempotently into `SessionStart` for Claude, Codex and
   Gemini and run `/bin/sh -c 'nexus __internal session-start --agent X 2>/dev/null || true'`.
   OpenCode gets a plugin that reports state and session title; Pi gets the skill only.
5. **Tab marker is a ring around the command dot.** The solid dot keeps the shell activity meaning.
   The agent state paints as an outer hollow ring (working accent, blocked warning, done success,
   error danger), or a ring alone when the command is idle. The agent session title replaces the
   tab primary name only while the agent is active. The horizontal title adds a left gap when a
   leading marker is visible; the vertical rail keeps its existing flex gap.

## Alternatives

- A second status dot beside the command dot: rejected — crowded narrow tabs and ambiguous which dot
  belongs to the shell or the agent.
- A private agent API or daemon plugin inside each agent: rejected — version-specific and breaks the
  Rex model; CLI + env + skill/hook + OSC works across agents.
- Replacing the command dot with the agent colour: rejected — it would erase the existing command
  running/success/failure signal.

## Consequences

- Easier: any agent or program can report state through OSC 7501 or the CLI; the same tab code works
  for all of them.
- Harder or more costly: hook files are user-owned JSON and must preserve unrelated hooks; malformed
  JSON is refused rather than overwritten. OpenCode plugin reporting depends on Node and the
  installed `nexus` binary on PATH.
- What must be maintained or verified later: hook formats of the agents can change; run
  `nexus skill status` after agent upgrades and re-run setup when a file is `outdated`.
