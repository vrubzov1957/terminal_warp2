//! Windows PowerShell shell-integration tests.
//!
//! These prove the *native prompt* contract on Windows: the managed PowerShell bootstrap installs
//! the paired `633;Nexus`/`133` markers, the projection engine verifies them against the session
//! id, and a command submitted through the composer path becomes a completed block with an exit
//! code. Compiling is not enough — before this test the Windows panes had no verified integration
//! at all and silently stayed in the classic fallback (see the iteration 138 report).
//!
//! They run only on Windows (`#![cfg(windows)]`) and never modify the user's profile: the
//! integration script lives in a generated temporary directory and is dot-sourced for one process.
#![cfg(windows)]

use nexus_domain::{
    AppConfig, BlockStatus, IntegrationTrust, InteractionMode, ProjectionSnapshot, SessionStatus,
    ShellConfig, StyledLine,
};
use nexus_session::{SessionIo, SessionManager};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

fn windows_powershell_51() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe")
}

/// The zero-configuration launch a user gets, with integration left enabled.
///
/// No custom `shell.args`: a non-empty argument list deliberately disables integration, so the
/// managed bootstrap under test is exactly the one the product selects by itself.
fn integrated_config() -> AppConfig {
    AppConfig {
        shell: ShellConfig {
            executable: Some(windows_powershell_51()),
            ..ShellConfig::default()
        },
        ..AppConfig::default()
    }
}

