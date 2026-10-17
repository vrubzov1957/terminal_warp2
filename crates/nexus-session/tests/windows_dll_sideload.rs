//! W20 — a `conpty.dll` planted on `PATH` or in the working directory must never be loaded.
//!
//! `portable-pty 0.9.0` preferred a bare-name `conpty.dll`, which the default DLL search order can
//! resolve from the application directory, the current working directory or any `PATH` entry — the
//! shape of a DLL-sideloading attack against a terminal whose job is to run commands inside arbitrary
//! directories. The patch resolves the `ConPTY` exports from the system `kernel32.dll` only.
//!
//! The check has to observe the *Nexus* process, because the `ConPTY` host runs in-process. It also has
//! to observe a process that started with the hostile `PATH` and working directory already in place,
//! so this file uses a two-stage design:
//!
//! 1. The outer iteration plants the decoy, then re-executes this test binary with a hostile `PATH`,
//!    the decoy directory as its working directory and an environment variable marking the inner run.
//!    The environment is set through `Command::env`, which is safe; `std::env::set_var` is `unsafe` in
//!    edition 2024 and `unsafe_code` is forbidden in this crate, and mutating the test process's own
//!    environment would race the other tests in this binary.
//! 2. The inner run asserts that the decoy is a real loadable DLL image, starts a session with that
//!    directory as its cwd, executes a command, and asserts that `conpty.dll` never appeared in the
//!    process's loaded-module list — before or after the session ran.
#![cfg(windows)]

use nexus_domain::{AppConfig, ShellConfig, StyledLine};
use nexus_session::SessionManager;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Set only in the re-executed inner run; its value is the directory holding the decoy.
const DECOY_DIR_ENV: &str = "NEXUS_W20_DECOY_DIR";
/// Fully qualified test name so the child runs exactly one test.
const TEST_NAME: &str = "loader_never_loads_a_decoy_conpty_dll";
/// COFF characteristics bit that marks an image as a DLL.
const IMAGE_FILE_DLL: u16 = 0x2000;

fn system_dll() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
        .join("System32")
        .join("version.dll")
}

/// True when `path` is a well-formed PE image that claims to be a DLL. The decoy is a copy of a system
/// DLL, and this keeps the test from silently degenerating into "a text file was never loaded".
fn is_loadable_dll_image(path: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return false;
    }
    let Ok(offset_bytes) = bytes[0x3C..0x40].try_into() else {
        return false;
    };
    let offset = u32::from_le_bytes(offset_bytes) as usize;
    if bytes.len() < offset + 24 || &bytes[offset..offset + 4] != b"PE\0\0" {
        return false;
    }
    let characteristics = u16::from_le_bytes([bytes[offset + 22], bytes[offset + 23]]);
    characteristics & IMAGE_FILE_DLL != 0
}

#[test]
fn loader_never_loads_a_decoy_conpty_dll() {
    if let Ok(decoy_dir) = std::env::var(DECOY_DIR_ENV) {
        inner_run(Path::new(&decoy_dir));
        return;
    }
    outer_run();
}

fn outer_run() {
    let source = system_dll();
    if !source.is_file() {
        eprintln!(
            "SKIPPED: no system DLL available to use as a decoy at {}",
            source.display()
        );
        return;
    }
    let decoy_dir = std::env::temp_dir().join(format!("nexus-w20-decoy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&decoy_dir);
    std::fs::create_dir_all(&decoy_dir).expect("create decoy directory");
    let decoy = decoy_dir.join("conpty.dll");
    std::fs::copy(&source, &decoy).expect("copy a real DLL as the decoy");
    assert!(
        is_loadable_dll_image(&decoy),
        "the decoy must be a real loadable DLL, otherwise this test would pass without proving anything"
    );

    let existing_path = std::env::var("PATH").unwrap_or_default();
    let hostile_path = format!("{};{existing_path}", decoy_dir.display());
    let executable = std::env::current_exe().expect("resolve the test executable");
    let status = std::process::Command::new(executable)
        .arg("--exact")
        .arg(TEST_NAME)
        .arg("--nocapture")
        .env("PATH", hostile_path)
        .env(DECOY_DIR_ENV, &decoy_dir)
        // The decoy is also the child's working directory, covering the cwd search path as well as
        // `PATH`.
        .current_dir(&decoy_dir)
        .status()
        .expect("re-execute this test binary with a hostile PATH");
    assert!(
        status.success(),
        "the sideload check failed in the re-executed process (see its output above)"
    );
    let _ = std::fs::remove_dir_all(&decoy_dir);
}

fn inner_run(decoy_dir: &Path) {
    let decoy = decoy_dir.join("conpty.dll");
    assert!(
        decoy.is_file(),
        "the decoy must exist for the check to mean anything: {}",
        decoy.display()
    );
    assert!(
        !nexus_process::module_is_loaded("conpty.dll").expect("enumerate loaded modules"),
        "the decoy was already loaded before the session started, so this run proves nothing"
    );

    let config = AppConfig {
        shell: ShellConfig {
            executable: Some(
                PathBuf::from(
                    std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()),
                )
                .join("System32")
                .join("cmd.exe"),
            ),
            initial_cwd: Some(decoy_dir.to_path_buf()),
            integration_enabled: false,
            ..ShellConfig::default()
        },
        ..AppConfig::default()
    };
    let io = SessionManager::spawn(&config).expect("spawn a session with the decoy in scope");
    io.handle
        .write_raw(b"set /a 6*7\r\n".to_vec())
        .expect("write command");
    // The session must still work: not loading the decoy must not mean ConPTY failed.
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let text = io
            .terminal
            .frame_for_viewport()
            .lines
            .iter()
            .map(StyledLine::plain_text)
            .collect::<Vec<_>>()
            .join("\n");
        if text.contains("42") {
            break;
        }
        assert!(
            Instant::now() <= deadline,
            "the session did not execute a command with the decoy in scope; frame:\n{text}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }

    assert!(
        !nexus_process::module_is_loaded("conpty.dll").expect("enumerate loaded modules"),
        "a bare-name `conpty.dll` was loaded from PATH or the working directory: DLL sideloading"
    );
}
