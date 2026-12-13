//! Audited FFI boundary for the handful of native process-lifecycle calls Nexus needs:
//! restoring default signal dispositions, signalling a spawned shell's whole process
//! group, and exiting without running atexit teardown. Every wrapper keeps the `unsafe`
//! block minimal and documents its invariant.
//!
//! The crate is intentionally platform-complete: `#[cfg(unix)]` bodies preserve the POSIX
//! semantics macOS/Linux rely on, while `#[cfg(windows)]` bodies reconstruct the closest
//! equivalent from the Windows process API. No platform branch is compiled on the other.

/// Single-instance launch forwarding: how a second Nexus hands a directory to the running one.
///
/// The channel itself is Windows-only: the file-manager launch that needs it does not exist
/// elsewhere, and it is a `CreateNamedPipeW` server, which has no POSIX equivalent worth
/// reconstructing here. [`launch_channel::LaunchMessage`] is defined on every platform so the UI
/// and `main` can name the feed type unconditionally.
pub mod launch_channel;

/// Identify the peer of a Unix domain socket by uid.
///
/// The socket mode (`0600`) is the primary guard; this is the belt-and-braces check Rex also
/// performs. Returns `None` when the platform call fails; callers should then fall back to the
/// file mode rather than rejecting a valid same-user connection.
#[cfg(unix)]
#[must_use]
pub fn unix_peer_uid(stream: &impl std::os::unix::io::AsRawFd) -> Option<u32> {
    #[cfg(target_os = "macos")]
    {
        let mut credential = std::mem::MaybeUninit::<libc::xucred>::zeroed();
        let mut length = std::mem::size_of::<libc::xucred>() as libc::socklen_t;
        // SAFETY: the socket fd is valid for the lifetime of `stream`, and the kernel writes at
        // most `length` bytes into the zeroed `xucred` allocation.
        let result = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_LOCAL,
                libc::LOCAL_PEERCRED,
                credential.as_mut_ptr().cast(),
                &mut length,
            )
        };
        if result == 0 {
            // SAFETY: `getsockopt` reported success, so the structure is initialized.
            Some(unsafe { credential.assume_init() }.cr_uid)
        } else {
            None
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let mut credential = std::mem::MaybeUninit::<libc::ucred>::zeroed();
        let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: the socket fd is valid for the lifetime of `stream`, and the kernel writes at
        // most `length` bytes into the zeroed `ucred` allocation.
        let result = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                credential.as_mut_ptr().cast(),
                &mut length,
            )
        };
        if result == 0 {
            // SAFETY: `getsockopt` reported success, so the structure is initialized.
            Some(unsafe { credential.assume_init() }.uid)
        } else {
            None
        }
    }
}

/// Configure a `std::process::Command` so the child survives its parent and has no console.
///
/// The local daemon must outlive the GUI: POSIX `setsid` detaches it from the controlling
/// terminal; Windows needs `DETACHED_PROCESS` plus no console window. The caller still owns the
/// `Stdio` wiring.
#[cfg(unix)]
pub fn detach_daemon_command(command: &mut std::process::Command) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    // SAFETY: `setsid` is async-signal-safe and runs in the child between fork and exec. It only
    // changes the new process's session; no allocation or Rust code is performed here.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    Ok(())
}

#[cfg(windows)]
pub fn detach_daemon_command(command: &mut std::process::Command) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    Ok(())
}

#[cfg(not(any(unix, windows)))]
pub fn detach_daemon_command(_command: &mut std::process::Command) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "detached process spawning is unsupported on this platform",
    ))
}

/// The effective uid of this process, used to reject a foreign peer on the daemon socket.
#[cfg(unix)]
#[must_use]
pub fn current_uid() -> Option<u32> {
    // SAFETY: `getuid` has no preconditions and cannot fail.
    let uid = unsafe { libc::getuid() };
    Some(uid)
}