/// Wait for the first snapshot that satisfies `predicate`, draining intermediate snapshots.
fn wait_for_snapshot(
    io: &SessionIo,
    timeout: Duration,
    mut predicate: impl FnMut(&ProjectionSnapshot) -> bool,
) -> ProjectionSnapshot {
    let deadline = Instant::now() + timeout;
    let mut last: Option<ProjectionSnapshot> = None;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match io.snapshots.recv_timeout(remaining) {
            Ok(snapshot) => {
                if predicate(&snapshot) {
                    return snapshot;
                }
                last = Some(snapshot);
            }
            Err(error) => panic!(
                "timed out waiting for a snapshot ({error}); last seen: status={:?} mode={:?} trust={:?} shell={:?} cwd={:?} blocks={} diagnostics={:?}",
                last.as_ref().map(|snapshot| snapshot.status),
                last.as_ref().map(|snapshot| snapshot.interaction_mode),
                last.as_ref()
                    .map(|snapshot| snapshot.shell_integration.trust.clone()),
                last.as_ref()
                    .and_then(|snapshot| snapshot.shell_integration.shell.clone()),
                last.as_ref().and_then(|snapshot| snapshot.cwd.clone()),
                last.as_ref().map_or(0, |snapshot| snapshot.blocks.len()),
                last.as_ref().map(|snapshot| snapshot.diagnostics.clone()),
            ),
        }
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

fn wait_for_text(io: &SessionIo, needle: &str, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        let text = viewport_text(io);
        if text.contains(needle) {
            return;
        }
        assert!(
            Instant::now() <= deadline,
            "timed out waiting for {needle:?} in the terminal; last frame:\n{text}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn spawn_integrated_session() -> SessionIo {
    let powershell = windows_powershell_51();
    assert!(
        powershell.is_file(),
        "Windows PowerShell 5.1 is not installed at {}",
        powershell.display()
    );
    SessionManager::spawn(&integrated_config()).unwrap_or_else(|error| {
        panic!(
            "PowerShell spawn failed at stage '{}' ({}): {error}",
            error.stage(),
            error.code()
        )
    })
}

/// The handshake itself: verified trust, a native prompt and an OSC 7 working directory.
///
/// This is the assertion that failed in production — Windows panes reported `status=Ready` with
/// `interaction_mode=ClassicTerminalFallback`, which is what the interface labelled "Classic
/// terminal".
#[test]
fn windows_powershell_verifies_shell_integration_and_reports_the_cwd() {
    let io = spawn_integrated_session();
    let snapshot = wait_for_snapshot(&io, Duration::from_mins(1), |snapshot| {
        matches!(
            snapshot.shell_integration.trust,
            IntegrationTrust::NexusVerified
        ) && snapshot.interaction_mode == InteractionMode::NativePrompt
    });

    assert_eq!(snapshot.status, SessionStatus::Ready);
    assert_eq!(snapshot.interaction_mode, InteractionMode::NativePrompt);
    assert_eq!(
        snapshot.shell_integration.shell.as_deref(),
        Some("powershell"),
        "the private marker must identify the shell so the width policy is applied"
    );
    assert!(snapshot.shell_integration.session_matches);
    assert!(snapshot.shell_integration.detected);

    // OSC 7 travels through the same bootstrap: without it the pane has no cwd for new tabs,
    // block headers or the composer's path context. Asserting a *change* of directory proves the
    // file URL was parsed from the marker rather than merely echoing a value seeded at spawn.
    let directory = std::env::temp_dir().join(format!("nexus-integr-cwd-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("create probe directory");
    io.handle
        .submit(&format!(
            "Set-Location -LiteralPath '{}'",
            directory.display()
        ))
        .expect("submit Set-Location");
    let moved = wait_for_snapshot(&io, Duration::from_mins(1), |snapshot| {
        snapshot.cwd.as_deref() == Some(directory.as_path())
            && snapshot.interaction_mode == InteractionMode::NativePrompt
    });
    assert_eq!(moved.interaction_mode, InteractionMode::NativePrompt);
    let _ = std::fs::remove_dir_all(&directory);
}

/// The composer contract: Enter produces a block that runs, completes and carries its exit code.
#[test]
fn windows_powershell_completes_a_block_submitted_through_the_composer() {
    let io = spawn_integrated_session();
    wait_for_snapshot(&io, Duration::from_mins(1), |snapshot| {
        matches!(
            snapshot.shell_integration.trust,
            IntegrationTrust::NexusVerified
        ) && snapshot.interaction_mode == InteractionMode::NativePrompt
    });

    io.handle
        .submit("Write-Output ('6*7=' + (6*7))")
        .expect("submit a command through the composer path");
    wait_for_text(&io, "6*7=42", Duration::from_mins(1));

    // `command_started` intentionally switches to inline passthrough while the command runs and
    // only the next prompt marker returns to NativePrompt. Wait for that settled state, otherwise
    // the assertion races the prompt that follows the completed block.
    let completed = wait_for_snapshot(&io, Duration::from_mins(1), |snapshot| {
        snapshot.interaction_mode == InteractionMode::NativePrompt
            && snapshot
                .blocks
                .iter()
                .any(|block| block.status == BlockStatus::Completed)
    });
    let block = completed
        .blocks
        .iter()
        .find(|block| block.status == BlockStatus::Completed)
        .expect("a completed block");
    assert_eq!(block.command.trim(), "Write-Output ('6*7=' + (6*7))");
    assert_eq!(
        block.exit_code,
        Some(0),
        "the paired OSC 133 D marker carries the exit code; got {:?}",
        block.exit_code
    );
    assert!(
        !block.flags.metadata_unreliable,
        "a verified block must not be flagged unreliable: {:?}",
        block.diagnostics
    );
    assert_eq!(completed.interaction_mode, InteractionMode::NativePrompt);
}

/// A completed block must carry what the command printed, not just its exit code.
///
/// This is the assertion a screenshot cannot make: the pane renders frozen block output, so an
/// empty `output` shows a header, a blank body and a footer with a green tick.
#[test]
fn windows_powershell_block_carries_the_command_output() {
    let io = spawn_integrated_session();
    wait_for_snapshot(&io, Duration::from_mins(1), |snapshot| {
        matches!(
            snapshot.shell_integration.trust,
            IntegrationTrust::NexusVerified
        ) && snapshot.interaction_mode == InteractionMode::NativePrompt
    });

    io.handle
        .submit("1..5 | ForEach-Object { \"line-$_\" }")
        .expect("submit a command that prints five lines");
    wait_for_text(&io, "line-5", Duration::from_mins(1));

    // The block completes at the trusted `D` marker, but its rows may be materialized right after
    // it (see `markers_precede_screen_rows`), so the first completed snapshot can still be the
    // empty one. Wait for the block that actually carries output.
    let completed = wait_for_snapshot(&io, Duration::from_mins(1), |snapshot| {
        snapshot
            .blocks
            .iter()
            .any(|block| block.status == BlockStatus::Completed && !block.plain_output().is_empty())
    });
    let block = completed
        .blocks
        .iter()
        .find(|block| block.status == BlockStatus::Completed)
        .expect("a completed block");
    let output = block.plain_output();
    for line in ["line-1", "line-2", "line-3", "line-4", "line-5"] {
        assert!(
            output.contains(line),
            "the block output must contain what the command printed; got {output:?} (\
             total_lines={}, start_line={}, lines={}, diagnostics={:?})",
            block.output_total_lines,
            block.output_start_line,
            block.output.len(),
            block.diagnostics,
        );
    }
    // The shell's next prompt is not part of the block's output: ConPTY draws it on the row under
    // the cursor, and the completion freeze excludes exactly that row.
    assert!(
        !output.contains("PS "),
        "the frozen output must not include the next prompt row: {output:?}"
    );
}

/// One-line output must not swallow the next prompt.
///
/// The five-line test above covers multi-line bodies with an obvious cursor mismatch. A single
/// `Write-Output` line is the reported regression: `ConPTY` delivers the OSC 133 markers ahead of
/// the screen rows, and the old clamp could keep the prompt row when the cursor column happened
/// to match the marker cell count. Repeating the command in the same pane proves the anchor stays
/// correct after the first completion.
#[test]
fn windows_powershell_one_line_output_never_leaks_the_next_prompt() {
    let io = spawn_integrated_session();
    wait_for_snapshot(&io, Duration::from_mins(1), |snapshot| {
        matches!(
            snapshot.shell_integration.trust,
            IntegrationTrust::NexusVerified
        ) && snapshot.interaction_mode == InteractionMode::NativePrompt
    });

    for round in 0..5 {
        let token = format!("one-line-{round}");
        let command = format!("Write-Output '{token}'");
        io.handle
            .submit(&command)
            .expect("submit a one-line command through the composer path");
        wait_for_text(&io, &token, Duration::from_mins(1));

        let completed = wait_for_snapshot(&io, Duration::from_mins(1), |snapshot| {
            snapshot.blocks.iter().any(|block| {
                block.status == BlockStatus::Completed
                    && block.command.contains(&token)
                    && block.plain_output().contains(&token)
            })
        });
        let block = completed
            .blocks
            .iter()
            .rev()
            .find(|block| {
                block.status == BlockStatus::Completed
                    && block.command.contains(&token)
                    && block.plain_output().contains(&token)
            })
            .expect("the completed block for this round");
        let output = block.plain_output();
        assert!(
            !output.contains("PS "),
            "round {round}: the frozen block must not include the next prompt row: {output:?}"
        );
        assert!(
            output.contains(&token),
            "round {round}: the block must carry its one-line output; got {output:?}"
        );
        assert_eq!(
            completed.interaction_mode,
            InteractionMode::NativePrompt,
            "round {round}: the shell must be back at its prompt"
        );
    }
}

/// Integration off stays a working terminal: the classic fallback is still the designed path for
/// `cmd.exe` and for an explicitly configured shell.
#[test]
fn windows_powershell_without_integration_stays_classic_and_still_executes() {
    let config = AppConfig {
        shell: ShellConfig {
            executable: Some(windows_powershell_51()),
            integration_enabled: false,
            ..ShellConfig::default()
        },
        ..AppConfig::default()
    };
    let io = SessionManager::spawn(&config).expect("spawn PowerShell without integration");
    io.handle
        .write_raw(b"Write-Output ('6*7=' + (6*7))\r\n".to_vec())
        .expect("write command");
    wait_for_text(&io, "6*7=42", Duration::from_mins(1));
}
