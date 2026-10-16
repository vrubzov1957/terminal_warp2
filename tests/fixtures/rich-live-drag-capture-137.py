"""Generate the exact byte stream a real `rich.Live` program emits while the window is dragged.

Ground truth (rich 15.0.0, read from the installed source):
  * `LiveRender.position_cursor` emits CR, ERASE_IN_LINE, *((CURSOR_UP, ERASE_IN_LINE) * (height-1)),
    where `height` is the shape of the LAST render - rich installs no SIGWINCH handler.
  * `Console.size` re-reads the terminal size on every access (COLUMNS/LINES override it).
  * `Live.process_renderables` prepends `position_cursor` to every refresh.
A width change landing between two refreshes therefore leaves rich addressing its region by the
*previous* width's height - the resize race this generator reproduces byte-for-byte.

Regenerate the committed capture with

    python3 tests/fixtures/rich-live-drag-capture-137.py "$(python3 - <<'SEQ'
    print(",".join(str(w) for w in list(range(110, 46, -4)) + list(range(46, 111, 4)) for _ in (0, 1)))
    SEQ
    )" 30 > tests/fixtures/rich-live-drag-capture-real.txt

Emits one `cols rows hex` line per refresh, the same shape as
tests/fixtures/rich-live-resize-capture-real.txt, so `parse_capture_fixture` reads both.

Usage: rich-live-drag-capture-137.py <comma-separated widths> <rows>
"""
import io
import os
import sys

from rich.console import Console
from rich.live import Live
from rich.panel import Panel
from rich.text import Text

TOKEN = (
    "Buaye_Anatomiya-chelovecheskih-soobshchestv-Kak-soznanie-opredelyaet-nashe-bytie"
    ".NFqFcA.566973/"
) * 4
BODY = "OK: file-0007 " + TOKEN + "\nprogress 37%  0:00:12  edge  segment 12/48"


class Sink(io.TextIOBase):
    encoding = "utf-8"

    def __init__(self):
        self.buf = bytearray()

    def write(self, s):
        # rich emits a bare LF and relies on the tty's ONLCR to turn it into CR-LF; the real
        # capture shows CRLF on every line, so translate here to stay byte-faithful.
        self.buf += s.replace("\n", "\r\n").encode("utf-8")
        return len(s)

    def flush(self):
        pass

    def isatty(self):
        return True


def render():
    return Panel(Text(BODY), title="yt_subs_api", subtitle="edge")


def main():
    widths = [int(w) for w in sys.argv[1].split(",")]
    rows = int(sys.argv[2])
    sink = Sink()
    console = Console(file=sink, force_terminal=True, legacy_windows=False)
    os.environ["COLUMNS"] = str(widths[0])
    os.environ["LINES"] = str(rows)
    live = Live(render(), console=console, auto_refresh=False, transient=False)
    live.start(refresh=True)
    out = []
    for width in widths:
        # The drag lands before this refresh; rich picks the new size up when it renders.
        os.environ["COLUMNS"] = str(width)
        os.environ["LINES"] = str(rows)
        live.update(render(), refresh=False)
        start = len(sink.buf)
        live.refresh()
        chunk = bytes(sink.buf[start:])
        if chunk:
            out.append((width, rows, chunk))
    live.stop()
    for width, rows_, chunk in out:
        print(f"{width} {rows_} {chunk.hex()}")


if __name__ == "__main__":
    main()
