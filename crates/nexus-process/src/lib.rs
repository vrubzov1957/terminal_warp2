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

/// An owned Windows Job Object that contains one managed terminal session's process tree.
///
/// This is a **lifecycle mechanism, not a sandbox**: it guarantees that the shell and every
/// descendant created *inside* it are terminated together, and that they die with Nexus if it
/// crashes (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`). It does not prevent a child from starting
/// services, scheduled tasks or WMI activity that outlives ordinary process-tree assumptions, and
/// it does not restrict filesystem/network access.
///
/// The job must be attached to the child at `CreateProcessW` time through
/// `PROC_THREAD_ATTRIBUTE_JOB_LIST` (see the local `portable-pty` patch). Assigning a job *after*
/// the process has started would race the shell's own first child processes, so there is no
/// post-spawn assignment path here.
#[cfg(windows)]
pub struct ManagedJob {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

// SAFETY: a job object handle is an owned kernel handle. Every Job Object API used here is
// documented as thread-safe, and the handle is closed exactly once in `Drop`.
#[cfg(windows)]
unsafe impl Send for ManagedJob {}
#[cfg(windows)]
unsafe impl Sync for ManagedJob {}

#[cfg(windows)]
impl ManagedJob {
    /// Create an unnamed job that kills every member process when its last handle closes.
    pub fn new_kill_on_close() -> std::io::Result<std::sync::Arc<Self>> {
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };

        // SAFETY: null security attributes + a null name is the documented "unnamed job with
        // default security" request; failure returns a null handle, reported below.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let job = std::sync::Arc::new(Self { handle });
        // SAFETY: `JOBOBJECT_EXTENDED_LIMIT_INFORMATION` is a plain POD; zeroed is a valid
        // all-defaults value and we only set `LimitFlags`.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { core::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `info` is a correctly sized POD and the information class matches its type.
        let applied = unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                u32::try_from(core::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
                    .unwrap_or(u32::MAX),
            )
        };
        if applied == 0 {
            // `job` drops here and closes the handle exactly once.
            return Err(std::io::Error::last_os_error());
        }
        Ok(job)
    }

    /// Terminate every process currently in the job.
    ///
    /// A successful call is asynchronous: it does not prove the processes have already exited.
    /// The session's child wait worker confirms the exit.
    pub fn terminate(&self, exit_code: u32) -> std::io::Result<()> {
        // SAFETY: `self.handle` is a live job handle owned by this value.
        let ok = unsafe {
            windows_sys::Win32::System::JobObjects::TerminateJobObject(self.handle, exit_code)
        };
        if ok == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    /// Raw handle for `PROC_THREAD_ATTRIBUTE_JOB_LIST`. Only valid while an owning `ManagedJob`
    /// (or an `Arc` clone kept by the session) stays alive.
    #[must_use]
    pub fn as_raw_handle(&self) -> windows_sys::Win32::Foundation::HANDLE {
        self.handle
    }
}

#[cfg(windows)]
impl Drop for ManagedJob {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value and closed exactly once.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

#[cfg(windows)]
impl std::fmt::Debug for ManagedJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ManagedJob").finish_non_exhaustive()
    }
}

