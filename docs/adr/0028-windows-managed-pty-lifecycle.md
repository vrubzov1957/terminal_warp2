# ADR 0028 — Windows terminal shells run inside a managed Job Object, and never outside one

**Status:** Accepted for iteration 137
**Date:** 2026-10-17

## Context

Iteration 137 makes local command execution work on Windows for the first time. Roughly a dozen
handbook rules collapse into one architectural question: *who owns the child process tree, and what
happens when a tab, the application or a worker in the middle of the pipeline goes away?*

On Unix the answer is already settled and must not change: the shell is started with `setsid`, its pid
doubles as its process-group id, and `SESSION`'s drop path signals the group so dev servers and other
grandchildren are reaped with the tab. On Windows there is no process group and no `SIGHUP`. The
existing `nexus-process::terminate_process_tree` walks a Toolhelp32 snapshot and calls
`TerminateProcess` per pid — best effort, racy, and it can only ever see processes that existed when
the snapshot was taken. `portable-pty 0.9.0` itself terminates only the direct child, which orphans
exactly the processes users care about (a `npm run dev` tree, a build, a language server).

Two further facts decide the mechanism:

1. **A Job Object must be attached at creation time.** `PROC_THREAD_ATTRIBUTE_JOB_LIST` in the
   `STARTUPINFOEXW` passed to `CreateProcessW` puts the new process in the job before its first
   instruction. Assigning the job after `CreateProcessW` returns races the shell's own first child
   processes (`FAILED` to contain is silent and permanent for those pids).
2. **Nexus is not a sandbox vendor.** A `KILL_ON_JOB_CLOSE` job is a lifecycle tool: it guarantees
   the tree dies with the tab and with a Nexis crash. It does not restrict the file system, the
   network, services, scheduled tasks or WMI, and it must not be described as a sandbox.

## Decisions

1. **One Job Object per session, created before the shell can execute anything.** `nexus-session`
   creates `Arc<ManagedJob>` (`KILL_ON_JOB_CLOSE`, no breakaway) *before* `spawn_command`, passes the
   raw handle through `CommandBuilder::set_managed_job_handle`, and keeps the owning `Arc` in
   `SessionControl`. Keeping the `Arc` alive is what keeps the handle valid for the child killer and
   what makes the job kill the tree when the session is dropped.
2. **No uncontained fallback, ever.** If the job cannot be created or attached — nested-job
   restrictions, EDR, host policy — the launch fails with the `ProcessContainmentUnavailable` stage
   (`NEXUS-WIN-JOB-ASSIGNMENT`). Silently launching without containment would produce exactly the
   orphaned-tree behaviour this iteration exists to remove, and would do it invisibly.
3. **Atomic attachment lives in the pinned `portable-pty` patch, not in `nexus-session`.**
   `PROC_THREAD_ATTRIBUTE_JOB_LIST` needs `STARTUPINFOEXW` construction inside the spawn path; see
   ADR 0029. `nexus-session` and `nexus-ui` therefore contain no unsafe Win32 code (handbook §19
   rule 5). All FFI stays in `nexus-process` and the patched crate.
4. **All Win32 handle ownership stays in `nexus-process`.** `ManagedJob::new_kill_on_close`,
   `terminate`, `as_raw_handle` and `Drop` (closing the handle exactly once) are the whole public
   surface. `as_raw_handle` is documented as valid only while an owning `Arc` is alive.
5. **`SessionControl::drop` performs no native teardown.** The old drop path synchronously called
   `hangup_process_group` and `ChildKiller::kill`. It now only sends a cancellation signal; on
   Windows the job's `KILL_ON_JOB_CLOSE` reaps the tree when the last handle drops, and the wait
   worker confirms the exit. Blocking native work on a drop path is how a "close tab" turns into a
   frozen UI.
6. **Every worker after spawn is started fallibly, and a failure rolls the whole session back.**
   `thread::Builder::spawn` results are converted into `SessionSpawnError::StartWorker { worker, .. }`
   (`NEXUS-WIN-WORKER-START`) instead of `.expect(...)`. Because the job is dropped on the early
   return, the shell and its descendants are terminated and no partially usable `SessionIo` escapes.
7. **The Windows release preflight warns, it does not block.** The handbook's product baseline is
   Windows 11 25H2 (build 26200)+ x64 and says an unsupported release must fail with
   `UnsupportedWindowsRelease`. This host — and most current users — run Windows 11 22H2 (22621), and
   ConPTY has existed since Windows 10 1809; a hard gate would make the feature untestable here and
   unusable for the majority of today's installs. We read and log release identity, edition, build and
   architecture, warn when the build is below the documented baseline, and launch. Flipping this to a
   hard gate later is a policy change with no structural impact, because the check is already a
   distinct stage.
8. **A successful terminate is asynchronous and is confirmed by the wait worker.** `TerminateJobObject`
   returning non-zero means "requested", not "exited". Drain/finalize waits for the child-wait worker
   and the reader, per the existing lifecycle contract.

## Consequences

- Closing a tab, force-stopping a session or crashing Nexus terminates the managed tree, including
  grandchildren, on Windows. Closing the tab is not a "kill every process the user owns" button
  inside that tree: only the job's members die, and the job contains the shell and its descendants.
- A contained child cannot escape ordinary process-tree accounting, but it *can* create a breakaway
  process if it is itself allowed to and hostile; the job is a lifecycle boundary, not a security
  boundary. GUI applications launched from inside the shell close with the tab, which users notice;
  this is documented in the packaging README and in the patch manifest.
- If a future Windows host policy blocks nested jobs, the terminal reports a precise, actionable
  stage-coded error instead of silently degrading.
- Known gap carried into iteration 138: `SessionHandle::terminate()` still calls
  `ChildKiller::kill()` directly from the calling thread rather than routing the request over the
  lifecycle lane (handbook §8.4). On Windows this is `TerminateJobObject` — a fast, asynchronous
  request — but the call site still does native work on the caller's thread, which must move to the
  supervisor lane before the UI calls it.
- Two rules from the handbook are implemented and must not be relaxed without a new ADR: shells are
  contained at `CreateProcessW` time or not launched at all, and `SessionControl::drop` never
  performs native teardown.
