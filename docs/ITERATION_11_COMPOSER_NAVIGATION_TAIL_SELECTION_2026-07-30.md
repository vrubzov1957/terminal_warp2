# Iteration 11 — shell-aware composer, seamless ghost text and stable block execution

## Scope

This corrective pass uses `archive_v10.zip` as the authoritative source snapshot and addresses the runtime state shown in `current-17.png` and `current-18.png`. The PTY, semantic projection, shell integration, SSH and persistence contracts remain unchanged.

## Implemented behavior

### Composer geometry and shell syntax highlighting

- The composer now uses the existing `gpui-component` CodeEditor mode with the bundled Bash Tree-sitter highlighter. Bash is used as the conservative grammar for the common Bash/Zsh command subset; highlighting is presentation-only and never parses or executes shell code outside the editor.
- Line numbers and editor search are disabled. The existing Nexus submit/history/completion state machine remains authoritative.
- The input surface, its flex owner and the actual `Input` element now use the full available width. Height is derived only from explicit command lines and remains capped at six rows.
- The visible ghost continuation is positioned from a GPUI-shaped measurement of the actual draft using the configured terminal font and size. It no longer uses an invisible flex prefix, cannot reserve width, cannot wrap the composer and is clipped to one line.
- Accepted suggestion state remains the validated complete single-line continuation; display ellipsis is never inserted into the command buffer.

### Prompt navigation and suggestion acceptance

- Prompt key contexts no longer depend on transient `ComposerSingleLine`/`ComposerMultiLine` labels. `NexusPrompt` and `NexusPrompt && Input` own Up/Down, Tab and Right consistently.
- The physical-key route recognizes the GPUI/macOS spellings `up`, `arrowup`, `arrow_up`, `arrow-up` and corresponding Down/Right variants.
- In an empty prompt, Up selects the newest command and repeated Up moves backward; Down moves forward and restores the original draft. When Ctrl+R is open, the same arrows remain owned by the picker.
- Right Arrow accepts a current safe suggestion only when the caret is at the physical end of the draft. Otherwise it retains normal cursor movement.

### Seamless command execution and timeline anchoring

- Local `InlinePassthrough` no longer automatically replaces the entire block timeline with the classic terminal surface. Normal commands remain in the timeline while their active block streams output.
- A stable running footer shows the active command and provides explicit `Terminal input` and `Interrupt` actions. `Terminal input` expands the direct PTY capture only when interactive input is actually needed.
- SSH sessions keep direct terminal capture, and alternate-screen applications such as Vim continue to use the full terminal surface automatically.
- Submit and live tail growth use the tracked `ScrollHandle::scroll_to_bottom()` operation. The previous inferred child-index target was removed, so layout changes cannot send the viewport to the oldest block.
- Deliberate upward scrolling is still respected: live output follows only while the viewport is already near the tail.

### Timeline selection, copy and failed-command visibility

- Cross-block drag selection remains a pane-owned chronological block range after the pointer crosses a block boundary. Every selected transcript surface receives an explicit selection tint.
- `Ctrl+A`/`Cmd+A` select all retained non-hidden blocks. `Ctrl+C`, `Cmd+C`, `Ctrl+Shift+C` and the context-menu action copy the selected command/output transcript to the clipboard.
- Native character selection remains available inside one completed block. Exact partial-character endpoints spanning independent block `TextView` owners still require a future unified text-offset surface; the current cross-block adapter intentionally copies complete crossed blocks.
- Completed commands with a nonzero exit code now retain a soft red card tint and red border in history, while focused/selected styling still takes precedence.

## Architectural constraints

1. `InputState` remains the sole owner of the draft.
2. Tree-sitter highlighting is visual analysis only; the configured interactive shell remains the execution authority.
3. Timeline domain order remains oldest-to-newest. Newest-at-bottom behavior is implemented through scroll state, not by reversing block storage.
4. Full terminal capture remains mandatory for SSH, alternate-screen programs and explicit interactive input.
5. No production dependency was added.

## Native acceptance checklist

1. Type a command prefix with a long suggestion. The suffix must join the draft with the same baseline, family, size and line height, and must not affect composer height.
2. Resize the window. A long draft must use the complete available editor width and wrap only at the actual right edge.
3. Verify visible Bash/Zsh-common syntax coloring for commands, strings, options and operators without changing the submitted text.
4. In an empty prompt, navigate history with Up/Down. Open Ctrl+R and verify the arrows navigate the picker. Accept a suggestion with Tab and Right at the end of the draft.
5. Run `ls`, `git status` and another ordinary command. The block timeline and bottom execution footer must remain stable without switching to a full terminal surface.
6. Run an interactive command and choose `Terminal input`; verify direct keyboard capture. Run Vim and verify automatic alternate-screen capture.
7. Submit enough commands to scroll. New commands and live output must remain at the bottom without jumping to the oldest block.
8. Drag across multiple blocks, then copy with Ctrl+C or Cmd+C. Use Ctrl+A/Cmd+A and copy again; clipboard text must contain the chronological transcript.
9. Run a command that exits nonzero and verify the completed card keeps a muted red background and border.
