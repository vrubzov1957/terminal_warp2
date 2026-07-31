# ADR-0020: File-backed Project Workspace Contexts

Status: Accepted for staged implementation.

A Project Workspace is identified by a stable UUID in `<project>/.nexus/workspace.toml`. The file is authoritative; the local registry is rebuildable convenience state. Workspace identity is not inferred from current shell CWD, and changing CWD does not reassign a session.

Environment is resolved before process spawn and remains immutable for that session. Executable configuration requires local trust. Startup waits for a verified prompt and uses the normal command/block lifecycle; no hidden `eval`, synthetic keystrokes or automatic crash replay is permitted.
