# ADR-0022: Editor/output interaction and Remote Edit Phase A

- Status: Accepted for MVP candidate
- Date: 2026-07-31

## Context

The terminal already owns a native command editor, semantic block projection, file/path validation, OpenSSH/SFTP services and file-backed Project Workspace environments. The remaining daily-ergonomics gap is a conservative command-validity signal plus explicit actions for URLs and source locations printed by terminal commands.

## Decision

1. Command positions are extracted by the existing local intelligence layer. The resolver understands pipelines, control operators, assignments and a bounded wrapper table. Dynamic or unsupported shell constructs remain neutral.
2. Executable catalogs are scanned outside the UI thread. Project Workspace sessions use a PATH catalog keyed by their immutable environment digest; ordinary sessions use the process PATH catalog. Alias/function/builtin names continue to come from the shell catalog.
3. Missing commands are shown through editor diagnostics. Known and unresolved commands retain normal syntax colors; unresolved and loading states are never treated as errors.
4. Output targets are typed as URI or path/location candidates. Exact OSC 8 metadata has priority over bounded text recognizers.
5. Activation requires Cmd+Click on macOS or an explicit context-menu action. Ordinary click and drag remain selection operations. Relative paths use the command block's recorded CWD.
6. Remote file targets call the existing SFTP service. Remote Edit Phase A downloads into a private application temporary directory, launches the system editor, watches stable local saves, compares a remote metadata fingerprint and uploads through the existing atomic SFTP transfer path. A remote change blocks upload and preserves the local copy.
7. The native editor Phase B and Windows/PowerShell/WSL remain separate product/architecture gates.

## Consequences

- No shell process or network request is started per keystroke.
- No second SCP transport or hidden remote shell command is introduced.
- Exact source locations can open in Zed/VS Code with structured argv, with the system handler as fallback.
- Remote Edit Phase A intentionally lacks an embedded diff/recovery-center UI; conflicts are reported and local data is retained.
- Native macOS validation remains mandatory before release.
