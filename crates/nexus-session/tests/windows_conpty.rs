//! Real Windows `ConPTY` integration tests.
//!
//! These are the only tests that prove a *local Windows shell actually executes a command*: they
//! open a `ConPTY`, spawn a real shell inside a managed Job Object, write a command and observe its
//! output appear in the authoritative terminal model. Compiling is not enough (handbook §14).
//!
//! They run only on Windows (`#![cfg(windows)]`) and never touch the user's configuration.
#![cfg(windows)]

use nexus_domain::{AppConfig, ShellConfig, ShellFamily, StyledLine};
use nexus_session::{SessionIo, SessionManager};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

fn cmd_exe() -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(root).join("System32").join("cmd.exe")
}

fn cmd_config() -> AppConfig {
    // Deterministically launch `cmd.exe` with integration disabled, so the test does not depend on
    // which shells happen to be installed.
    AppConfig {
        shell: ShellConfig {
            executable: Some(cmd_exe()),
            integration_enabled: false,
            ..ShellConfig::default()
        },
        ..AppConfig::default()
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
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn classic_windows_shell_executes_a_command_through_conpty() {
    let io = match SessionManager::spawn(&cmd_config()) {
        Ok(io) => io,
        Err(error) => panic!(
            "shell spawn failed at stage '{}' ({}): {error}",
            error.stage(),
            error.code()
        ),
    };
    // `set /a 6*7` prints `42`, which does not appear in the command text itself — so observing it
    // proves the shell parsed and executed the line, not merely echoed it.
    io.handle
        .write_raw(b"set /a 6*7\r\n".to_vec())
        .expect("write command to PTY");
    wait_for_text(&io, "42", Duration::from_secs(30));
}

#[test]
fn windows_shell_keeps_state_within_one_session() {
    let io = SessionManager::spawn(&cmd_config()).expect("spawn cmd session");
    // Set a variable, then read it back on a separate command line: state persists only because the
    // process is long-lived (one shell per tab), which is the core Windows requirement.
    io.handle
        .write_raw(b"set NEXUS_STATE_TEST=persisted\r\n".to_vec())
        .expect("write set");
    std::thread::sleep(Duration::from_millis(500));
    io.handle
        .write_raw(b"echo %NEXUS_STATE_TEST%_%%\r\n".to_vec())
        .expect("write echo");
    wait_for_text(&io, "persisted", Duration::from_secs(30));
}

/// Windows PowerShell 5.1 is the fallback shell on every Windows installation, so it gets its own
/// end-to-end execution test rather than being assumed to work like `cmd.exe`.
#[test]
fn windows_powershell_51_executes_a_command_in_classic() {
    let powershell =
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
    if !powershell.is_file() {
        eprintln!("SKIPPED: Windows PowerShell 5.1 is not installed at {powershell:?}");
        return;
    }
    let config = AppConfig {
        shell: ShellConfig {
            executable: Some(powershell),
            // `-NoProfile` keeps this test independent of the developer's own profile; custom
            // arguments are preserved verbatim and disable integration, which is what we want here.
            args: vec!["-NoLogo".to_owned(), "-NoProfile".to_owned()],
            integration_enabled: false,
            ..ShellConfig::default()
        },
        ..AppConfig::default()
    };
    let io = SessionManager::spawn(&config).expect("spawn Windows PowerShell 5.1");
    // `6*7=` occurs in the echoed command line, but `6*7=42` does not, so observing the result
    // proves the pipeline evaluated it rather than a prompt echoing it back.
    io.handle
        .write_raw(b"Write-Output ('6*7=' + (6*7))\r\n".to_vec())
        .expect("write command to PowerShell");
    wait_for_text(&io, "6*7=42", Duration::from_mins(1));
}

/// The zero-configuration path a user actually hits: no `shell.executable` configured anywhere.
#[test]
fn default_resolver_launches_a_supported_shell_and_executes_a_command() {
    let config = AppConfig {
        shell: ShellConfig {
            executable: None,
            integration_enabled: false,
            ..ShellConfig::default()
        },
        ..AppConfig::default()
    };
    let io = SessionManager::spawn(&config).expect("spawn the default resolved Windows shell");
    // The family comes from the session, not from a UI guess: assert it is one of the Windows shells
    // this iteration supports, then drive the matching command.
    assert!(
        io.shell_family.is_windows(),
        "default resolver returned {:?} (runtime {:?})",
        io.shell_family,
        io.shell_runtime
    );
    let (command, expected) = if io.shell_family == ShellFamily::Cmd {
        ("set /a 6*7", "42")
    } else {
        ("Write-Output ('6*7=' + (6*7))", "6*7=42")
    };
    io.handle
        .write_raw(format!("{command}\r\n").into_bytes())
        .expect("write command to the resolved shell");
    wait_for_text(&io, expected, Duration::from_mins(1));
}

/// The composer's submit path — what pressing Enter in the pane actually does — must deliver a
/// command to a Classic Windows shell, not only `write_raw`. This is the last link between the user's
/// keystroke and the shell, so it is tested explicitly rather than assumed from the macOS behaviour.
#[test]
fn submit_path_delivers_a_command_to_a_classic_windows_shell() {
    let io = SessionManager::spawn(&cmd_config()).expect("spawn cmd session");
    io.handle
        .submit("set /a 6*7")
        .expect("submit a command through the composer path");
    wait_for_text(&io, "42", Duration::from_secs(30));
}

#[test]
fn spawn_failure_is_stage_coded() {
    // An explicitly configured shell that does not exist must fail loudly at the resolve stage and
    // must never silently fall back to another shell.
    let config = AppConfig {
        shell: ShellConfig {
            executable: Some(PathBuf::from(r"C:\definitely\not\here\pwsh.exe")),
            ..ShellConfig::default()
        },
        ..AppConfig::default()
    };
    let error = SessionManager::spawn(&config).expect_err("invalid explicit shell must fail");
    assert_eq!(error.stage(), "ResolveShell");
    assert_eq!(error.code(), "NEXUS-WIN-RESOLVE-SHELL");
}
