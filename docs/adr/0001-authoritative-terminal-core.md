# ADR-0001: One authoritative terminal core per pane

- Status: Accepted
- Date: 2026-07-29

## Decision

Each pane owns one continuous authoritative terminal state through `gpui-terminal`/Alacritty. Semantic blocks are derived records and never act as independent VT emulators.

## Consequences

Terminal modes persist correctly across commands. Alternate screen and TUI compatibility remain delegated to the mature terminal core. The semantic layer may lose metadata without corrupting the actual terminal session.
