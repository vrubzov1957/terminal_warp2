//! Audited FFI boundary for the handful of native process-lifecycle calls Nexus needs:
//! restoring default signal dispositions, signalling a spawned shell's whole process
//! group, and exiting without running atexit teardown. Every wrapper keeps the `unsafe`
//! block minimal and documents its invariant.
//!
//! The crate is intentionally platform-complete: `#[cfg(unix)]` bodies preserve the POSIX
//! semantics macOS/Linux rely on, while `#[cfg(windows)]` bodies reconstruct the closest
//! equivalent from the Windows process API. No platform branch is compiled on the other.

/// Restore kernel-default dispositions for the given termination signals.
///
/// A launcher may start this process with `SIG_IGN` inherited (async job control does
/// exactly that) and the ignore survives exec, so a failed signal-handler installation
/// must not silently rely on whatever disposition arrived from the parent.
pub fn restore_default_dispositions(signals: &[i32]) {
    for &signo in signals {
        // SAFETY: `signal` with `SIG_DFL` only replaces the disposition of one signal;
        // it touches no memory and cannot fail in a way that matters here.
        unsafe {
            libc::signal(signo, libc::SIG_DFL);
        }
    }
}

/// Deliver SIGHUP to the process group led by `pid` — the semantic of "its terminal went
/// away". See [`signal_process_group`] for the group-id invariant.
///
/// Windows has no SIGHUP; there this terminates `pid`'s whole process tree, which is the
/// same intent (a closed terminal must not leave the spawned shell and its grandchildren
/// behind).
#[must_use]
pub fn hangup_process_group(pid: u32) -> bool {
    #[cfg(unix)]
    {
        signal_process_group(pid, libc::SIGHUP)
    }
    #[cfg(windows)]
    {
        terminate_process_tree(pid)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
        false
    }
}

/// Send `signal` to the process group led by `pid`.
///
/// Spawned shells are started with setsid, so their pid doubles as their process-group
/// id; signalling the group reaches grandchildren that a single-pid kill would orphan
/// (dev servers and the like). Returns whether the signal was delivered. Pids below 2 are
/// rejected: group 1 is `init`, which must never be signalled by accident.
///
/// Windows has neither process groups nor POSIX signals. There the call terminates `pid`
/// and every descendant it currently has (see [`terminate_process_tree`]) and the `signal`
/// value is ignored; the return value is whether any process was terminated.
#[must_use]
pub fn signal_process_group(pid: u32, signal: i32) -> bool {
    if pid < 2 {
        return false;
    }
    #[cfg(unix)]
    {
        // SAFETY: `kill` takes plain integers; a negative target means "process group".
        // ESRCH/EPERM simply report an already-exited or foreign group as `false`.
        unsafe { libc::kill(-(libc::pid_t::try_from(pid).unwrap_or(0)), signal) == 0 }
    }
    #[cfg(windows)]
    {
        let _ = signal;
        terminate_process_tree(pid)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = signal;
        false
    }
}

/// Terminate the process immediately without running atexit/dyld teardown.
///
/// Used on the termination deadline: `std::process::exit` has been observed to stall in
/// native teardown, while `_exit` lets the kernel close every fd — which still delivers
/// SIGHUP to managed PTY sessions — and cannot be blocked by destructors.
pub fn exit_immediately(code: i32) -> ! {
    // SAFETY: `_exit` is async-signal-safe and never returns.
    unsafe { libc::_exit(code) }
}

/// Install the Windows console-control handler that terminates Nexus when the launching
/// console goes away (Ctrl+C, Ctrl+Break, console close).
///
/// On Unix the equivalent is handled by the signal watchdog in `nexus-app`; on Windows
/// `signal_hook` has no signal-iterator support, so the console control handler is the
/// native mechanism. The handler returns `FALSE`, which defers to the next handler in the
/// chain — the OS default, which terminates the process. Returns whether registration
/// succeeded; a GUI process launched without a console still reports success and simply
/// never receives a control event, which is harmless.
#[cfg(windows)]
#[must_use]
pub fn install_console_termination_handler() -> bool {
    use windows_sys::Win32::Foundation::TRUE;
    use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;

    // SAFETY: `handle_console_control` is a plain `extern "system"` callback with exactly
    // the `PHANDLER_ROUTINE` signature and touches no state; registering a handler has no
    // other preconditions.
    unsafe { SetConsoleCtrlHandler(Some(handle_console_control), TRUE) != 0 }
}

/// Console control handler: log nothing here (this can run at teardown) and return `FALSE`
/// so Windows' default handler terminates the process.
#[cfg(windows)]
unsafe extern "system" fn handle_console_control(_ctrl_type: u32) -> windows_sys::core::BOOL {
    0
}

/// Terminate `pid` and every descendant currently reachable through it.
///
/// Windows lost POSIX process groups, so the group-kill semantic is reconstructed from a
/// Toolhelp process snapshot: record every `(pid, parent_pid)` pair, walk the descendant
/// tree from `pid`, and `TerminateProcess` each node. This keeps a dying session from
/// orphaning grandchildren (dev servers and the like) that the single-pid `portable-pty`
/// killer would miss. Pids below 2 are rejected for the same reason as on Unix; an empty
/// snapshot (already exited) reports `false`. All failures are non-fatal: a process that
/// exited mid-enumeration is skipped.
#[cfg(windows)]
fn terminate_process_tree(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};

    if pid < 2 {
        return false;
    }

    // SAFETY: the returned handle is checked against INVALID_HANDLE_VALUE before use and is
    // closed below; PROCESSENTRY32W is a plain POD the API fills in.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return false;
    }

    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(core::mem::size_of::<PROCESSENTRY32W>())
            .expect("PROCESSENTRY32W size always fits in u32"),
        ..Default::default()
    };

    let mut parents: Vec<(u32, u32)> = Vec::new();
    let mut has_entry = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while has_entry {
        parents.push((entry.th32ProcessID, entry.th32ParentProcessID));
        has_entry = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    // SAFETY: `snapshot` is a valid handle from CreateToolhelp32Snapshot and is not used again.
    unsafe {
        CloseHandle(snapshot);
    }

    let mut terminated = false;
    for child in collect_descendants(pid, &parents) {
        // SAFETY: OpenProcess takes a plain pid; a null result means "could not open"
        // (already exited or access denied) and is skipped.
        let process = unsafe { OpenProcess(PROCESS_TERMINATE, 0, child) };
        if process.is_null() {
            continue;
        }
        // SAFETY: `process` is a valid handle just opened with PROCESS_TERMINATE;
        // TerminateProcess does not touch memory we own.
        let ok = unsafe { TerminateProcess(process, 1) } != 0;
        // SAFETY: closing a handle we own exactly once.
        unsafe {
            CloseHandle(process);
        }
        terminated |= ok;
    }
    terminated
}

/// Return every pid reachable from `root` through the parent links in `parents`, without
/// `root` itself. The visited check makes a malformed/cyclic snapshot terminate instead of
/// looping forever.
#[cfg(windows)]
fn collect_descendants(root: u32, parents: &[(u32, u32)]) -> Vec<u32> {
    let mut descendants = Vec::new();
    let mut frontier = vec![root];
    while let Some(current) = frontier.pop() {
        for &(pid, parent) in parents {
            if parent == current && pid != root && !descendants.contains(&pid) {
                descendants.push(pid);
                frontier.push(pid);
            }
        }
    }
    descendants
}
