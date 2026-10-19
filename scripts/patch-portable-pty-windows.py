#!/usr/bin/env python3
"""Apply the narrow Nexus Windows patch to a materialized portable-pty 0.9.0 source tree.

The patch is deliberately small and anchored: every edit asserts that the exact upstream text it
expects is present, so a changed upstream source fails loudly instead of being "patched" into an
unknown state. All additions are `#[cfg(windows)]`, so applying the patch on macOS/Linux is a
behaviour-preserving no-op.

Changes (see patches/portable-pty-0.9.0-manifest.md):

1. `load_conpty()` uses the inbox kernel32 ConPTY exports only; the bare-name `conpty.dll`
   sideload preference is removed.
2. `PsuedoCon::new` creates the pseudoconsole with `flags = 0`.
3. `CommandBuilder` carries an optional Job Object handle.
4. `ProcThreadAttributeList` supports two attributes and attaches `PROC_THREAD_ATTRIBUTE_JOB_LIST`.
5. `CreateProcessW` creates the child inside the job atomically; `WinChild`/`WinChildKiller`
   remember the handle.
6. `TerminateProcess` result handling is corrected in `do_kill` and `WinChildKiller::kill` (the
   published 0.9.0 inverted the success test), `.ok()` swallowing is removed, and managed kills use
   `TerminateJobObject`.
7. The `jobapi2` winapi feature is enabled.
"""

from __future__ import annotations

import sys
from pathlib import Path


def die(message: str) -> "NoReturn":  # type: ignore[name-defined]
    print(f"[patch-portable-pty-windows] {message}", file=sys.stderr)
    raise SystemExit(2)


def read(root: Path, relative: str) -> str:
    path = root / relative
    if not path.is_file():
        die(f"expected source file is missing: {relative}")
    # `newline=""` keeps the upstream newline style instead of normalising it to `\n`.
    with path.open("r", encoding="utf-8", newline="") as handle:
        return handle.read()


def write(root: Path, relative: str, content: str) -> None:
    # `newline=""` disables universal-newline translation. Without it, Windows Python rewrites
    # every `\n` as `\r\n`, which changes lines the patch never touched and turns a ~110-line
    # semantic patch into a whole-file rewrite that cannot be applied to the LF upstream source.
    with (root / relative).open("w", encoding="utf-8", newline="") as handle:
        handle.write(content)


def replace_once(text: str, old: str, new: str, label: str) -> str:
    count = text.count(old)
    if count != 1:
        die(f"anchor '{label}' matched {count} times (expected exactly 1)")
    return text.replace(old, new, 1)


