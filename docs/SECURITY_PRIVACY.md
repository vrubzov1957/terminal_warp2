# Security and privacy architecture

## Trust boundaries

Terminal output, OSC payloads, completion descriptions, paths, Git output and shell catalog data are untrusted inputs. The application must render them as text, cap their size and avoid interpreting them as UI markup or executable code.

## Command history

History records are written only after command submission. Drafts, clipboard contents, output, incognito commands, paused history, leading-space commands under `ignore_space`, NUL/control violations and recognized secrets are not persisted. Redaction runs before SQLite. The user can clear all history or scope deletion to the current CWD/repository.

## Shell integration

The installer computes a plan and shows the exact target paths and source block before writing. Installation is a second explicit action. Writes use a same-directory temporary file, sync and atomic persist; uninstall removes only the marked block.

## Git/filesystem

Git uses `Command` with argv and a sanitized environment. Credential prompts, terminal prompts and optional locks are disabled; fetch/pull are never invoked. Filesystem scanning respects configured roots and `.gitignore`, does not follow symlink directories by default and is bounded by depth, count, deadline and cancellation.

## Diagnostics

Normal logs do not include raw command buffers, history result text, environment values, full paths or remote URLs. Debug capture must be explicit and treated as sensitive.