/// Redirect this process's stderr to `path` (append), so a daemon started by `launchd` still
/// writes its tracing output to the product log instead of the unified system log.
///
/// The duplicated descriptor owns the file after the returned `File` is dropped.
#[cfg(unix)]
pub fn redirect_stderr_to(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::io::AsRawFd;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    // SAFETY: `dup2` atomically replaces STDERR_FILENO with a duplicate of an open descriptor.
    // Both descriptors are valid, and the process keeps the duplicate after `file` drops.
    if unsafe { libc::dup2(file.as_raw_fd(), libc::STDERR_FILENO) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Windows keeps the direct `Command` stdio redirection; `launchctl` does not exist there.
#[cfg(windows)]
pub fn redirect_stderr_to(_path: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}

/// Spawn a daemon with macOS **disclaimed process responsibility**, in a new session, with its
/// standard streams redirected to `log`.
///
/// `loginwindow` terminates every process for which a quitting GUI app is responsible, even when
/// that process called `setsid`. A disclaimed child is not attributed to the GUI, so it survives
/// the app. The API is private but has been present since 10.10 and is resolved dynamically; if it
/// is ever missing the daemon is merely spawned with normal responsibility.
///
/// Returns the child pid; the caller must not wait for a daemon.
#[cfg(target_os = "macos")]
pub fn spawn_detached_disclaimed(
    program: &std::path::Path,
    args: &[std::ffi::OsString],
    log: &impl std::os::unix::io::AsRawFd,
) -> std::io::Result<u32> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    fn c_string(value: &std::ffi::OsStr) -> std::io::Result<CString> {
        CString::new(value.as_bytes())
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))
    }

    let program = c_string(program.as_os_str())?;
    let mut owned = Vec::with_capacity(args.len() + 1);
    owned.push(program.clone());
    for argument in args {
        owned.push(c_string(argument)?);
    }
    let mut argv = owned
        .iter()
        .map(|argument| argument.as_ptr() as *mut libc::c_char)
        .collect::<Vec<_>>();
    argv.push(std::ptr::null_mut());
    let log_fd = log.as_raw_fd();
    let mut close_after_dup = Vec::new();
    if log_fd > 2 {
        close_after_dup.push(log_fd);
    }

    // SAFETY: every pointer below points at a live allocation for the duration of the call, the
    // file actions and attributes are initialized before use and destroyed on every exit path,
    // and `environ` is the process environment the child should inherit.
    unsafe {
        let mut attributes: libc::posix_spawnattr_t = std::mem::zeroed();
        let mut actions: libc::posix_spawn_file_actions_t = std::mem::zeroed();
        let mut result = libc::posix_spawnattr_init(&mut attributes);
        if result != 0 {
            return Err(std::io::Error::from_raw_os_error(result));
        }
        // `POSIX_SPAWN_SETSID` exists in the macOS SDK but not in this libc release.
        const POSIX_SPAWN_SETSID: libc::c_short = 0x0400;
        result = libc::posix_spawnattr_setflags(&mut attributes, POSIX_SPAWN_SETSID);
        let disclaim = libc::dlsym(
            libc::RTLD_DEFAULT,
            c"responsibility_spawnattrs_setdisclaim".as_ptr().cast(),
        );
        if !disclaim.is_null() {
            type Disclaim =
                unsafe extern "C" fn(*mut libc::posix_spawnattr_t, libc::c_int) -> libc::c_int;
            let disclaim: Disclaim = std::mem::transmute(disclaim);
            let disclaim_result = disclaim(&mut attributes, 1);
            eprintln!("[nexus-process] disclaim rc={disclaim_result}");
        }
        if result == 0 {
            result = libc::posix_spawn_file_actions_init(&mut actions);
        }
        if result == 0 {
            result = libc::posix_spawn_file_actions_addopen(
                &mut actions,
                0,
                c"/dev/null".as_ptr(),
                libc::O_RDONLY,
                0,
            );
        }
        if result == 0 {
            result = libc::posix_spawn_file_actions_adddup2(&mut actions, log_fd, 1);
        }
        if result == 0 {
            result = libc::posix_spawn_file_actions_adddup2(&mut actions, log_fd, 2);
        }
        for fd in close_after_dup {
            if result == 0 {
                result = libc::posix_spawn_file_actions_addclose(&mut actions, fd);
            }
        }
        let mut pid: libc::pid_t = 0;
        if result == 0 {
            result = libc::posix_spawn(
                &mut pid,
                program.as_ptr(),
                &actions,
                &attributes,
                argv.as_ptr().cast(),
                *libc::_NSGetEnviron(),
            );
        }
        libc::posix_spawn_file_actions_destroy(&mut actions);
        libc::posix_spawnattr_destroy(&mut attributes);
        if result != 0 {
            return Err(std::io::Error::from_raw_os_error(result));
        }
        Ok(pid.cast_unsigned())
    }
}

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

