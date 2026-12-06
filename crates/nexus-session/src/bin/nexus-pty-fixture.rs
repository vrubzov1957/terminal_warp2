//! Deterministic PTY acceptance fixture (handbook §14).
//!
//! A green compile is not a Windows runtime pass, so the Windows acceptance tests need a child
//! process whose behaviour is exactly known: how much it writes, when it writes a footer, which
//! exit code it returns, whether it answers a terminal query and whether it leaves a descendant
//! behind. A real shell cannot provide that, so this binary is launched through the same
//! `SessionManager::spawn` path the application uses, with `shell.executable` pointed at it.
//!
//! Modes (first argument):
//!
//! | Mode | Behaviour | Exit code |
//! |---|---|---|
//! | `echo <text...>` | prints `FIXTURE-ECHO:<text...>` (UTF-8 verbatim) then the footer | 0 |
//! | `footer-exit <code>` | prints the footer, then exits with `<code>` | `<code>` |
//! | `query` | emits a cursor-position request (`CSI 6 n`) and prints the reply it receives | 0 on reply, 3 on timeout |
//! | `stream <lines>` | prints `<lines>` filler rows, then the footer | 0 |
//! | `interactive` | line loop: echoes every line, `exit <n>` terminates | 0 or `<n>` |
//! | `tree <marker>` | starts a stubborn grandchild, prints its pid, then idles for two minutes | 0 |
//! | `grandchild <marker>` | sleeps three seconds, writes `<marker>`, exits | 0 |
//!
//! The marker file is how the containment test observes a descendant: if the grandchild survives a
//! force-stop it writes the marker, so "marker absent" is proof that the whole tree died. No
//! process enumeration, privileges or third-party tooling is required.
//!
//! This binary deliberately uses only `std` and contains no platform-specific code, so it builds and
//! runs everywhere even though its `PTY` acceptance tests are Windows-only.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Printed exactly once at the end of a successful fixture run.
const FOOTER: &str = "FIXTURE-FOOTER";
/// How long `query` waits for the terminal's reply before giving up.
const QUERY_TIMEOUT: Duration = Duration::from_secs(5);
/// How long `tree` idles so the test has time to force-stop the session.
const TREE_IDLE: Duration = Duration::from_mins(2);
/// How long `grandchild` waits before writing its marker file.
const GRANDCHILD_DELAY: Duration = Duration::from_secs(3);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map_or("interactive", String::as_str);
    let rest = args.get(1..).unwrap_or_default();
    let code = match mode {
        "echo" => {
            emit(&format!("FIXTURE-ECHO:{}\n", rest.join(" ")));
            emit_footer();
            0
        }
        "footer-exit" => {
            emit_footer();
            rest.first().and_then(|arg| arg.parse().ok()).unwrap_or(0)
        }
        "query" => run_query(),
        "stream" => {
            let lines = rest.first().and_then(|arg| arg.parse().ok()).unwrap_or(50);
            run_stream(lines);
            0
        }
        "interactive" => run_interactive(),
        "tree" => {
            run_tree(rest.first());
            0
        }
        "grandchild" => {
            run_grandchild(rest.first());
            0
        }
        unknown => {
            eprintln!("nexus-pty-fixture: unknown mode '{unknown}'");
            2
        }
    };
    std::process::exit(code);
}

/// Write raw UTF-8 bytes to the console handle. `PTY` output is UTF-8, so no re-encoding is applied.
fn emit(text: &str) {
    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(text.as_bytes());
    let _ = stdout.flush();
}

fn emit_footer() {
    emit(&format!("{FOOTER}\n"));
}

