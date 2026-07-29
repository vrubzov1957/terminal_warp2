# Terminal compatibility matrix

The matrix is the MVP acceptance target. "Block" means semantic metadata is expected; "Capture" means direct terminal input/rendering is expected.

| Program / scenario | Expected mode | Acceptance condition |
|---|---|---|
| `echo`, `pwd`, `git status` | Block | exact command boundary, CWD, exit code |
| `cargo build`, `npm install`, `docker build` | Block | progress rewrites do not create duplicate final rows |
| `curl` progress meter | Block | carriage-return updates remain bounded |
| `sudo -v`, `read`, password prompts | Inline capture | keystrokes go directly to foreground process |
| Python/Node/Ruby REPL | Inline capture | interactive input and Ctrl+C work |
| `less`, `vim`, `nvim`, `htop` | Alternate screen | resize, arrows, modifiers and exit restore timeline |
| `tmux` | Alternate/classic capture | no attempt to segment nested tmux panes |
| `ssh host` | Classic/inline capture | remote shell remains usable; local block semantics may suspend |
| wide CJK and emoji | Both | cursor alignment matches terminal cell widths |
| combining marks | Both | no panics; visual placement remains stable |
| bracketed paste | Both | multiline input is not executed line-by-line |
| rapid resize | Both | no deadlock; final rows/cols reach PTY |
| `yes` / large logs | Both | bounded memory, responsive close/interrupt |
| shell killed externally | Both | pane transitions to disconnected/exited state |

## Protocol subset

Required: UTF-8, C0 controls, common ESC/CSI cursor movement, erase, SGR 16/256/true color, primary and alternate screen, bracketed paste, mouse modes needed by the embedded terminal core, OSC 0/2 title, OSC 7 CWD, OSC 8 links in authoritative surface, OSC 133 semantics.

Images (Kitty, iTerm inline images, Sixel) are outside MVP.