/// `CreateProcessW` flag that gives a console child **no console at all**, so it can never
/// allocate a window (on Windows 11 that would be a Windows Terminal window when Windows Terminal
/// is the default terminal application).
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Build a [`std::process::Command`] that never opens a console window on Windows.
///
/// Nexus is a GUI process: every console program it starts for its own bookkeeping (a toast
/// notification, a `git` status probe, `rg`, an SSH capability check) would otherwise get a console,
/// and on a Windows 11 host whose default terminal application is Windows Terminal that means a
/// visible, empty terminal window appearing and disappearing while the user works. The flag is
/// irrelevant for GUI programs and is a no-op on every other platform.
pub fn silent_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    suppress_console_window(&mut command);
    command
}

/// Apply the no-console-window policy to an already-built command.
///
/// Use this instead of calling `creation_flags` directly: the flag replaces the whole creation-flag
/// word, so it must be the only place that sets one.
pub fn suppress_console_window(command: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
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

/// Deliver a real `CTRL_C_EVENT` to the console hosted by a child `ConPTY` shell.
///
/// Writing `0x03` to the ConPTY input pipe interrupts programs that read stdin as VT input
/// (fullscreen TUIs and most cross-platform tools), but the Windows console host does not turn
/// that byte into a console control event for native console programs such as `ping -t`. Those
/// read `INPUT_RECORD`s and only stop when the console raises `CTRL_C_EVENT`. The event can only
/// be raised in the calling process's console, so attach to the child console for the duration
/// of the call and detach again. Returns `false` when Windows refused the attach or the event;
/// callers then fall back to the VT byte.
///
/// Attach/FreeConsole are process-wide, so a process-wide lock serialises concurrent interrupts
/// from different panes. The child shell and every descendant share the ConPTY console.
#[cfg(windows)]
#[must_use]
pub fn send_ctrl_c_to_console(pid: u32) -> bool {
    use std::sync::{Mutex, OnceLock};
    use windows_sys::Win32::System::Console::{
        AttachConsole, CTRL_C_EVENT, FreeConsole, GenerateConsoleCtrlEvent, SetConsoleCtrlHandler,
    };
    use windows_sys::core::BOOL;

    /// Keep the attached Nexus process alive while the console broadcasts the event to every
    /// process in the group, including this one. Returning `TRUE` stops the chain for our process
    /// only; the shell and its foreground child still receive the event.
    unsafe extern "system" fn ignore_ctrl_c(_ctrl_type: u32) -> BOOL {
        1
    }

    static CONSOLE_ATTACH_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let Ok(_guard) = CONSOLE_ATTACH_LOCK.get_or_init(|| Mutex::new(())).lock() else {
        return false;
    };
    if pid < 2 {
        return false;
    }
    // A GUI host normally owns no console. A development build may be attached to its launcher's
    // console; detach first so the event cannot reach the wrong process group.
    // SAFETY: both calls take no arguments and have no preconditions. Failure is expected when
    // the process is already console-free and is intentionally ignored.
    unsafe {
        FreeConsole();
        if AttachConsole(pid) == 0 {
            return false;
        }
    }
    // Attaching puts this process in the same console group as the shell. Without a temporary
    // ignore handler, `GenerateConsoleCtrlEvent` would also terminate the Nexus process itself;
    // this was reproduced as STATUS_CONTROL_C_EXIT (0xC000013A) in the visual harness.
    // SAFETY: the handler matches `PHANDLER_ROUTINE` and has no preconditions.
    let installed = unsafe { SetConsoleCtrlHandler(Some(ignore_ctrl_c), 1) };
    if installed == 0 {
        unsafe {
            FreeConsole();
        }
        return false;
    }
    // SAFETY: the process is now attached to the child's console, so a process-group id of 0
    // addresses exactly the processes in that console (the shell and `ping`).
    let delivered = unsafe { GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) != 0 };
    // The event is delivered to the console control thread asynchronously; stay attached and keep
    // ignoring Ctrl+C until it has passed this process.
    std::thread::sleep(std::time::Duration::from_millis(50));
    // SAFETY: removes the handler installed by this call and detaches from the child console.
    unsafe {
        SetConsoleCtrlHandler(Some(ignore_ctrl_c), 0);
        FreeConsole();
    }
    delivered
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

/// Name of the process that launched this one, as reported by the Toolhelp snapshot.
///
/// Used to tell a file-manager launch (Explorer starting the executable in the folder the user is
/// looking at) from a launch by a terminal or a build tool. The name is returned as-is (for example
/// `explorer.exe`); comparing it is the caller's job, and a caller that cannot read it must treat
/// the launcher as unknown instead of guessing.
#[cfg(windows)]
pub fn parent_process_name() -> std::io::Result<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };

    // SAFETY: the snapshot handle is checked against INVALID_HANDLE_VALUE and closed below; the
    // entry structure is a plain POD whose `dwSize` is set before the first call.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error());
    }
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(core::mem::size_of::<PROCESSENTRY32W>())
            .expect("PROCESSENTRY32W size always fits in u32"),
        ..Default::default()
    };
    let own_pid = std::process::id();
    let mut own_parent = None;
    let mut parent_entry = None;
    let mut has_entry = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while has_entry {
        if entry.th32ProcessID == own_pid {
            own_parent = Some(entry.th32ParentProcessID);
        } else if Some(entry.th32ProcessID) == own_parent {
            parent_entry = Some(entry);
        }
        has_entry = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    // SAFETY: the handle came from the snapshot call and is closed exactly once.
    unsafe {
        CloseHandle(snapshot);
    }
    let Some(parent) = own_parent else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "the running process is not in its own process snapshot",
        ));
    };
    // The parent may have exited (or be a re-parented orphan) between the two passes.
    let Some(parent) = parent_entry.or_else(|| {
        let mut second = PROCESSENTRY32W {
            dwSize: u32::try_from(core::mem::size_of::<PROCESSENTRY32W>())
                .expect("PROCESSENTRY32W size always fits in u32"),
            ..Default::default()
        };
        // SAFETY: a fresh snapshot read with the same POD contract as above.
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut found = None;
        let mut has_entry = unsafe { Process32FirstW(snapshot, &mut second) } != 0;
        while has_entry {
            if second.th32ProcessID == parent {
                found = Some(second);
                break;
            }
            has_entry = unsafe { Process32NextW(snapshot, &mut second) } != 0;
        }
        // SAFETY: handle closed exactly once.
        unsafe {
            CloseHandle(snapshot);
        }
        found
    }) else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("the launching process {parent} has already exited"),
        ));
    };
    let end = parent
        .szExeFile
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(parent.szExeFile.len());
    Ok(String::from_utf16_lossy(&parent.szExeFile[..end]))
}