/// `query`: request the cursor position and report whatever the terminal sends back.
fn run_query() -> i32 {
    let reader = stdin_reader();
    // `CSI 6 n` — Device Status Report / cursor position request.
    emit("\u{1b}[6n");
    let deadline = Instant::now() + QUERY_TIMEOUT;
    let mut reply = String::new();
    while Instant::now() < deadline {
        let seen = reader.lock().map_or_else(|_| Vec::new(), |buf| buf.clone());
        if let Some(found) = extract_cursor_report(&seen) {
            reply = found;
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    if reply.is_empty() {
        emit("FIXTURE-NO-REPLY\n");
        emit_footer();
        return 3;
    }
    emit(&format!("FIXTURE-REPLY:{reply}\n"));
    emit_footer();
    0
}

/// Find the first `<ESC>[<row>;<col>R` reply in the raw input the terminal wrote back.
fn extract_cursor_report(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let start = text.find("\u{1b}[")?;
    let tail = &text[start..];
    let end = tail.find('R')?;
    let candidate = &tail[..=end];
    if candidate.len() > 2 {
        Some(candidate.to_string())
    } else {
        None
    }
}

/// `stream`: emit a known number of filler rows followed by the footer.
fn run_stream(lines: usize) {
    for index in 0..lines {
        emit(&format!("FIXTURE-STREAM-{index:04} {}\n", "x".repeat(60)));
    }
    emit_footer();
}

/// `interactive`: echo every complete input line; `exit <n>` terminates the fixture.
fn run_interactive() -> i32 {
    let reader = stdin_reader();
    let mut consumed = 0;
    loop {
        let seen = reader.lock().map_or_else(|_| Vec::new(), |buf| buf.clone());
        if seen.len() > consumed {
            let fresh = seen[consumed..].to_vec();
            consumed = seen.len();
            for line in split_lines(&fresh) {
                let line = line.trim_matches(['\r', '\n']).trim().to_string();
                if line.is_empty() {
                    continue;
                }
                if let Some(rest) = line.strip_prefix("exit") {
                    let code = rest.trim().parse().unwrap_or(0);
                    emit_footer();
                    return code;
                }
                emit(&format!("FIXTURE-ECHO:{line}\n"));
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Split a raw input chunk on `\r` or `\n`. `PTY` input arrives as bytes from the console; the
/// trailing partial line is intentionally ignored and re-read on the next chunk.
fn split_lines(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    text.split(['\r', '\n'])
        .take(text.matches(['\r', '\n']).count())
        .map(ToString::to_string)
        .collect()
}

/// `tree`: start a grandchild that would outlive a naive single-process kill, then idle.
fn run_tree(marker: Option<&String>) {
    let Some(marker) = marker else {
        eprintln!("nexus-pty-fixture: tree requires a marker path");
        return;
    };
    let Ok(executable) = std::env::current_exe() else {
        eprintln!("nexus-pty-fixture: cannot resolve own executable");
        return;
    };
    // A plain child of this process: it inherits the job object, which is exactly what the
    // containment test needs to exercise.
    match Command::new(executable)
        .arg("grandchild")
        .arg(marker)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(child) => emit(&format!("FIXTURE-TREE:{}\n", child.id())),
        Err(error) => {
            emit(&format!("FIXTURE-TREE-ERROR:{error}\n"));
            return;
        }
    }
    thread::sleep(TREE_IDLE);
}

/// `grandchild`: the descendant whose marker file proves whether the job really terminated it.
fn run_grandchild(marker: Option<&String>) {
    let Some(marker) = marker else {
        eprintln!("nexus-pty-fixture: grandchild requires a marker path");
        return;
    };
    thread::sleep(GRANDCHILD_DELAY);
    let path = PathBuf::from(marker);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, b"grandchild survived\n");
}

/// Background reader that accumulates raw stdin into a shared buffer.
///
/// A console handle has no read timeout, so the fixture reads on a worker thread and the modes that
/// need input poll the buffer with a deadline instead of blocking forever on a wedged session.
fn stdin_reader() -> Arc<Mutex<Vec<u8>>> {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&buffer);
    thread::spawn(move || {
        let mut chunk = [0u8; 1024];
        let mut stdin = std::io::stdin();
        loop {
            match stdin.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    if let Ok(mut buffer) = sink.lock() {
                        buffer.extend_from_slice(&chunk[..read]);
                    }
                }
            }
        }
    });
    buffer
}
