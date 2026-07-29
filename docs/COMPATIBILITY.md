# Compatibility matrix

Record OS, hardware, shell, prompt framework, command and result for every run.

## Shell lifecycle

| Scenario | Expected result |
|---|---|
| clean zsh | OSC 133/7/633 detected; native prompt active |
| zsh + Oh My Zsh | existing hooks preserved; aliases/functions execute |
| zsh + Starship | prompt boundaries and CWD remain correct |
| zsh + Powerlevel10k | zero-width markers do not disturb layout |
| Bash string `PROMPT_COMMAND` | existing command preserved |
| Bash array `PROMPT_COMMAND` | integration appended once |
| integration missing/outdated | classic fallback or diagnostic; PTY remains usable |
| nested shell/SSH/tmux | outer block remains intact; private foreign marker ignored |

## Terminal/TUI

Test Vim, Neovim, tmux, less, fzf, htop, btop, lazygit, Midnight Commander, SSH, Python REPL, Node REPL and sudo. Verify keyboard routing, mouse reports, resize, application cursor mode, bracketed paste and return from alternate screen. `Ctrl+R` and `Ctrl+T` must not be intercepted in capture modes.

## Text/input

Verify ASCII, CJK, emoji, combining marks, dead keys, macOS IME composition, multiline input, heredoc, selection, undo/redo, large paste, tab switching and focus restoration.

## Stress

```bash
./scripts/stress.sh lines | target/release/nexus-terminal
./scripts/stress.sh rewrite
./scripts/stress.sh color
```

Also test `yes`, random output, rapid resize, external shell kill and closing a tab with a foreground job.
