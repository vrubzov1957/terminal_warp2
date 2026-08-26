//! Audited FFI boundary for the handful of POSIX process-lifecycle calls Nexus needs:
//! restoring default signal dispositions, signalling a spawned shell's whole process
//! group, and exiting without running atexit teardown. Every wrapper keeps the `unsafe`
//! block minimal and documents its invariant.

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
#[must_use]
pub fn hangup_process_group(pid: u32) -> bool {
    signal_process_group(pid, libc::SIGHUP)
}

/// Send `signal` to the process group led by `pid`.
///
/// Spawned shells are started with setsid, so their pid doubles as their process-group
/// id; signalling the group reaches grandchildren that a single-pid kill would orphan
/// (dev servers and the like). Returns whether the signal was delivered. Pids below 2 are
/// rejected: group 1 is `init`, which must never be signalled by accident.
#[must_use]
pub fn signal_process_group(pid: u32, signal: i32) -> bool {
    if pid < 2 {
        return false;
    }
    // SAFETY: `kill` takes plain integers; a negative target means "process group".
    // ESRCH/EPERM simply report an already-exited or foreign group as `false`.
    unsafe { libc::kill(-(libc::pid_t::try_from(pid).unwrap_or(0)), signal) == 0 }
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