/// Whether a module with this file name is loaded into the **current** process.
///
/// Used by the Windows acceptance tests to prove that the terminal never loads a bare-name
/// `conpty.dll` from the working directory or `PATH` (handbook §7.2.1, test W20): the `ConPTY` host
/// runs in-process, so a sideload would show up here. The comparison is case-insensitive, matching
/// Windows file-name semantics.
///
/// An enumeration that cannot run returns `Err` instead of `Ok(false)`, so a broken check can never
/// be mistaken for evidence that nothing was loaded.
#[cfg(windows)]
pub fn module_is_loaded(module_name: &str) -> std::io::Result<bool> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, TH32CS_SNAPMODULE,
        TH32CS_SNAPMODULE32,
    };

    // SAFETY: a snapshot handle is either `INVALID_HANDLE_VALUE` or an owned handle closed below;
    // the module structures are plain PODs initialised with the documented `dwSize` before any call.
    let snapshot = unsafe {
        CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, std::process::id())
    };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error());
    }
    let mut entry: MODULEENTRY32W = unsafe { core::mem::zeroed() };
    entry.dwSize = u32::try_from(core::mem::size_of::<MODULEENTRY32W>()).unwrap_or(u32::MAX);
    let mut loaded = false;
    // SAFETY: `entry` is a correctly sized POD with `dwSize` set; both calls write into it and the
    // handle stays open until the snapshot is closed below.
    let mut has_entry = unsafe { Module32FirstW(snapshot, &raw mut entry) } != 0;
    while has_entry {
        let end = entry
            .szModule
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(entry.szModule.len());
        let name = String::from_utf16_lossy(&entry.szModule[..end]);
        if name.eq_ignore_ascii_case(module_name) {
            loaded = true;
            break;
        }
        has_entry = unsafe { Module32NextW(snapshot, &raw mut entry) } != 0;
    }
    // SAFETY: the handle came from `CreateToolhelp32Snapshot` and is closed exactly once here.
    unsafe {
        CloseHandle(snapshot);
    }
    Ok(loaded)
}

/// Identity of the running Windows release, read from the registry so it is accurate regardless of
/// application manifests (unlike the deprecated `GetVersionExW`).
#[cfg(windows)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsRelease {
    pub product_name: Option<String>,
    pub display_version: Option<String>,
    pub build: Option<u32>,
    pub arch: &'static str,
}

/// Best-effort Windows release identity. Returns `None` values for fields that cannot be read;
/// callers must treat every field as advisory.
#[cfg(windows)]
#[must_use]
pub fn windows_release() -> WindowsRelease {
    WindowsRelease {
        product_name: read_registry_string(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "ProductName",
        ),
        display_version: read_registry_string(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "DisplayVersion",
        ),
        build: read_registry_string(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "CurrentBuildNumber",
        )
        .and_then(|value| value.trim().parse::<u32>().ok()),
        arch: std::env::consts::ARCH,
    }
}

/// Read one `REG_SZ` value under `HKLM`. Returns `None` for any failure (missing key/value,
/// non-string type), never panicking.
#[cfg(windows)]
fn read_registry_string(subkey: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};

    let subkey = to_wide(subkey);
    let value = to_wide(value);
    let mut buffer = vec![0u16; 512];
    let mut size_bytes = u32::try_from(buffer.len() * core::mem::size_of::<u16>()).ok()?;
    // SAFETY: both wide strings are NUL-terminated; `buffer`/`size_bytes` describe a writable
    // region large enough for the expected value and the API updates `size_bytes` on success.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size_bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let length = (size_bytes as usize / core::mem::size_of::<u16>()).min(buffer.len());
    let end = buffer.iter().position(|&unit| unit == 0).unwrap_or(length);
    Some(String::from_utf16_lossy(&buffer[..end]))
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn managed_job_is_created_and_terminable() {
        let job = ManagedJob::new_kill_on_close().expect("create kill-on-close job");
        assert!(!job.as_raw_handle().is_null());
        job.terminate(1).expect("terminate an empty job");
    }

    #[test]
    fn module_enumeration_reports_a_known_loaded_module() {
        // Every Windows process loads kernel32; asserting on it proves the enumeration actually walks
        // the module list instead of always reporting `false`.
        assert!(module_is_loaded("kernel32.dll").expect("enumerate loaded modules"));
        assert!(!module_is_loaded("nexus-does-not-exist.dll").expect("enumerate loaded modules"));
    }

    #[test]
    fn windows_release_always_reports_an_architecture() {
        let release = windows_release();
        assert!(!release.arch.is_empty());
        // The product/release name is normally present; the build number is the field the
        // launch preflight compares against the supported baseline, so log whatever we read.
        eprintln!("windows release: {release:?}");
    }
}