def main() -> None:
    if len(sys.argv) != 2:
        die("usage: patch-portable-pty-windows.py <portable-pty-source-dir>")
    root = Path(sys.argv[1])
    if not (root / "Cargo.toml").is_file():
        die(f"not a portable-pty source tree: {root}")

    # --- Cargo.toml: enable the winapi jobapi2 module (TerminateJobObject) ------------------
    manifest = read(root, "Cargo.toml")
    manifest = replace_once(
        manifest,
        '    "namedpipeapi",\n    "synchapi",\n]',
        '    "namedpipeapi",\n    "synchapi",\n    "jobapi2",\n]',
        "Cargo.toml winapi features",
    )
    write(root, "Cargo.toml", manifest)

    # --- src/cmdbuilder.rs -----------------------------------------------------------------
    cmdbuilder = read(root, "src/cmdbuilder.rs")
    cmdbuilder = replace_once(
        cmdbuilder,
        "    #[cfg(unix)]\n    pub(crate) umask: Option<libc::mode_t>,\n    controlling_tty: bool,\n}",
        "    #[cfg(unix)]\n    pub(crate) umask: Option<libc::mode_t>,\n    controlling_tty: bool,\n"
        "    // Nexus: optional Windows Job Object handle attached at CreateProcessW time.\n"
        "    #[cfg(windows)]\n    pub(crate) managed_job_handle: Option<isize>,\n}",
        "CommandBuilder struct field",
    )
    marker = "            controlling_tty: true,\n        }"
    if cmdbuilder.count(marker) != 3:
        die(f"expected 3 CommandBuilder constructors, found {cmdbuilder.count(marker)}")
    cmdbuilder = cmdbuilder.replace(
        marker,
        "            controlling_tty: true,\n"
        "            #[cfg(windows)]\n            managed_job_handle: None,\n        }",
    )
    cmdbuilder = replace_once(
        cmdbuilder,
        "#[cfg(unix)]\nimpl CommandBuilder {",
        "#[cfg(windows)]\nimpl CommandBuilder {\n"
        "    /// Attach a Windows Job Object handle so the spawned process is created inside the job\n"
        "    /// atomically via `PROC_THREAD_ATTRIBUTE_JOB_LIST`. The caller must keep the owning job\n"
        "    /// handle alive for at least the duration of `spawn_command`.\n"
        "    pub fn set_managed_job_handle(&mut self, handle: isize) {\n"
        "        self.managed_job_handle = Some(handle);\n"
        "    }\n\n"
        "    /// The attached Job Object handle, if any.\n"
        "    pub fn managed_job_handle(&self) -> Option<isize> {\n"
        "        self.managed_job_handle\n"
        "    }\n"
        "}\n\n"
        "#[cfg(unix)]\nimpl CommandBuilder {",
        "CommandBuilder windows impl",
    )
    write(root, "src/cmdbuilder.rs", cmdbuilder)

    # --- src/win/procthreadattr.rs ---------------------------------------------------------
    attr = read(root, "src/win/procthreadattr.rs")
    attr = replace_once(
        attr,
        "const PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE: usize = 0x00020016;",
        "const PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE: usize = 0x00020016;\n"
        "// ProcThreadAttributeValue(13, FALSE, TRUE, FALSE) == 0x0002000D\n"
        "const PROC_THREAD_ATTRIBUTE_JOB_LIST: usize = 0x0002000D;",
        "JOB_LIST constant",
    )
    attr = replace_once(
        attr,
        "pub struct ProcThreadAttributeList {\n    data: Vec<u8>,\n}",
        "pub struct ProcThreadAttributeList {\n    data: Vec<u8>,\n"
        "    // The JOB_LIST attribute stores a *pointer* to a HANDLE. Keep the value in the struct so\n"
        "    // the pointer stays valid until CreateProcessW returns.\n"
        "    job_handle: Option<HPCON>,\n}",
        "ProcThreadAttributeList field",
    )
    attr = replace_once(attr, "Ok(Self { data })", "Ok(Self { data, job_handle: None })", "ProcThreadAttributeList ctor")
    attr = replace_once(
        attr,
        "                ptr::null_mut(),\n                ptr::null_mut(),\n"
        "            )\n        };\n        ensure!(\n            res != 0,\n"
        '            "UpdateProcThreadAttribute failed: {}",\n            IoError::last_os_error()\n'
        "        );\n        Ok(())\n    }\n}",
        "                ptr::null_mut(),\n                ptr::null_mut(),\n"
        "            )\n        };\n        ensure!(\n            res != 0,\n"
        '            "UpdateProcThreadAttribute failed: {}",\n            IoError::last_os_error()\n'
        "        );\n        Ok(())\n    }\n\n"
        "    /// Attach a Job Object handle via `PROC_THREAD_ATTRIBUTE_JOB_LIST`.\n"
        "    pub fn set_job(&mut self, job: HPCON) -> Result<(), Error> {\n"
        "        self.job_handle = Some(job);\n"
        "        let value_ptr = self.job_handle.as_ref().expect(\"just stored\")\n"
        "            as *const HPCON as *mut _;\n"
        "        let res = unsafe {\n"
        "            UpdateProcThreadAttribute(\n"
        "                self.as_mut_ptr(),\n"
        "                0,\n"
        "                PROC_THREAD_ATTRIBUTE_JOB_LIST,\n"
        "                value_ptr,\n"
        "                mem::size_of::<HPCON>(),\n"
        "                ptr::null_mut(),\n"
        "                ptr::null_mut(),\n"
        "            )\n"
        "        };\n"
        "        ensure!(\n"
        "            res != 0,\n"
        '            "UpdateProcThreadAttribute(job list) failed: {}",\n'
        "            IoError::last_os_error()\n"
        "        );\n        Ok(())\n    }\n}",
        "ProcThreadAttributeList set_job",
    )
    write(root, "src/win/procthreadattr.rs", attr)

    # --- src/win/psuedocon.rs --------------------------------------------------------------
    con = read(root, "src/win/psuedocon.rs")
    con = replace_once(
        con,
        "pub const PSUEDOCONSOLE_INHERIT_CURSOR: DWORD = 0x1;\n"
        "pub const PSEUDOCONSOLE_RESIZE_QUIRK: DWORD = 0x2;\n"
        "pub const PSEUDOCONSOLE_WIN32_INPUT_MODE: DWORD = 0x4;",
        "#[allow(dead_code)]\npub const PSUEDOCONSOLE_INHERIT_CURSOR: DWORD = 0x1;\n"
        "#[allow(dead_code)]\npub const PSEUDOCONSOLE_RESIZE_QUIRK: DWORD = 0x2;\n"
        "#[allow(dead_code)]\npub const PSEUDOCONSOLE_WIN32_INPUT_MODE: DWORD = 0x4;",
        "psuedocon flags constants",
    )
    con = replace_once(
        con,
        "    // We prefer to use a sideloaded conpty.dll and openconsole.exe host deployed\n"
        "    // alongside the application.  We check for this after checking for kernel\n"
        "    // support so that we don't try to proceed and do something crazy.\n"
        "    if let Ok(sideloaded) = ConPtyFuncs::open(Path::new(\"conpty.dll\")) {\n"
        "        sideloaded\n"
        "    } else {\n"
        "        kernel\n"
        "    }\n",
        "    // Nexus uses the inbox ConPTY API only. kernel32.dll is a known DLL and is always\n"
        "    // already loaded, so this resolves the system exports without searching the DLL search\n"
        "    // path. We deliberately never load a bare-name `conpty.dll`, which could pick up a\n"
        "    // sideloaded or version-mismatched runtime from the application directory, the current\n"
        "    // directory or PATH.\n"
        "    kernel\n",
        "load_conpty sideload removal",
    )
    con = replace_once(
        con,
        "    let kernel = ConPtyFuncs::open(Path::new(\"kernel32.dll\")).expect(\n"
        '        "this system does not support conpty.  Windows 10 October 2018 or newer is required",\n'
        "    );",
        "    let kernel = ConPtyFuncs::open(Path::new(\"kernel32.dll\")).expect(\n"
        '        "this system does not support conpty. Windows 10 October 2018 or newer is required",\n'
        "    );",
        "load_conpty message",
    )
    con = replace_once(
        con,
        "                PSUEDOCONSOLE_INHERIT_CURSOR\n"
        "                    | PSEUDOCONSOLE_RESIZE_QUIRK\n"
        "                    | PSEUDOCONSOLE_WIN32_INPUT_MODE,\n",
        "                // Documented default: no special ConPTY functionality. Nexus replies to\n"
        "                // terminal queries itself, so INHERIT_CURSOR's cursor-position request is not\n"
        "                // wanted, and the resize/input-mode flags are not part of the public contract.\n"
        "                0,\n",
        "CreatePseudoConsole flags",
    )
    con = replace_once(
        con,
        "        let mut attrs = ProcThreadAttributeList::with_capacity(1)?;\n"
        "        attrs.set_pty(self.con)?;\n"
        "        si.lpAttributeList = attrs.as_mut_ptr();",
        "        // Two attributes: the pseudoconsole and (optionally) the Job Object list. The list and\n"
        "        // the job-handle storage stay alive until CreateProcessW returns.\n"
        "        let mut attrs = ProcThreadAttributeList::with_capacity(2)?;\n"
        "        attrs.set_pty(self.con)?;\n"
        "        if let Some(job) = cmd.managed_job_handle() {\n"
        "            attrs.set_job(job as HPCON)?;\n"
        "        }\n"
        "        si.lpAttributeList = attrs.as_mut_ptr();",
        "spawn_command attributes",
    )
    con = replace_once(
        con,
        "        Ok(WinChild {\n            proc: Mutex::new(proc),\n        })",
        "        Ok(WinChild {\n            proc: Mutex::new(proc),\n"
        "            job: cmd.managed_job_handle(),\n        })",
        "spawn_command WinChild",
    )
    write(root, "src/win/psuedocon.rs", con)

    # --- src/win/mod.rs --------------------------------------------------------------------
    win = read(root, "src/win/mod.rs")
    win = replace_once(
        win,
        "use winapi::um::minwinbase::STILL_ACTIVE;",
        "use winapi::um::jobapi2::TerminateJobObject;\nuse winapi::um::minwinbase::STILL_ACTIVE;",
        "mod.rs jobapi2 import",
    )
    win = replace_once(
        win,
        "pub struct WinChild {\n    proc: Mutex<OwnedHandle>,\n}",
        "pub struct WinChild {\n    proc: Mutex<OwnedHandle>,\n"
        "    // Raw Job Object handle when the child was created inside a managed job, stored as `isize`\n"
        "    // so `WinChild` stays `Send + Sync`. The owning `ManagedJob` is kept alive by the session.\n"
        "    job: Option<isize>,\n}",
        "WinChild field",
    )
    win = replace_once(
        win,
        "    fn do_kill(&mut self) -> IoResult<()> {\n"
        "        let proc = self.proc.lock().unwrap().try_clone().unwrap();\n"
        "        let res = unsafe { TerminateProcess(proc.as_raw_handle() as _, 1) };\n"
        "        let err = IoError::last_os_error();\n"
        "        if res != 0 {\n"
        "            Err(err)\n"
        "        } else {\n"
        "            Ok(())\n"
        "        }\n"
        "    }\n}",
        "    fn do_kill(&mut self) -> IoResult<()> {\n"
        "        if let Some(job) = self.job {\n"
        "            return terminate_job(job, 1);\n"
        "        }\n"
        "        let proc = self.proc.lock().unwrap().try_clone().unwrap();\n"
        "        // TerminateProcess succeeds with a non-zero result; zero means failure (the published\n"
        "        // 0.9.0 inverted this test). Preserve the real error.\n"
        "        let res = unsafe { TerminateProcess(proc.as_raw_handle() as _, 1) };\n"
        "        if res == 0 {\n"
        "            Err(IoError::last_os_error())\n"
        "        } else {\n"
        "            Ok(())\n"
        "        }\n"
        "    }\n}",
        "WinChild do_kill",
    )
    win = replace_once(
        win,
        "    fn kill(&mut self) -> IoResult<()> {\n        self.do_kill().ok();\n        Ok(())\n    }\n\n"
        "    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {\n"
        "        let proc = self.proc.lock().unwrap().try_clone().unwrap();\n"
        "        Box::new(WinChildKiller { proc })\n    }",
        "    fn kill(&mut self) -> IoResult<()> {\n"
        "        // The published 0.9.0 swallowed the result with `.ok()`; propagate it so a failed kill\n"
        "        // is observable instead of hidden.\n"
        "        self.do_kill()\n    }\n\n"
        "    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {\n"
        "        let proc = self.proc.lock().unwrap().try_clone().unwrap();\n"
        "        Box::new(WinChildKiller { proc, job: self.job })\n    }",
        "WinChild kill",
    )
    win = replace_once(
        win,
        "pub struct WinChildKiller {\n    proc: OwnedHandle,\n}",
        "pub struct WinChildKiller {\n    proc: OwnedHandle,\n    job: Option<isize>,\n}",
        "WinChildKiller field",
    )
    win = replace_once(
        win,
        "    fn kill(&mut self) -> IoResult<()> {\n"
        "        let res = unsafe { TerminateProcess(self.proc.as_raw_handle() as _, 1) };\n"
        "        let err = IoError::last_os_error();\n"
        "        if res != 0 {\n"
        "            Err(err)\n"
        "        } else {\n"
        "            Ok(())\n"
        "        }\n"
        "    }\n\n"
        "    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {\n"
        "        let proc = self.proc.try_clone().unwrap();\n"
        "        Box::new(WinChildKiller { proc })\n    }",
        "    fn kill(&mut self) -> IoResult<()> {\n"
        "        if let Some(job) = self.job {\n"
        "            return terminate_job(job, 1);\n"
        "        }\n"
        "        let res = unsafe { TerminateProcess(self.proc.as_raw_handle() as _, 1) };\n"
        "        if res == 0 {\n"
        "            Err(IoError::last_os_error())\n"
        "        } else {\n"
        "            Ok(())\n"
        "        }\n"
        "    }\n\n"
        "    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {\n"
        "        let proc = self.proc.try_clone().unwrap();\n"
        "        Box::new(WinChildKiller { proc, job: self.job })\n    }",
        "WinChildKiller kill",
    )
    win = replace_once(
        win,
        "impl std::future::Future for WinChild {",
        "/// Terminate every process in a Job Object. Success is non-zero; failure is zero and preserves\n"
        "/// the OS error. The call is asynchronous: the caller must wait to confirm exit.\n"
        "fn terminate_job(job: isize, exit_code: u32) -> IoResult<()> {\n"
        "    // SAFETY: `job` is a live Job Object handle kept alive by the session's `ManagedJob`.\n"
        "    let res = unsafe {\n"
        "        TerminateJobObject(job as winapi::um::winnt::HANDLE, exit_code)\n"
        "    };\n"
        "    if res == 0 {\n"
        "        Err(IoError::last_os_error())\n"
        "    } else {\n"
        "        Ok(())\n"
        "    }\n"
        "}\n\n"
        "impl std::future::Future for WinChild {",
        "terminate_job helper",
    )
    write(root, "src/win/mod.rs", win)

    print("[patch-portable-pty-windows] patch applied")


if __name__ == "__main__":
    main()
