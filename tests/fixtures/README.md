# Fixtures

Deterministic byte fixtures are generated in `crates/nexus-testkit`. Add raw fixture files here only when they cannot be represented safely in Rust source.

## Captured terminal byte streams

`*.txt` captures hold one `cols rows hex` line per PTY chunk, so a test can replay a real program's
output under changing geometry. `terminal_surface::tests::parse_capture_fixture` reads this shape.

| Capture | Producer |
| --- | --- |
| `rich-live-resize-capture.txt`, `rich-live-resize-capture-real.txt` | one resize per chunk, captured from a live `rich` run |
| `rich-live-drag-capture-real.txt` | a window drag: the width sweeps both ways while the program refreshes |

`rich-live-drag-capture-137.py` regenerates the drag capture from the installed `rich`. It drives a
real `rich.live.Live` and emits the exact bytes rich would write, translating the bare `LF` that rich
relies on the tty's `ONLCR` to turn into `CRLF`. The widths are re-read on every refresh, so the width
change lands between two of them - the race the capture exists to reproduce.
