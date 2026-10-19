//! Fixture-driven Windows `ConPTY` acceptance tests (handbook §14, §14.1).
//!
//! `windows_conpty.rs` proves that a *real shell* executes a command. These tests use the
//! deterministic `nexus-pty-fixture` child instead, so the properties that a real shell cannot
//! promise — an exact exit code, a footer that must survive the drain, a cursor-position reply, a
//! descendant that must die with the job — are asserted precisely rather than inferred from a
//! prompt.
//!
//! They run only on Windows (`#![cfg(windows)]`) and never touch the user's configuration.
#![cfg(windows)]

use nexus_domain::{AppConfig, ShellConfig, StyledLine};
use nexus_session::{SessionEvent, SessionIo, SessionManager};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The fixture executable built from `src/bin/nexus-pty-fixture.rs` in this same package, which is
/// why the fixture lives here and not in a separate crate (handbook §14).
fn fixture_executable() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_nexus-pty-fixture"))
}

/// A session whose "shell" is the fixture, launched in a scratch directory that always exists.
fn fixture_config(args: &[&str], cwd: &Path) -> AppConfig {
    AppConfig {
        shell: ShellConfig {
            executable: Some(fixture_executable()),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            initial_cwd: Some(cwd.to_path_buf()),
            integration_enabled: false,
            ..ShellConfig::default()
        },
        ..AppConfig::default()
    }
}

fn spawn(args: &[&str], cwd: &Path) -> SessionIo {
    match SessionManager::spawn(&fixture_config(args, cwd)) {
        Ok(io) => io,
        Err(error) => panic!(
            "fixture spawn failed at stage '{}' ({}): {error}",
            error.stage(),
            error.code()
        ),
    }
}

fn viewport_text(io: &SessionIo) -> String {
    io.terminal
        .frame_for_viewport()
        .lines
        .iter()
        .map(StyledLine::plain_text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn wait_for_text(io: &SessionIo, needle: &str, timeout: Duration) -> String {
    let deadline = Instant::now() + timeout;
    loop {
        let text = viewport_text(io);
        if text.contains(needle) {
            return text;
        }
        assert!(
            Instant::now() <= deadline,
            "timed out waiting for {needle:?} in terminal; last frame:\n{text}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Wait for the session's own child-exit notification, ignoring unrelated lifecycle events.
fn wait_for_exit(io: &SessionIo, timeout: Duration) -> Option<i32> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(SessionEvent::ChildExited(code)) =
            io.events.recv_timeout(Duration::from_millis(100))
        {
            return code;
        }
    }
    None
}

#[test]
fn footer_survives_drain_and_the_exact_exit_code_is_reported() {
    let cwd = std::env::temp_dir();
    let io = spawn(&["footer-exit", "7"], &cwd);
    // The footer is printed immediately before the process exits, so observing it proves the reader
    // drained the tail instead of dropping the last chunk on `ChildExited` (handbook §8.4, W14).
    let text = wait_for_text(&io, "FIXTURE-FOOTER", Duration::from_secs(30));
    assert!(text.contains("FIXTURE-FOOTER"), "footer lost: {text}");
    assert_eq!(
        wait_for_exit(&io, Duration::from_secs(30)),
        Some(7),
        "the fixture's exit code must reach the session as the real process exit code"
    );
}

/// True when `text` contains a cursor-position report of the exact shape `<digits>;<digits>R`.
///
/// Two prefixes are accepted because the modal renderer presents `ESC` as the caret form `^[` in the
/// viewport text, while the raw model holds the real escape byte.
fn contains_cursor_report(text: &str) -> bool {
    for prefix in ["\u{1b}[", "^[["] {
        let Some(index) = text.find(prefix) else {
            continue;
        };
        let tail = &text[index + prefix.len()..];
        let Some(end) = tail.find('R') else {
            continue;
        };
        let mut parts = tail[..end].split(';');
        if let (Some(row), Some(column), None) = (parts.next(), parts.next(), parts.next())
            && !row.is_empty()
            && !column.is_empty()
            && row.chars().all(|ch| ch.is_ascii_digit())
            && column.chars().all(|ch| ch.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

/// A cursor-position request must be answered by the authoritative terminal host, and the session
/// must stay alive while it happens (handbook §8.2, W12).
///
/// Measured on Windows 11 22621 with `flags = 0`: the host writes the reply into the `PTY` through
/// the authoritative writer (`Event::PtyWrite` → `writer.send`), and because a non-shell console
/// child stays in cooked, echoing line-input mode the reply comes back **echoed into the terminal
/// stream** rather than as a readable line on the fixture's stdin. The fixture therefore reports its
/// own read timeout, while the echoed report is the observable proof that the reply was produced and
/// delivered. Reading the reply in the child requires raw console input mode, which a real shell
/// line editor (`PSReadLine`) or a full-screen app sets for itself; the fixture cannot, because
/// `nexus-session` must stay free of Win32 FFI.
#[test]
fn terminal_host_answers_a_cursor_position_query_without_deadlock() {
    let cwd = std::env::temp_dir();
    let io = spawn(&["query"], &cwd);
    // Reaching the fixture's own timeout message proves the pipeline kept flowing in both
    // directions instead of deadlocking while the reply was pending.
    let text = wait_for_text(&io, "FIXTURE-NO-REPLY", Duration::from_secs(30));
    assert!(
        contains_cursor_report(&text),
        "the terminal host did not answer `CSI 6 n`; frame:\n{text}"
    );
    let text = wait_for_text(&io, "FIXTURE-FOOTER", Duration::from_secs(30));
    assert!(text.contains("FIXTURE-FOOTER"), "footer lost: {text}");
    assert_eq!(
        wait_for_exit(&io, Duration::from_secs(30)),
        Some(3),
        "the fixture exits 3 when it cannot read the reply in cooked input mode"
    );
}

#[test]
fn unicode_and_quotes_survive_argv_and_the_pty() {
    let cwd = std::env::temp_dir();
    // Cyrillic, an emoji and quoting metacharacters: the fixture echoes them verbatim, so any
    // mangling by the launch path, the PTY or the terminal model is visible (handbook W04).
    let payload = "Привет-ёмкость-🚀-'quoted'-$env:PATH";
    let io = spawn(&["echo", payload], &cwd);
    let text = wait_for_text(&io, "FIXTURE-ECHO:", Duration::from_secs(30));
    assert!(
        text.contains("Привет-ёмкость-🚀"),
        "UTF-8 did not survive the PTY: {text}"
    );
    assert!(
        text.contains("$env:PATH"),
        "metacharacters were rewritten: {text}"
    );
}

#[test]
fn force_stop_terminates_the_whole_job_including_descendants() {
    let scratch = std::env::temp_dir().join(format!("nexus-pty-job-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).expect("create scratch directory");
    let marker = scratch.join("grandchild-marker.txt");

    let io = spawn(&["tree", &marker.to_string_lossy()], &scratch);
    // Wait until the grandchild exists and the pid has been printed; only then is the marker's
    // three-second countdown running.
    wait_for_text(&io, "FIXTURE-TREE:", Duration::from_secs(30));

    io.handle.terminate().expect("force-stop the session");
    // Give the grandchild strictly longer than its three-second delay: if the job did not contain it,
    // it would write the marker in that window.
    std::thread::sleep(Duration::from_secs(6));
    assert!(
        !marker.exists(),
        "a descendant outlived the session: the grandchild was not contained by the job object"
    );
    let _ = std::fs::remove_dir_all(&scratch);
}