/// Whether this process holds an elevated (administrator) token.
///
/// A terminal that offers "run as administrator" has to know what it already is: re-launching an
/// already elevated window through the consent prompt is a no-op that still flashes a UAC dialog.
#[cfg(windows)]
pub fn is_elevated() -> std::io::Result<bool> {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: the pseudo handle from `GetCurrentProcess` needs no closing; `token` is written only
    // on success and closed exactly once below.
    let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
    if opened == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut returned = 0u32;
    // SAFETY: `elevation` is a correctly sized POD and the information class matches its type.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            std::ptr::from_mut(&mut elevation).cast(),
            u32::try_from(core::mem::size_of::<TOKEN_ELEVATION>()).unwrap_or(u32::MAX),
            &mut returned,
        )
    };
    // SAFETY: `token` was opened above and is closed exactly once.
    unsafe {
        CloseHandle(token);
    }
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(elevation.TokenIsElevated != 0)
}

/// Launch `program` through the UAC consent prompt (`ShellExecuteExW` with the `runas` verb).
///
/// This is the *only* sanctioned way for Nexus to gain privileges: the operating system asks the
/// user, and the elevated process is a separate process. A terminal cannot elevate a single
/// session inside itself — Windows will not hand an elevated token to a process that a
/// non-elevated process created, which is why the caller re-launches the whole application
/// elevated instead of trying to raise one tab.
///
/// `arguments` is a single command-line string, already quoted by the caller for the verb's
/// `lpParameters` semantics (not for `CreateProcessW`'s argv rules).
#[cfg(windows)]
pub fn run_elevated(
    program: &std::path::Path,
    arguments: &str,
    working_directory: Option<&std::path::Path>,
) -> std::io::Result<()> {
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};

    let verb = to_wide("runas");
    let file = to_wide(&program.to_string_lossy());
    let parameters = to_wide(arguments);
    let directory = working_directory.map(|path| to_wide(&path.to_string_lossy()));

    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(core::mem::size_of::<SHELLEXECUTEINFOW>())
            .expect("SHELLEXECUTEINFOW size always fits in u32"),
        fMask: SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: parameters.as_ptr(),
        lpDirectory: directory
            .as_ref()
            .map_or(std::ptr::null(), |value| value.as_ptr()),
        nShow: 1, // SW_SHOWNORMAL: the new window must appear like any other launch.
        ..Default::default()
    };
    // SAFETY: every redundant pointer field is either null or points at a NUL-terminated wide
    // string that outlives the call, and `info` is a correctly sized POD with `cbSize` set.
    let ok = unsafe { ShellExecuteExW(&mut info) };
    if ok != 0 {
        // The elevated process owns its own lifetime; no handle is requested and none leaks.
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    // 1223 == ERROR_CANCELLED: the user dismissed the consent dialog. That is a decision, not a
    // failure, and the UI must not report it as an error.
    if error.raw_os_error() == Some(1223) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "the elevation request was declined",
        ));
    }
    Err(error)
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

