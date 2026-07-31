# ADR-0021: Unified resource side panel

Status: Accepted for the MVP navigation layer.

Project Workspaces and SSH hosts share one persistent side-panel shell with explicit section tabs. The panel is a navigation and configuration surface, not a second terminal/session hierarchy. Security confirmations such as Project Workspace execution trust remain modal because they block executable behavior rather than navigation.

The Workspaces section owns registry search, explicit create/open, authoritative-config editing and local-only forget. The SSH section owns host CRUD, connection state, SFTP browsing and transfers. Section switches preserve each subsystem's runtime state.

External file drop is scoped to the visible SFTP directory target. The Workspaces section intentionally has no generic drop handler, preventing local files or folders from being confused with workspace discovery or creation.
