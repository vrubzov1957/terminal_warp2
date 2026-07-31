# ADR-0019: File-backed Infrastructure Host Inventory

Status: Accepted for staged implementation.

SSH host definitions are owned by a user-selected Infrastructure Workspace and stored as individual TOML files. Runtime SQLite is not authoritative configuration; it stores usage, migration and rebuildable index data only. Device-local credential references remain outside the workspace.

Active SSH sessions retain the immutable resolved profile used when they were opened. A file edit affects only later connections or an explicit reconnect. UI edits use atomic replacement, and invalid or conflicted files are non-executable.