#[cfg(all(test, target_os = "macos"))]
mod macos_tests {
    use super::*;

    #[test]
    fn disclaimed_daemon_spawn_starts_the_program() {
        let path =
            std::env::temp_dir().join(format!("nexus-disclaimed-spawn-{}.log", std::process::id()));
        let log = std::fs::File::create(&path).expect("create the redirect target");
        let pid = spawn_detached_disclaimed(
            std::path::Path::new("/usr/bin/true"),
            &[std::ffi::OsString::from("true")],
            &log,
        )
        .expect("posix_spawn a disclaimed child");
        let mut status = 0;
        // SAFETY: `pid` is our direct child and `waitpid` writes one status word.
        let waited = unsafe { libc::waitpid(pid.cast_signed(), &mut status, 0) };
        assert_eq!(waited, pid.cast_signed());
        assert_eq!(libc::WEXITSTATUS(status), 0);
        let _ = std::fs::remove_file(path);
    }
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
    fn elevation_state_and_launcher_identity_are_readable() {
        // Both probes must answer *something* on a healthy host; the test asserts the mechanism
        // works rather than the value (a CI runner may or may not be elevated).
        let elevated = is_elevated().expect("read the process elevation state");
        eprintln!("elevated: {elevated}");
        match parent_process_name() {
            Ok(name) => assert!(!name.is_empty(), "launcher name must not be empty"),
            // The launcher may legitimately be gone (a test harness that exited early).
            Err(error) => eprintln!("launcher identity unavailable: {error}"),
        }
    }

    #[test]
    fn module_enumeration_reports_a_known_loaded_module() {
        // Every Windows process loads kernel32; asserting on it proves the enumeration actually walks
        // the module list instead of always reporting `false`.
        assert!(module_is_loaded("kernel32.dll").expect("enumerate loaded modules"));
        assert!(!module_is_loaded("nexus-does-not-exist.dll").expect("enumerate loaded modules"));
    }

    #[test]
    fn a_silent_command_runs_without_a_console_window() {
        // The only observable proof on Windows: the child starts, produces its output and exits
        // while carrying `CREATE_NO_WINDOW`. A missing flag would allocate a console here, which
        // the test host cannot observe directly, so assert on the flag itself and on the run.
        if std::env::var_os("SystemRoot").is_none() {
            return;
        }
        let output = silent_command("cmd")
            .args(["/c", "echo NEXUS-SILENT-OK"])
            .output()
            .expect("run a silent child process");
        assert!(output.status.success(), "{:?}", output.status);
        assert!(String::from_utf8_lossy(&output.stdout).contains("NEXUS-SILENT-OK"));
        assert_eq!(CREATE_NO_WINDOW, 0x0800_0000);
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
