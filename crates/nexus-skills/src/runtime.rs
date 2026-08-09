use crate::{
    binary::{ResolvedBinary, file_identity},
    manifest::{MiniAppCapabilities, MiniAppLimits, MiniAppPermissions, PermissionLevel},
    package::{PackageLoadMode, SkillPackage, ignored_package_entry},
    path_guard::{PathScope, ScopedPath, WorkspacePathGuard},
    process::{
        ProcessRunRecord, detect_network_targets, invoke_declared_binary, parse_command_line,
        path_like_arguments,
    },
};
use mlua::{Function, Lua, Table, Value, Variadic, VmState};
use parking_lot::Mutex;
use serde_json::Value as JsonValue;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{BufRead as _, BufReader, Read as _, Seek as _, SeekFrom, Write as _},
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MiniAppProgress {
    pub current: u64,
    pub total: u64,
    pub label: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileAccessKind {
    Read,
    Write,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PermissionRequestKind {
    WorkspaceWrite,
    OutsidePath { access: FileAccessKind },
    Network,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PermissionRequest {
    pub package_id: String,
    pub package_name: String,
    pub kind: PermissionRequestKind,
    pub operation: String,
    pub resource: Option<String>,
    pub binary: Option<String>,
    pub arguments: Vec<String>,
    pub manifest_max_level: PermissionLevel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PermissionDecision {
    AllowOnce,
    Deny,
}

pub struct PermissionPrompt {
    pub request: PermissionRequest,
    response: flume::Sender<PermissionDecision>,
}

impl std::fmt::Debug for PermissionPrompt {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PermissionPrompt")
            .field("request", &self.request)
            .finish_non_exhaustive()
    }
}

impl PermissionPrompt {
    #[must_use]
    pub fn allow_once(&self) -> bool {
        self.response.send(PermissionDecision::AllowOnce).is_ok()
    }

    #[must_use]
    pub fn deny(&self) -> bool {
        self.response.send(PermissionDecision::Deny).is_ok()
    }
}

#[derive(Clone, Debug)]
pub enum MiniAppRuntimeEvent {
    PermissionRequested(Arc<PermissionPrompt>),
    Completed(Arc<MiniAppRunResult>),
    Failed {
        package_name: String,
        message: String,
    },
}

#[derive(Clone, Debug)]
pub struct MiniAppRunResult {
    pub package_id: String,
    pub package_name: String,
    pub content_hash: Arc<str>,
    pub stdout: Vec<String>,
    pub logs: Vec<String>,
    pub headings: Vec<String>,
    pub markdown: Vec<String>,
    pub progress: Option<MiniAppProgress>,
    pub processes: Vec<ProcessRunRecord>,
    pub warnings: Vec<String>,
    pub arguments: Vec<String>,
    pub duration: Duration,
    pub memory_bytes: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum MiniAppRuntimeError {
    #[error("package changed after validation; review it again before running")]
    PackageChanged,
    #[error("package cannot run: {0}")]
    PackageInvalid(String),
    #[error("capability is not declared by the package: {0}")]
    CapabilityUndeclared(&'static str),
    #[error("operation exceeds the permission ceiling declared by the manifest: {0}")]
    PermissionCeiling(String),
    #[error("permission was denied: {0}")]
    PermissionDenied(String),
    #[error("permission UI became unavailable: {0}")]
    PermissionChannelClosed(String),
    #[error("runtime host-call budget exceeded")]
    HostCallBudgetExceeded,
    #[error("runtime process budget exceeded")]
    ProcessBudgetExceeded,
    #[error("runtime instruction budget exceeded")]
    InstructionBudgetExceeded,
    #[error("runtime wall-time budget exceeded")]
    TimeBudgetExceeded,
    #[error("runtime output budget exceeded")]
    OutputBudgetExceeded,
    #[error("binary is not declared by the package: {0}")]
    BinaryUndeclared(String),
    #[error("required binary is unavailable: {0}")]
    BinaryUnavailable(String),
    #[error("process failed: {0}")]
    Process(String),
    #[error("filesystem operation failed: {0}")]
    Filesystem(String),
    #[error(transparent)]
    Lua(#[from] mlua::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Package(#[from] anyhow::Error),
}

#[derive(Debug, Default)]
struct RuntimeOutput {
    stdout: Vec<String>,
    logs: Vec<String>,
    headings: Vec<String>,
    markdown: Vec<String>,
    progress: Option<MiniAppProgress>,
    processes: Vec<ProcessRunRecord>,
    bytes: usize,
}

#[derive(Debug, Default)]
struct ActionPermissions {
    workspace_write: bool,
    outside_read: BTreeSet<PathBuf>,
    outside_write: BTreeSet<PathBuf>,
    network_targets: BTreeSet<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct PermissionBroker {
    events: flume::Sender<MiniAppRuntimeEvent>,
}

impl PermissionBroker {
    pub(crate) fn new(events: flume::Sender<MiniAppRuntimeEvent>) -> Self {
        Self { events }
    }

    fn request(&self, request: PermissionRequest) -> Result<(), MiniAppRuntimeError> {
        let operation = request.operation.clone();
        let (response, receiver) = flume::bounded(1);
        let prompt = Arc::new(PermissionPrompt { request, response });
        self.events
            .send(MiniAppRuntimeEvent::PermissionRequested(prompt))
            .map_err(|_| MiniAppRuntimeError::PermissionChannelClosed(operation.clone()))?;
        match receiver.recv() {
            Ok(PermissionDecision::AllowOnce) => Ok(()),
            Ok(PermissionDecision::Deny) => Err(MiniAppRuntimeError::PermissionDenied(operation)),
            Err(_) => Err(MiniAppRuntimeError::PermissionChannelClosed(operation)),
        }
    }
}

#[derive(Debug)]
struct RuntimeState {
    package: Arc<SkillPackage>,
    capabilities: MiniAppCapabilities,
    permissions: MiniAppPermissions,
    limits: MiniAppLimits,
    guard: WorkspacePathGuard,
    arguments: Arc<[String]>,
    binaries: BTreeMap<String, ResolvedBinary>,
    host_calls: AtomicU32,
    process_calls: AtomicU32,
    output: Mutex<RuntimeOutput>,
    action_permissions: Mutex<ActionPermissions>,
    broker: PermissionBroker,
    started: Instant,
}

#[derive(Clone, Copy, Debug, Default)]
struct ProcessOptions {
    may_write: bool,
    network: bool,
}

impl RuntimeState {
    fn host_call(&self) -> Result<(), MiniAppRuntimeError> {
        self.remaining_time()?;
        let calls = self.host_calls.fetch_add(1, Ordering::Relaxed) + 1;
        if calls > self.limits.max_host_calls {
            return Err(MiniAppRuntimeError::HostCallBudgetExceeded);
        }
        Ok(())
    }

    fn remaining_time(&self) -> Result<Duration, MiniAppRuntimeError> {
        let budget = Duration::from_millis(self.limits.wall_time_ms.max(1));
        budget
            .checked_sub(self.started.elapsed())
            .filter(|remaining| !remaining.is_zero())
            .ok_or(MiniAppRuntimeError::TimeBudgetExceeded)
    }

    fn enforce_ui(&self) -> Result<(), MiniAppRuntimeError> {
        if self.capabilities.ui {
            Ok(())
        } else {
            Err(MiniAppRuntimeError::CapabilityUndeclared("ui"))
        }
    }

    fn enforce_read_path(
        &self,
        path: &ScopedPath,
        operation: &str,
    ) -> Result<(), MiniAppRuntimeError> {
        if !self.permissions.can_read_workspace() {
            return Err(MiniAppRuntimeError::PermissionCeiling(
                "filesystem scope is none".to_owned(),
            ));
        }
        if path.scope() == PathScope::Workspace {
            return Ok(());
        }
        if !self.permissions.can_request_outside_path() {
            return Err(MiniAppRuntimeError::PermissionCeiling(format!(
                "outside path read is not allowed for {}",
                path.path().display()
            )));
        }
        if self
            .action_permissions
            .lock()
            .outside_read
            .contains(path.path())
        {
            return Ok(());
        }
        self.broker.request(PermissionRequest {
            package_id: self.package.manifest.id.clone(),
            package_name: self.package.manifest.name.clone(),
            kind: PermissionRequestKind::OutsidePath {
                access: FileAccessKind::Read,
            },
            operation: operation.to_owned(),
            resource: Some(path.path().display().to_string()),
            binary: None,
            arguments: Vec::new(),
            manifest_max_level: self.permissions.max_level,
        })?;
        self.action_permissions
            .lock()
            .outside_read
            .insert(path.path().to_path_buf());
        Ok(())
    }

    fn enforce_write_path(
        &self,
        path: &ScopedPath,
        operation: &str,
        binary: Option<&ResolvedBinary>,
        arguments: &[String],
    ) -> Result<(), MiniAppRuntimeError> {
        if !self.permissions.can_write_workspace() {
            return Err(MiniAppRuntimeError::PermissionCeiling(format!(
                "{operation} requires max_level = write, network or full"
            )));
        }
        if path.scope() == PathScope::OutsideWorkspace {
            if !self.permissions.can_request_outside_path() {
                return Err(MiniAppRuntimeError::PermissionCeiling(format!(
                    "outside path write is not allowed for {}",
                    path.path().display()
                )));
            }
            if self
                .action_permissions
                .lock()
                .outside_write
                .contains(path.path())
            {
                return Ok(());
            }
            self.broker.request(PermissionRequest {
                package_id: self.package.manifest.id.clone(),
                package_name: self.package.manifest.name.clone(),
                kind: PermissionRequestKind::OutsidePath {
                    access: FileAccessKind::Write,
                },
                operation: operation.to_owned(),
                resource: Some(path.path().display().to_string()),
                binary: binary.map(|value| value.program.clone()),
                arguments: arguments.to_vec(),
                manifest_max_level: self.permissions.max_level,
            })?;
            self.action_permissions
                .lock()
                .outside_write
                .insert(path.path().to_path_buf());
            return Ok(());
        }
        self.enforce_workspace_write(operation, binary, arguments)
    }

    fn enforce_workspace_write(
        &self,
        operation: &str,
        binary: Option<&ResolvedBinary>,
        arguments: &[String],
    ) -> Result<(), MiniAppRuntimeError> {
        if !self.permissions.can_write_workspace() {
            return Err(MiniAppRuntimeError::PermissionCeiling(format!(
                "{operation} requires max_level = write, network or full"
            )));
        }
        if self.action_permissions.lock().workspace_write {
            return Ok(());
        }
        self.broker.request(PermissionRequest {
            package_id: self.package.manifest.id.clone(),
            package_name: self.package.manifest.name.clone(),
            kind: PermissionRequestKind::WorkspaceWrite,
            operation: operation.to_owned(),
            resource: Some(self.guard.root().display().to_string()),
            binary: binary.map(|value| value.program.clone()),
            arguments: arguments.to_vec(),
            manifest_max_level: self.permissions.max_level,
        })?;
        self.action_permissions.lock().workspace_write = true;
        Ok(())
    }

    fn enforce_network(
        &self,
        binary: &ResolvedBinary,
        arguments: &[String],
        targets: &[String],
    ) -> Result<(), MiniAppRuntimeError> {
        if targets.is_empty() {
            return Ok(());
        }
        if !self.permissions.can_request_network() {
            return Err(MiniAppRuntimeError::PermissionCeiling(format!(
                "network access is disabled by the manifest: {}",
                targets.join(", ")
            )));
        }
        for target in targets {
            if self
                .action_permissions
                .lock()
                .network_targets
                .contains(target)
            {
                continue;
            }
            self.broker.request(PermissionRequest {
                package_id: self.package.manifest.id.clone(),
                package_name: self.package.manifest.name.clone(),
                kind: PermissionRequestKind::Network,
                operation: format!("allow network access to {target}"),
                resource: Some(target.clone()),
                binary: Some(binary.program.clone()),
                arguments: arguments.to_vec(),
                manifest_max_level: self.permissions.max_level,
            })?;
            self.action_permissions
                .lock()
                .network_targets
                .insert(target.clone());
        }
        Ok(())
    }

    fn append_stdout(&self, line: String) -> Result<(), MiniAppRuntimeError> {
        self.append_output(OutputKind::Stdout, line)
    }

    fn append_log(&self, line: String) -> Result<(), MiniAppRuntimeError> {
        self.append_output(OutputKind::Log, line)
    }

    fn append_heading(&self, line: String) -> Result<(), MiniAppRuntimeError> {
        self.append_output(OutputKind::Heading, line)
    }

    fn append_markdown(&self, line: String) -> Result<(), MiniAppRuntimeError> {
        self.append_output(OutputKind::Markdown, line)
    }

    fn append_output(&self, kind: OutputKind, value: String) -> Result<(), MiniAppRuntimeError> {
        let mut output = self.output.lock();
        let limit = self.limits.max_output_kib.saturating_mul(1024);
        output.bytes = output.bytes.saturating_add(value.len());
        if output.bytes > limit {
            return Err(MiniAppRuntimeError::OutputBudgetExceeded);
        }
        match kind {
            OutputKind::Stdout => output.stdout.push(value),
            OutputKind::Log => output.logs.push(value),
            OutputKind::Heading => output.headings.push(value),
            OutputKind::Markdown => output.markdown.push(value),
        }
        Ok(())
    }

    fn invoke_process(
        &self,
        requested_binary: &str,
        arguments: &[String],
        options: ProcessOptions,
    ) -> Result<ProcessRunRecord, MiniAppRuntimeError> {
        self.host_call()?;
        let process_count = self.process_calls.fetch_add(1, Ordering::Relaxed) + 1;
        if process_count > self.limits.max_processes {
            return Err(MiniAppRuntimeError::ProcessBudgetExceeded);
        }
        let binary_id = self
            .package
            .manifest
            .declared_binary_id(requested_binary)
            .ok_or_else(|| MiniAppRuntimeError::BinaryUndeclared(requested_binary.to_owned()))?;
        let binary = self
            .binaries
            .get(&binary_id)
            .ok_or_else(|| MiniAppRuntimeError::BinaryUnavailable(binary_id.clone()))?;
        verify_binary_identity(binary)?;
        let effective_options = ProcessOptions {
            may_write: options.may_write || binary.access.may_write(),
            network: options.network || binary.network,
        };

        let mut network_targets = detect_network_targets(arguments);
        if effective_options.network && network_targets.is_empty() {
            network_targets.push("any endpoint used by this invocation".to_owned());
        }
        self.enforce_network(binary, arguments, &network_targets)?;

        for candidate in path_like_arguments(arguments) {
            let path = self
                .guard
                .resolve_existing(&candidate)
                .or_else(|_| self.guard.resolve_output(&candidate))
                .or_else(|_| self.guard.resolve_create_path(&candidate))
                .map_err(|error| {
                    MiniAppRuntimeError::Filesystem(format!(
                        "could not validate process path argument {candidate:?}: {error}"
                    ))
                })?;
            if path.is_outside_workspace() {
                if effective_options.may_write {
                    self.enforce_write_path(
                        &path,
                        "allow declared binary to write outside the current directory",
                        Some(binary),
                        arguments,
                    )?;
                } else {
                    self.enforce_read_path(
                        &path,
                        "allow declared binary to read outside the current directory",
                    )?;
                }
            }
        }
        if effective_options.may_write {
            self.enforce_workspace_write(
                "allow declared binaries to write in the current directory for this action",
                Some(binary),
                arguments,
            )?;
        }

        let timeout = self.remaining_time()?;
        let record = invoke_declared_binary(
            binary,
            arguments,
            self.guard.root(),
            timeout,
            self.limits.max_output_kib.saturating_mul(1024),
        )
        .map_err(|error| MiniAppRuntimeError::Process(error.to_string()))?;
        {
            let mut output = self.output.lock();
            output.bytes = output
                .bytes
                .saturating_add(record.stdout.len())
                .saturating_add(record.stderr.len());
            if output.bytes > self.limits.max_output_kib.saturating_mul(1024) {
                return Err(MiniAppRuntimeError::OutputBudgetExceeded);
            }
            output.processes.push(record.clone());
        }
        Ok(record)
    }
}

#[derive(Clone, Copy, Debug)]
enum OutputKind {
    Stdout,
    Log,
    Heading,
    Markdown,
}

pub(crate) fn execute(
    package: &SkillPackage,
    binaries: BTreeMap<String, ResolvedBinary>,
    workspace_root: PathBuf,
    arguments: Vec<String>,
    warnings: Vec<String>,
    broker: PermissionBroker,
) -> Result<MiniAppRunResult, MiniAppRuntimeError> {
    let reloaded = match package.load_mode {
        PackageLoadMode::Verified => SkillPackage::load(package.root.as_ref())?,
        PackageLoadMode::Development => SkillPackage::load_development(package.root.as_ref())?,
    };
    if reloaded.content_hash != package.content_hash {
        return Err(MiniAppRuntimeError::PackageChanged);
    }
    let package = Arc::new(reloaded);
    if !package.is_runnable() {
        let errors = package
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.level == crate::package::PackageDiagnosticLevel::Error)
            .map(|diagnostic| diagnostic.message.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(MiniAppRuntimeError::PackageInvalid(errors));
    }
    let source = fs::read_to_string(package.entrypoint.as_ref())?;
    let started = Instant::now();
    let state = Arc::new(RuntimeState {
        package: Arc::clone(&package),
        capabilities: package.manifest.normalized_capabilities(),
        permissions: package.manifest.permissions.clone(),
        limits: package.manifest.limits.clone(),
        guard: WorkspacePathGuard::new(workspace_root)
            .map_err(|error| MiniAppRuntimeError::PackageInvalid(error.to_string()))?,
        arguments: arguments.clone().into(),
        binaries,
        host_calls: AtomicU32::new(0),
        process_calls: AtomicU32::new(0),
        output: Mutex::new(RuntimeOutput::default()),
        action_permissions: Mutex::new(ActionPermissions::default()),
        broker,
        started,
    });
    let lua = Lua::new();
    lua.set_memory_limit(
        package
            .manifest
            .limits
            .memory_mib
            .saturating_mul(1024 * 1024),
    )?;
    install_safe_environment(&lua, &state)?;
    // The entrypoint and every package-local module are now resident in the VM.
    // Recheck the package once more so a mutation during source loading cannot
    // silently execute bytes outside the approved content hash.
    let final_check = match package.load_mode {
        PackageLoadMode::Verified => SkillPackage::load(package.root.as_ref())?,
        PackageLoadMode::Development => SkillPackage::load_development(package.root.as_ref())?,
    };
    if final_check.content_hash != package.content_hash {
        return Err(MiniAppRuntimeError::PackageChanged);
    }
    let interrupt_count = Arc::new(AtomicU64::new(0));
    let interrupt_limit = package.manifest.limits.instruction_budget;
    let wall_limit = Duration::from_millis(package.manifest.limits.wall_time_ms);
    let interrupt_started = started;
    let interrupt_count_for_callback = Arc::clone(&interrupt_count);
    lua.set_interrupt(move |_| {
        let current = interrupt_count_for_callback.fetch_add(1, Ordering::Relaxed) + 1;
        if current > interrupt_limit {
            return Err(mlua::Error::runtime("runtime instruction budget exceeded"));
        }
        if interrupt_started.elapsed() > wall_limit {
            return Err(mlua::Error::runtime("runtime wall-time budget exceeded"));
        }
        Ok(VmState::Continue)
    });
    lua.sandbox(true)?;
    match lua
        .load(&source)
        .set_name(package.manifest.entrypoint.as_str())
        .exec()
    {
        Ok(()) => {}
        Err(mlua::Error::RuntimeError(message))
            if message.contains("instruction budget exceeded") =>
        {
            return Err(MiniAppRuntimeError::InstructionBudgetExceeded);
        }
        Err(mlua::Error::RuntimeError(message))
            if message.contains("wall-time budget exceeded") =>
        {
            return Err(MiniAppRuntimeError::TimeBudgetExceeded);
        }
        Err(error) => return Err(MiniAppRuntimeError::Lua(error)),
    }
    let memory_bytes = lua.used_memory();
    let output = std::mem::take(&mut *state.output.lock());
    Ok(MiniAppRunResult {
        package_id: package.manifest.id.clone(),
        package_name: package.manifest.name.clone(),
        content_hash: Arc::clone(&package.content_hash),
        stdout: output.stdout,
        logs: output.logs,
        headings: output.headings,
        markdown: output.markdown,
        progress: output.progress,
        processes: output.processes,
        warnings,
        arguments,
        duration: started.elapsed(),
        memory_bytes,
    })
}

fn install_safe_environment(lua: &Lua, state: &Arc<RuntimeState>) -> mlua::Result<()> {
    let globals = lua.globals();
    let original_os = globals.get::<Table>("os").ok();
    let os_date = original_os
        .as_ref()
        .and_then(|table| table.get::<Value>("date").ok());
    let os_difftime = original_os
        .as_ref()
        .and_then(|table| table.get::<Value>("difftime").ok());
    for forbidden in [
        "os",
        "io",
        "package",
        "debug",
        "load",
        "loadstring",
        "loadfile",
        "dofile",
        "require",
        "collectgarbage",
    ] {
        globals.set(forbidden, Value::Nil)?;
    }

    let print_state = Arc::clone(state);
    globals.set(
        "print",
        lua.create_function(move |_, values: Variadic<Value>| {
            // `print` is bounded by the output byte budget, not by privileged Host API calls.
            // Counting every output line made ordinary inventory/report scripts exhaust a
            // security budget intended for filesystem/process/network transitions.
            let line = values
                .iter()
                .map(lua_value_to_string)
                .collect::<Vec<_>>()
                .join("\t");
            print_state
                .append_stdout(line)
                .map_err(mlua::Error::external)
        })?,
    )?;

    let context = context_table(lua, state)?;
    let files = files_table(lua, state)?;
    let process = process_table(lua, state)?;
    let ui = ui_table(lua, state)?;
    let log = log_table(lua, state)?;
    let host = lua.create_table()?;
    context.set_readonly(true);
    files.set_readonly(true);
    process.set_readonly(true);
    ui.set_readonly(true);
    log.set_readonly(true);
    host.set("context", context)?;
    host.set("files", files)?;
    host.set("process", process)?;
    host.set("ui", ui)?;
    host.set("log", log.clone())?;

    let progress_state = Arc::clone(state);
    host.set(
        "progress",
        lua.create_function(
            move |_, (current, total, label): (u64, u64, Option<String>)| {
                set_progress(&progress_state, current, total, label).map_err(mlua::Error::external)
            },
        )?,
    )?;
    let direct_log_state = Arc::clone(state);
    host.set(
        "log_message",
        lua.create_function(move |_, message: String| {
            direct_log_state
                .host_call()
                .map_err(mlua::Error::external)?;
            direct_log_state
                .append_log(message)
                .map_err(mlua::Error::external)
        })?,
    )?;
    host.set_readonly(true);
    let io = io_table(lua, state)?;
    let os = os_table(lua, state, os_date, os_difftime)?;
    let lfs = lfs_table(lua, state)?;
    let json = json_table(lua)?;
    let (package_table, require_function) =
        package_module_environment(lua, &state.package, &lfs, &json)?;
    globals.set("host", host.clone())?;
    globals.set("nexus", host)?;
    globals.set("io", io)?;
    globals.set("os", os)?;
    globals.set("package", package_table)?;
    globals.set("require", require_function)?;
    globals.set("lfs", lfs)?;
    globals.set("json", json)?;
    let arg = lua.create_table_with_capacity(state.arguments.len(), 0)?;
    for (index, value) in state.arguments.iter().enumerate() {
        arg.set(index + 1, value.as_str())?;
    }
    arg.set_readonly(true);
    globals.set("arg", arg)?;
    Ok(())
}

fn package_module_environment(
    lua: &Lua,
    package: &SkillPackage,
    lfs: &Table,
    json: &Table,
) -> mlua::Result<(Table, Function)> {
    let mut modules = BTreeMap::new();
    collect_package_lua_modules(
        package.root.as_ref(),
        package.root.as_ref(),
        Path::new(package.manifest.entrypoint.as_str()),
        &mut modules,
    )
    .map_err(mlua::Error::external)?;

    let preload = lua.create_table()?;
    let lfs_module = lfs.clone();
    preload.set(
        "lfs",
        lua.create_function(move |_, _: Value| Ok(lfs_module.clone()))?,
    )?;
    let json_module = json.clone();
    preload.set(
        "json",
        lua.create_function(move |_, _: Value| Ok(json_module.clone()))?,
    )?;
    for (name, path) in modules {
        let source = fs::read_to_string(&path).map_err(mlua::Error::external)?;
        let chunk_name = path.to_string_lossy().into_owned();
        let loader = lua.load(&source).set_name(chunk_name).into_function()?;
        preload.set(name, loader)?;
    }
    preload.set_readonly(true);

    let loaded = lua.create_table()?;
    let package_table = lua.create_table()?;
    package_table.set("path", "./?.lua;./?/init.lua")?;
    package_table.set("cpath", "")?;
    package_table.set("loaded", loaded.clone())?;
    package_table.set("preload", preload.clone())?;
    package_table.set("loadlib", Value::Nil)?;
    package_table.set_readonly(true);

    let loading = Arc::new(Mutex::new(BTreeSet::<String>::new()));
    let loaded_for_require = loaded;
    let preload_for_require = preload;
    let loading_for_require = Arc::clone(&loading);
    let require = lua.create_function(move |_, requested_name: String| {
        let name = normalize_module_name(&requested_name).ok_or_else(|| {
            mlua::Error::runtime(format!(
                "invalid package-local module name {requested_name:?}"
            ))
        })?;
        let cached = loaded_for_require.get::<Value>(name.as_str())?;
        if !matches!(cached, Value::Nil | Value::Boolean(false)) {
            return Ok(cached);
        }
        {
            let mut loading = loading_for_require.lock();
            if !loading.insert(name.clone()) {
                return Err(mlua::Error::runtime(format!(
                    "cyclic package-local require for {name:?}"
                )));
            }
        }
        let module_loader = preload_for_require.get::<Value>(name.as_str())?;
        let result = match module_loader {
            Value::Function(module_loader) => module_loader.call::<Value>(name.as_str()),
            _ => Err(mlua::Error::runtime(format!(
                "package-local module {name:?} was not found"
            ))),
        };
        loading_for_require.lock().remove(&name);
        let returned = result?;
        let already_loaded = loaded_for_require.get::<Value>(name.as_str())?;
        let value = if !matches!(already_loaded, Value::Nil | Value::Boolean(false)) {
            already_loaded
        } else if matches!(returned, Value::Nil) {
            Value::Boolean(true)
        } else {
            returned
        };
        loaded_for_require.set(name, value.clone())?;
        Ok(value)
    })?;
    Ok((package_table, require))
}

fn collect_package_lua_modules(
    root: &Path,
    directory: &Path,
    entrypoint: &Path,
    modules: &mut BTreeMap<String, PathBuf>,
) -> Result<(), std::io::Error> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if ignored_package_entry(&entry.file_name()) {
            continue;
        }
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            collect_package_lua_modules(root, &path, entrypoint, modules)?;
            continue;
        }
        if !metadata.is_file() || path.extension().and_then(|value| value.to_str()) != Some("lua") {
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        if relative == entrypoint {
            continue;
        }
        let Some(name) = package_module_name(relative) else {
            continue;
        };
        if modules.insert(name.clone(), path.clone()).is_some() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("duplicate package-local module name {name:?}"),
            ));
        }
    }
    Ok(())
}

fn package_module_name(relative: &Path) -> Option<String> {
    let without_extension = relative.with_extension("");
    let mut components = without_extension
        .components()
        .filter_map(|component| match component {
            Component::Normal(value) => value.to_str().map(ToOwned::to_owned),
            _ => None,
        })
        .collect::<Vec<_>>();
    if components.last().is_some_and(|value| value == "init") {
        components.pop();
    }
    if components.is_empty() {
        return None;
    }
    let name = components.join(".");
    valid_module_name(&name).then_some(name)
}

fn normalize_module_name(name: &str) -> Option<String> {
    if name.contains('\\') || name.starts_with('/') || name.ends_with('/') {
        return None;
    }
    let normalized = name.replace('/', ".");
    valid_module_name(&normalized).then_some(normalized)
}

fn valid_module_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name.split('.').all(|component| {
            !component.is_empty()
                && component != "."
                && component != ".."
                && component.len() <= 128
                && component
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        })
}

fn context_table(lua: &Lua, state: &Arc<RuntimeState>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let current_state = Arc::clone(state);
    table.set(
        "current",
        lua.create_function(move |lua, ()| {
            current_state.host_call().map_err(mlua::Error::external)?;
            if !current_state.capabilities.context_read {
                return Err(mlua::Error::external(
                    MiniAppRuntimeError::CapabilityUndeclared("context_read"),
                ));
            }
            let result = lua.create_table()?;
            result.set("skill_id", current_state.package.manifest.id.as_str())?;
            result.set("skill_name", current_state.package.manifest.name.as_str())?;
            result.set("cwd", current_state.guard.root().display().to_string())?;
            result.set("platform", std::env::consts::OS)?;
            result.set("api_namespace", "host")?;
            result.set("legacy_namespace", "nexus")?;
            result.set("api_version", "1.0")?;
            result.set("argument_count", current_state.arguments.len())?;
            Ok(result)
        })?,
    )?;
    let arguments_state = Arc::clone(state);
    table.set(
        "arguments",
        lua.create_function(move |lua, ()| {
            arguments_state.host_call().map_err(mlua::Error::external)?;
            let values = lua.create_table_with_capacity(arguments_state.arguments.len(), 0)?;
            for (index, value) in arguments_state.arguments.iter().enumerate() {
                values.set(index + 1, value.as_str())?;
            }
            Ok(values)
        })?,
    )?;
    Ok(table)
}

fn files_table(lua: &Lua, state: &Arc<RuntimeState>) -> mlua::Result<Table> {
    let table = lua.create_table()?;

    let list_state = Arc::clone(state);
    table.set(
        "list",
        lua.create_function(move |lua, value: Option<String>| {
            list_state.host_call().map_err(mlua::Error::external)?;
            let path = list_state
                .guard
                .resolve_existing(value.as_deref().unwrap_or("."))
                .map_err(mlua::Error::external)?;
            list_state
                .enforce_read_path(&path, "list directory")
                .map_err(mlua::Error::external)?;
            let entries = list_state
                .guard
                .list(&path)
                .map_err(mlua::Error::external)?;
            let result = lua.create_table_with_capacity(entries.len(), 0)?;
            for (index, entry) in entries.into_iter().enumerate() {
                let row = lua.create_table()?;
                row.set("name", entry.name)?;
                row.set("is_directory", entry.is_directory)?;
                row.set("size", entry.size)?;
                result.set(index + 1, row)?;
            }
            Ok(result)
        })?,
    )?;

    let read_state = Arc::clone(state);
    table.set(
        "read_text",
        lua.create_function(move |_, (value, max_bytes): (String, Option<usize>)| {
            read_state.host_call().map_err(mlua::Error::external)?;
            let path = read_state
                .guard
                .resolve_existing(&value)
                .map_err(mlua::Error::external)?;
            read_state
                .enforce_read_path(&path, "read file")
                .map_err(mlua::Error::external)?;
            read_state
                .guard
                .read_text(&path, max_bytes.unwrap_or(1024 * 1024).min(1024 * 1024))
                .map_err(mlua::Error::external)
        })?,
    )?;

    let write_state = Arc::clone(state);
    table.set(
        "write_text",
        lua.create_function(
            move |_, (value, contents, overwrite): (String, String, Option<bool>)| {
                write_state.host_call().map_err(mlua::Error::external)?;
                let path = write_state
                    .guard
                    .resolve_output(&value)
                    .map_err(mlua::Error::external)?;
                write_state
                    .enforce_write_path(&path, "write file", None, &[])
                    .map_err(mlua::Error::external)?;
                write_state
                    .guard
                    .write_text(&path, &contents, overwrite.unwrap_or(false))
                    .map_err(mlua::Error::external)
            },
        )?,
    )?;

    let directory_state = Arc::clone(state);
    table.set(
        "create_directory",
        lua.create_function(move |_, value: String| {
            directory_state.host_call().map_err(mlua::Error::external)?;
            let path = directory_state
                .guard
                .resolve_create_path(&value)
                .map_err(mlua::Error::external)?;
            directory_state
                .enforce_write_path(&path, "create directory", None, &[])
                .map_err(mlua::Error::external)?;
            directory_state
                .guard
                .create_directory(&path)
                .map_err(mlua::Error::external)
        })?,
    )?;

    let copy_state = Arc::clone(state);
    table.set(
        "copy",
        lua.create_function(
            move |_, (source, destination, overwrite): (String, String, Option<bool>)| {
                copy_state.host_call().map_err(mlua::Error::external)?;
                let source = copy_state
                    .guard
                    .resolve_existing(&source)
                    .map_err(mlua::Error::external)?;
                let destination = copy_state
                    .guard
                    .resolve_output(&destination)
                    .map_err(mlua::Error::external)?;
                copy_state
                    .enforce_read_path(&source, "copy source")
                    .and_then(|()| {
                        copy_state.enforce_write_path(&destination, "copy destination", None, &[])
                    })
                    .map_err(mlua::Error::external)?;
                copy_state
                    .guard
                    .copy(&source, &destination, overwrite.unwrap_or(false))
                    .map_err(mlua::Error::external)
            },
        )?,
    )?;

    let move_state = Arc::clone(state);
    table.set(
        "move",
        lua.create_function(
            move |_, (source, destination, overwrite): (String, String, Option<bool>)| {
                move_state.host_call().map_err(mlua::Error::external)?;
                let source = move_state
                    .guard
                    .resolve_existing(&source)
                    .map_err(mlua::Error::external)?;
                let destination = move_state
                    .guard
                    .resolve_output(&destination)
                    .map_err(mlua::Error::external)?;
                move_state
                    .enforce_write_path(&source, "move source", None, &[])
                    .and_then(|()| {
                        move_state.enforce_write_path(&destination, "move destination", None, &[])
                    })
                    .map_err(mlua::Error::external)?;
                move_state
                    .guard
                    .move_path(&source, &destination, overwrite.unwrap_or(false))
                    .map_err(mlua::Error::external)
            },
        )?,
    )?;

    let remove_state = Arc::clone(state);
    table.set(
        "remove_file",
        lua.create_function(move |_, value: String| {
            remove_state.host_call().map_err(mlua::Error::external)?;
            let path = remove_state
                .guard
                .resolve_existing(&value)
                .map_err(mlua::Error::external)?;
            remove_state
                .enforce_write_path(&path, "delete file", None, &[])
                .map_err(mlua::Error::external)?;
            remove_state
                .guard
                .remove_file(&path)
                .map_err(mlua::Error::external)
        })?,
    )?;
    Ok(table)
}

fn process_table(lua: &Lua, state: &Arc<RuntimeState>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let run_state = Arc::clone(state);
    table.set(
        "run",
        lua.create_function(
            move |lua, (binary, args, options): (String, Table, Option<Table>)| {
                let arguments = lua_array_to_strings(&args)?;
                let options = process_options(options)?;
                let record = run_state
                    .invoke_process(&binary, &arguments, options)
                    .map_err(mlua::Error::external)?;
                process_record_to_lua(lua, record)
            },
        )?,
    )?;
    let invoke_state = Arc::clone(state);
    table.set(
        "invoke",
        lua.create_function(move |lua, (binary, values): (String, Table)| {
            let arguments = if let Ok(args) = values.get::<Table>("args") {
                lua_array_to_strings(&args)?
            } else {
                lua_array_to_strings(&values)?
            };
            let options = process_options(Some(values))?;
            let record = invoke_state
                .invoke_process(&binary, &arguments, options)
                .map_err(mlua::Error::external)?;
            process_record_to_lua(lua, record)
        })?,
    )?;
    Ok(table)
}

fn process_options(table: Option<Table>) -> mlua::Result<ProcessOptions> {
    let Some(table) = table else {
        return Ok(ProcessOptions::default());
    };
    let access = table.get::<Option<String>>("access")?;
    let access_write = match access.as_deref() {
        None | Some("read") => false,
        Some("write") => true,
        Some(other) => {
            return Err(mlua::Error::runtime(format!(
                "process access must be read or write, got {other:?}"
            )));
        }
    };
    Ok(ProcessOptions {
        may_write: access_write || table.get::<Option<bool>>("writes")?.unwrap_or(false),
        network: table.get::<Option<bool>>("network")?.unwrap_or(false),
    })
}

fn process_record_to_lua(lua: &Lua, record: ProcessRunRecord) -> mlua::Result<Table> {
    let result = lua.create_table()?;
    result.set("success", record.success)?;
    result.set("exit_code", record.exit_code)?;
    result.set("stdout", record.stdout)?;
    result.set("stderr", record.stderr)?;
    result.set("timed_out", record.timed_out)?;
    result.set("output_truncated", record.output_truncated)?;
    result.set(
        "duration_ms",
        u64::try_from(record.duration.as_millis()).unwrap_or(u64::MAX),
    )?;
    result.set("binary", record.program)?;
    Ok(result)
}

fn ui_table(lua: &Lua, state: &Arc<RuntimeState>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let heading_state = Arc::clone(state);
    table.set(
        "heading",
        lua.create_function(move |_, value: String| {
            heading_state.host_call().map_err(mlua::Error::external)?;
            heading_state.enforce_ui().map_err(mlua::Error::external)?;
            heading_state
                .append_heading(value)
                .map_err(mlua::Error::external)
        })?,
    )?;
    let markdown_state = Arc::clone(state);
    table.set(
        "markdown",
        lua.create_function(move |_, value: String| {
            markdown_state.host_call().map_err(mlua::Error::external)?;
            markdown_state.enforce_ui().map_err(mlua::Error::external)?;
            markdown_state
                .append_markdown(value)
                .map_err(mlua::Error::external)
        })?,
    )?;
    let progress_state = Arc::clone(state);
    table.set(
        "progress",
        lua.create_function(
            move |_, (current, total, label): (u64, u64, Option<String>)| {
                set_progress(&progress_state, current, total, label).map_err(mlua::Error::external)
            },
        )?,
    )?;
    Ok(table)
}

fn set_progress(
    state: &Arc<RuntimeState>,
    current: u64,
    total: u64,
    label: Option<String>,
) -> Result<(), MiniAppRuntimeError> {
    state.host_call()?;
    state.enforce_ui()?;
    if total == 0 || current > total {
        return Err(MiniAppRuntimeError::Filesystem(
            "progress requires 0 <= current <= total and total > 0".to_owned(),
        ));
    }
    state.output.lock().progress = Some(MiniAppProgress {
        current,
        total,
        label: label.unwrap_or_default(),
    });
    Ok(())
}

fn log_table(lua: &Lua, state: &Arc<RuntimeState>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for level in ["debug", "info", "warn", "error"] {
        let log_state = Arc::clone(state);
        let level_owned = level.to_owned();
        table.set(
            level,
            lua.create_function(move |_, message: String| {
                log_state.host_call().map_err(mlua::Error::external)?;
                log_state
                    .append_log(format!("{}: {message}", level_owned.to_uppercase()))
                    .map_err(mlua::Error::external)
            })?,
        )?;
    }
    Ok(table)
}

fn os_table(
    lua: &Lua,
    state: &Arc<RuntimeState>,
    date: Option<Value>,
    difftime: Option<Value>,
) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let execute_state = Arc::clone(state);
    table.set(
        "execute",
        lua.create_function(move |_, command: String| {
            let (program, arguments) =
                parse_command_line(&command).map_err(mlua::Error::external)?;
            // Effects are declared next to the binary in skill.toml. The Rust
            // runtime remains generic and applies that manifest metadata rather
            // than embedding knowledge about individual utilities.
            let record = execute_state
                .invoke_process(&program, &arguments, ProcessOptions::default())
                .map_err(mlua::Error::external)?;
            Ok((record.success, "exit", record.exit_code.unwrap_or(-1)))
        })?,
    )?;

    let rename_state = Arc::clone(state);
    table.set(
        "rename",
        lua.create_function(move |_, (source, destination): (String, String)| {
            rename_state.host_call().map_err(mlua::Error::external)?;
            let source = rename_state
                .guard
                .resolve_existing(&source)
                .map_err(mlua::Error::external)?;
            let destination = rename_state
                .guard
                .resolve_output(&destination)
                .map_err(mlua::Error::external)?;
            rename_state
                .enforce_write_path(&source, "rename source", None, &[])
                .and_then(|()| {
                    rename_state.enforce_write_path(&destination, "rename destination", None, &[])
                })
                .map_err(mlua::Error::external)?;
            rename_state
                .guard
                .move_path(&source, &destination, false)
                .map_err(mlua::Error::external)
        })?,
    )?;

    let remove_state = Arc::clone(state);
    table.set(
        "remove",
        lua.create_function(move |_, value: String| {
            remove_state.host_call().map_err(mlua::Error::external)?;
            let path = remove_state
                .guard
                .resolve_existing(&value)
                .map_err(mlua::Error::external)?;
            remove_state
                .enforce_write_path(&path, "remove file", None, &[])
                .map_err(mlua::Error::external)?;
            remove_state
                .guard
                .remove_file(&path)
                .map_err(mlua::Error::external)
        })?,
    )?;

    table.set(
        "getenv",
        lua.create_function(|_, name: String| {
            if !safe_environment_variable(&name) {
                return Ok(None::<String>);
            }
            Ok(std::env::var(name).ok())
        })?,
    )?;
    table.set(
        "time",
        lua.create_function(|_, ()| {
            Ok(SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs())
        })?,
    )?;
    let clock_started = state.started;
    table.set(
        "clock",
        lua.create_function(move |_, ()| Ok(clock_started.elapsed().as_secs_f64()))?,
    )?;
    if let Some(date) = date {
        table.set("date", date)?;
    }
    if let Some(difftime) = difftime {
        table.set("difftime", difftime)?;
    }
    table.set_readonly(true);
    Ok(table)
}

fn safe_environment_variable(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "PATH"
            | "HOME"
            | "USER"
            | "LOGNAME"
            | "SHELL"
            | "TERM"
            | "COLORTERM"
            | "LANG"
            | "PWD"
            | "OLDPWD"
            | "TMPDIR"
            | "TMP"
            | "TEMP"
    ) || upper.starts_with("LC_")
}

fn io_table(lua: &Lua, state: &Arc<RuntimeState>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let open_state = Arc::clone(state);
    table.set(
        "open",
        lua.create_function(
            move |lua, (value, mode): (String, Option<String>)| match open_lua_file(
                lua,
                &open_state,
                &value,
                mode.as_deref().unwrap_or("r"),
            ) {
                Ok(file) => Ok((Some(file), None::<String>)),
                Err(error) => Ok((None, Some(error.to_string()))),
            },
        )?,
    )?;

    let lines_state = Arc::clone(state);
    table.set(
        "lines",
        lua.create_function(move |lua, value: String| {
            lines_state.host_call().map_err(mlua::Error::external)?;
            let path = lines_state
                .guard
                .resolve_existing(&value)
                .map_err(mlua::Error::external)?;
            lines_state
                .enforce_read_path(&path, "read file lines")
                .map_err(mlua::Error::external)?;
            let file = File::open(path.path()).map_err(mlua::Error::external)?;
            line_iterator(lua, file)
        })?,
    )?;

    let popen_state = Arc::clone(state);
    table.set(
        "popen",
        lua.create_function(move |lua, (command, mode): (String, Option<String>)| {
            if mode.as_deref().is_some_and(|value| !value.starts_with('r')) {
                return Err(mlua::Error::runtime("io.popen supports read mode only"));
            }
            let (program, arguments) =
                parse_command_line(&command).map_err(mlua::Error::external)?;
            let record = popen_state
                .invoke_process(&program, &arguments, ProcessOptions::default())
                .map_err(mlua::Error::external)?;
            text_reader_table(lua, record.stdout, record.exit_code)
        })?,
    )?;
    table.set_readonly(true);
    Ok(table)
}

fn validate_file_mode(mode: &str) -> mlua::Result<&str> {
    match mode {
        "r" | "rb" | "r+" | "r+b" | "rb+" | "w" | "wb" | "w+" | "w+b" | "wb+" | "a" | "ab"
        | "a+" | "a+b" | "ab+" => Ok(mode),
        _ => Err(mlua::Error::runtime(format!(
            "unsupported file mode {mode:?}"
        ))),
    }
}

fn open_lua_file(
    lua: &Lua,
    state: &Arc<RuntimeState>,
    value: &str,
    mode: &str,
) -> mlua::Result<Table> {
    state.host_call().map_err(mlua::Error::external)?;
    let normalized_mode = validate_file_mode(mode)?;
    let append = normalized_mode.starts_with('a');
    let truncate = normalized_mode.starts_with('w');
    let update = normalized_mode.contains('+');
    let readable = normalized_mode.starts_with('r') || update;
    let writable = truncate || append || update;
    let creates = truncate || append;
    let path = if creates {
        state
            .guard
            .resolve_output(value)
            .map_err(mlua::Error::external)?
    } else {
        state
            .guard
            .resolve_existing(value)
            .map_err(mlua::Error::external)?
    };
    if readable {
        state
            .enforce_read_path(&path, "open file for reading")
            .map_err(mlua::Error::external)?;
    }
    if writable {
        state
            .enforce_write_path(&path, "open file for writing", None, &[])
            .map_err(mlua::Error::external)?;
    }
    let mut options = OpenOptions::new();
    options
        .read(readable)
        .write(writable)
        .create(creates)
        .append(append)
        .truncate(truncate);
    let file = options.open(path.path()).map_err(mlua::Error::external)?;
    file_table(lua, file, readable, writable)
}

fn file_table(lua: &Lua, file: File, readable: bool, writable: bool) -> mlua::Result<Table> {
    let file = Arc::new(Mutex::new(Some(file)));
    let table = lua.create_table()?;

    let read_file = Arc::clone(&file);
    table.set(
        "read",
        lua.create_function(move |_, (_self, format): (Table, Option<Value>)| {
            if !readable {
                return Err(mlua::Error::runtime("file is not readable"));
            }
            let mut guard = read_file.lock();
            let file = guard
                .as_mut()
                .ok_or_else(|| mlua::Error::runtime("attempt to use a closed file"))?;
            match format {
                None => read_line(file),
                Some(Value::String(value)) if value.to_string_lossy() == "*a" => {
                    let mut output = String::new();
                    file.read_to_string(&mut output)
                        .map_err(mlua::Error::external)?;
                    Ok(Some(output))
                }
                Some(Value::String(value)) if value.to_string_lossy() == "*l" => read_line(file),
                Some(Value::Integer(count)) if count >= 0 => {
                    let count = usize::try_from(count)
                        .map_err(|_| mlua::Error::runtime("byte count is too large"))?;
                    let mut output = vec![0_u8; count];
                    let read = file.read(&mut output).map_err(mlua::Error::external)?;
                    output.truncate(read);
                    if read == 0 {
                        Ok(None)
                    } else {
                        Ok(Some(String::from_utf8_lossy(&output).into_owned()))
                    }
                }
                _ => Err(mlua::Error::runtime(
                    "supported read formats are *a, *l or byte count",
                )),
            }
        })?,
    )?;

    let write_file = Arc::clone(&file);
    table.set(
        "write",
        lua.create_function(move |_, (file_handle, values): (Table, Variadic<Value>)| {
            if !writable {
                return Err(mlua::Error::runtime("file is not writable"));
            }
            let mut guard = write_file.lock();
            let file = guard
                .as_mut()
                .ok_or_else(|| mlua::Error::runtime("attempt to use a closed file"))?;
            for value in values {
                file.write_all(lua_value_to_string(&value).as_bytes())
                    .map_err(mlua::Error::external)?;
            }
            Ok(file_handle)
        })?,
    )?;

    let seek_file = Arc::clone(&file);
    table.set(
        "seek",
        lua.create_function(
            move |_, (_self, whence, offset): (Table, Option<String>, Option<i64>)| {
                let whence = whence.as_deref().unwrap_or("cur");
                let offset = offset.unwrap_or(0);
                let position = match whence {
                    "set" => {
                        let offset = u64::try_from(offset).map_err(|_| {
                            mlua::Error::runtime("file:seek('set') requires a non-negative offset")
                        })?;
                        SeekFrom::Start(offset)
                    }
                    "cur" => SeekFrom::Current(offset),
                    "end" => SeekFrom::End(offset),
                    _ => {
                        return Err(mlua::Error::runtime(
                            "file:seek whence must be 'set', 'cur' or 'end'",
                        ));
                    }
                };
                let mut guard = seek_file.lock();
                let file = guard
                    .as_mut()
                    .ok_or_else(|| mlua::Error::runtime("attempt to use a closed file"))?;
                file.seek(position).map_err(mlua::Error::external)
            },
        )?,
    )?;

    let lines_file = Arc::clone(&file);
    table.set(
        "lines",
        lua.create_function(move |lua, _self: Table| {
            if !readable {
                return Err(mlua::Error::runtime("file is not readable"));
            }
            let iterator_file = Arc::clone(&lines_file);
            lua.create_function(move |_, ()| {
                let mut guard = iterator_file.lock();
                let file = guard
                    .as_mut()
                    .ok_or_else(|| mlua::Error::runtime("attempt to use a closed file"))?;
                read_line(file)
            })
        })?,
    )?;

    table.set(
        "setvbuf",
        lua.create_function(
            |_, (_self, mode, _size): (Table, String, Option<usize>)| match mode.as_str() {
                "no" | "full" | "line" => Ok(true),
                _ => Err(mlua::Error::runtime(
                    "file:setvbuf mode must be 'no', 'full' or 'line'",
                )),
            },
        )?,
    )?;

    let flush_file = Arc::clone(&file);
    table.set(
        "flush",
        lua.create_function(move |_, _self: Table| {
            let mut guard = flush_file.lock();
            let file = guard
                .as_mut()
                .ok_or_else(|| mlua::Error::runtime("attempt to use a closed file"))?;
            file.flush().map_err(mlua::Error::external)?;
            Ok(true)
        })?,
    )?;

    let close_file = Arc::clone(&file);
    table.set(
        "close",
        lua.create_function(move |_, _self: Table| Ok(close_file.lock().take().is_some()))?,
    )?;
    Ok(table)
}

fn read_line(file: &mut File) -> mlua::Result<Option<String>> {
    let mut output = Vec::new();
    let mut byte = [0_u8; 1];
    let mut consumed = false;
    while file.read(&mut byte).map_err(mlua::Error::external)? == 1 {
        consumed = true;
        if byte[0] == b'\n' {
            break;
        }
        if byte[0] != b'\r' {
            output.push(byte[0]);
        }
    }
    if consumed {
        Ok(Some(String::from_utf8_lossy(&output).into_owned()))
    } else {
        Ok(None)
    }
}

fn line_iterator(lua: &Lua, file: File) -> mlua::Result<mlua::Function> {
    let reader = Arc::new(Mutex::new(BufReader::new(file)));
    lua.create_function(move |_, ()| {
        let mut line = String::new();
        let read = reader
            .lock()
            .read_line(&mut line)
            .map_err(mlua::Error::external)?;
        if read == 0 {
            return Ok(None::<String>);
        }
        while line.ends_with('\n') || line.ends_with('\r') {
            line.pop();
        }
        Ok(Some(line))
    })
}

fn text_reader_table(lua: &Lua, text: String, exit_code: Option<i32>) -> mlua::Result<Table> {
    let cursor = Arc::new(Mutex::new(std::io::Cursor::new(text.into_bytes())));
    let table = lua.create_table()?;
    let read_cursor = Arc::clone(&cursor);
    table.set(
        "read",
        lua.create_function(move |_, (_self, format): (Table, Option<String>)| {
            let mut cursor = read_cursor.lock();
            match format.as_deref().unwrap_or("*l") {
                "*a" => {
                    let mut output = String::new();
                    cursor
                        .read_to_string(&mut output)
                        .map_err(mlua::Error::external)?;
                    Ok(Some(output))
                }
                "*l" => {
                    let mut line = String::new();
                    let read = cursor.read_line(&mut line).map_err(mlua::Error::external)?;
                    if read == 0 {
                        Ok(None)
                    } else {
                        while line.ends_with('\n') || line.ends_with('\r') {
                            line.pop();
                        }
                        Ok(Some(line))
                    }
                }
                _ => Err(mlua::Error::runtime("supported read formats are *a and *l")),
            }
        })?,
    )?;
    let rewind_cursor = Arc::clone(&cursor);
    table.set(
        "lines",
        lua.create_function(move |lua, _self: Table| {
            rewind_cursor
                .lock()
                .seek(SeekFrom::Start(0))
                .map_err(mlua::Error::external)?;
            let iterator_cursor = Arc::clone(&rewind_cursor);
            lua.create_function(move |_, ()| {
                let mut line = String::new();
                let read = iterator_cursor
                    .lock()
                    .read_line(&mut line)
                    .map_err(mlua::Error::external)?;
                if read == 0 {
                    return Ok(None::<String>);
                }
                while line.ends_with('\n') || line.ends_with('\r') {
                    line.pop();
                }
                Ok(Some(line))
            })
        })?,
    )?;
    table.set("exit_code", exit_code)?;
    table.set("close", lua.create_function(|_, _self: Table| Ok(true))?)?;
    Ok(table)
}

fn lfs_table(lua: &Lua, state: &Arc<RuntimeState>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let dir_state = Arc::clone(state);
    table.set(
        "dir",
        lua.create_function(move |lua, value: String| {
            dir_state.host_call().map_err(mlua::Error::external)?;
            let path = dir_state
                .guard
                .resolve_existing(&value)
                .map_err(mlua::Error::external)?;
            dir_state
                .enforce_read_path(&path, "enumerate directory")
                .map_err(mlua::Error::external)?;
            let entries = dir_state.guard.list(&path).map_err(mlua::Error::external)?;
            let names = Arc::new(
                entries
                    .into_iter()
                    .map(|entry| entry.name)
                    .collect::<Vec<_>>(),
            );
            let index = Arc::new(AtomicU32::new(0));
            lua.create_function(move |_, ()| {
                let current =
                    usize::try_from(index.fetch_add(1, Ordering::Relaxed)).unwrap_or(usize::MAX);
                Ok(names.get(current).cloned())
            })
        })?,
    )?;

    let attributes_state = Arc::clone(state);
    table.set(
        "attributes",
        lua.create_function(move |lua, value: String| {
            attributes_state
                .host_call()
                .map_err(mlua::Error::external)?;
            let path = attributes_state
                .guard
                .resolve_existing(&value)
                .map_err(mlua::Error::external)?;
            attributes_state
                .enforce_read_path(&path, "read file attributes")
                .map_err(mlua::Error::external)?;
            let metadata = fs::metadata(path.path()).map_err(mlua::Error::external)?;
            let result = lua.create_table()?;
            result.set(
                "mode",
                if metadata.is_dir() {
                    "directory"
                } else {
                    "file"
                },
            )?;
            result.set("size", metadata.len())?;
            result.set(
                "modification",
                metadata
                    .modified()
                    .ok()
                    .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
                    .map(|value| value.as_secs()),
            )?;
            Ok(result)
        })?,
    )?;
    table.set_readonly(true);
    Ok(table)
}

fn json_table(lua: &Lua) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set(
        "encode",
        lua.create_function(|_, value: Value| {
            let json = lua_value_to_json(value, 0)?;
            serde_json::to_string(&json).map_err(mlua::Error::external)
        })?,
    )?;
    table.set(
        "decode",
        lua.create_function(|lua, source: String| {
            let json: JsonValue = serde_json::from_str(&source).map_err(mlua::Error::external)?;
            json_to_lua(lua, json, 0)
        })?,
    )?;
    table.set_readonly(true);
    Ok(table)
}

fn lua_value_to_json(value: Value, depth: usize) -> mlua::Result<JsonValue> {
    if depth > 64 {
        return Err(mlua::Error::runtime("JSON nesting limit exceeded"));
    }
    match value {
        Value::Nil => Ok(JsonValue::Null),
        Value::Boolean(value) => Ok(JsonValue::Bool(value)),
        Value::Integer(value) => Ok(JsonValue::Number(value.into())),
        Value::Number(value) => serde_json::Number::from_f64(value)
            .map(JsonValue::Number)
            .ok_or_else(|| mlua::Error::runtime("JSON cannot encode NaN or infinity")),
        Value::String(value) => Ok(JsonValue::String(value.to_string_lossy())),
        Value::Table(table) => {
            let length = table.raw_len();
            let mut array = Vec::new();
            let mut object = serde_json::Map::new();
            let mut array_only = true;
            for pair in table.pairs::<Value, Value>() {
                let (key, value) = pair?;
                match key {
                    Value::Integer(index) if index >= 1 => {
                        let index = usize::try_from(index)
                            .map_err(|_| mlua::Error::runtime("JSON array index is too large"))?;
                        if index > length {
                            return Err(mlua::Error::runtime(
                                "JSON array indexes must be contiguous",
                            ));
                        }
                        if array.len() < index {
                            array.resize(index, JsonValue::Null);
                        }
                        array[index - 1] = lua_value_to_json(value, depth + 1)?;
                    }
                    Value::String(key) => {
                        array_only = false;
                        object.insert(key.to_string_lossy(), lua_value_to_json(value, depth + 1)?);
                    }
                    _ => {
                        return Err(mlua::Error::runtime(
                            "JSON object keys must be strings or contiguous positive integers",
                        ));
                    }
                }
            }
            if array_only {
                Ok(JsonValue::Array(array))
            } else if array.is_empty() {
                Ok(JsonValue::Object(object))
            } else {
                Err(mlua::Error::runtime(
                    "JSON table cannot mix array and object keys",
                ))
            }
        }
        other => Err(mlua::Error::runtime(format!(
            "JSON cannot encode {}",
            other.type_name()
        ))),
    }
}

fn json_to_lua(lua: &Lua, value: JsonValue, depth: usize) -> mlua::Result<Value> {
    if depth > 64 {
        return Err(mlua::Error::runtime("JSON nesting limit exceeded"));
    }
    match value {
        JsonValue::Null => Ok(Value::Nil),
        JsonValue::Bool(value) => Ok(Value::Boolean(value)),
        JsonValue::Number(value) => value
            .as_i64()
            .map(Value::Integer)
            .or_else(|| value.as_f64().map(Value::Number))
            .ok_or_else(|| mlua::Error::runtime("unsupported JSON number")),
        JsonValue::String(value) => Ok(Value::String(lua.create_string(&value)?)),
        JsonValue::Array(values) => {
            let table = lua.create_table_with_capacity(values.len(), 0)?;
            for (index, value) in values.into_iter().enumerate() {
                table.set(index + 1, json_to_lua(lua, value, depth + 1)?)?;
            }
            Ok(Value::Table(table))
        }
        JsonValue::Object(values) => {
            let table = lua.create_table_with_capacity(0, values.len())?;
            for (key, value) in values {
                table.set(key, json_to_lua(lua, value, depth + 1)?)?;
            }
            Ok(Value::Table(table))
        }
    }
}

fn lua_array_to_strings(table: &Table) -> mlua::Result<Vec<String>> {
    table
        .sequence_values::<Value>()
        .map(|value| value.map(|value| lua_value_to_string(&value)))
        .collect()
}

fn lua_value_to_string(value: &Value) -> String {
    match value {
        Value::Nil => "nil".to_owned(),
        Value::Boolean(value) => value.to_string(),
        Value::Integer(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::String(value) => value.to_string_lossy(),
        other => format!("<{}>", other.type_name()),
    }
}

fn verify_binary_identity(binary: &ResolvedBinary) -> Result<(), MiniAppRuntimeError> {
    let current = file_identity(&binary.path)
        .map_err(|_| MiniAppRuntimeError::BinaryUnavailable(binary.id.clone()))?;
    if current != binary.identity {
        return Err(MiniAppRuntimeError::BinaryUnavailable(binary.id.clone()));
    }
    Ok(())
}

#[cfg(test)]
fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(char::from(HEX[usize::from(byte >> 4)]));
        result.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest as _, Sha256};

    fn write_package(root: &std::path::Path, source: &str, permissions: &str) -> Arc<SkillPackage> {
        fs::write(root.join("main.lua"), source).expect("entrypoint");
        let hash = hex_lower(&Sha256::digest(source.as_bytes()));
        fs::write(
            root.join("skill.toml"),
            format!(
                r#"schema_version = 1
id = "workspace-inventory"
name = "Workspace Inventory"
version = "0.1.0"
description = "Lists files"
entrypoint = "main.lua"

[integrity]
entrypoint_sha256 = "{hash}"

[capabilities]
context_read = true
ui = true

[permissions]
{permissions}
"#
            ),
        )
        .expect("manifest");
        Arc::new(SkillPackage::load(root).expect("package"))
    }

    fn allow_all_broker() -> PermissionBroker {
        let (events, receiver) = flume::bounded(8);
        std::thread::spawn(move || {
            while let Ok(event) = receiver.recv() {
                if let MiniAppRuntimeEvent::PermissionRequested(prompt) = event {
                    let _ = prompt.allow_once();
                }
            }
        });
        PermissionBroker::new(events)
    }

    #[test]
    fn read_only_package_runs_in_fresh_sandbox() {
        let root = tempfile::tempdir().expect("root");
        fs::write(root.path().join("file.txt"), "data").expect("data");
        let package = write_package(
            root.path(),
            "local entries = host.files.list('.')\nprint('entries', #entries)",
            "fs_scope = \"cwd_recursive\"\nmax_level = \"read\"",
        );
        let result = execute(
            package.as_ref(),
            BTreeMap::new(),
            root.path().to_path_buf(),
            Vec::new(),
            Vec::new(),
            allow_all_broker(),
        )
        .expect("run");
        assert!(result.stdout.iter().any(|line| line.contains("entries")));
    }

    #[test]
    fn positional_arguments_are_visible_through_arg_and_host_context() {
        let root = tempfile::tempdir().expect("root");
        let package = write_package(
            root.path(),
            "local values = host.context.arguments()\nassert(arg[1] == 'first')\nassert(values[2] == 'second')\nprint(#values)",
            "fs_scope = \"cwd_recursive\"\nmax_level = \"read\"",
        );
        let result = execute(
            package.as_ref(),
            BTreeMap::new(),
            root.path().to_path_buf(),
            vec!["first".to_owned(), "second".to_owned()],
            Vec::new(),
            allow_all_broker(),
        )
        .expect("run");
        assert_eq!(
            result.arguments,
            vec!["first".to_owned(), "second".to_owned()]
        );
        assert!(result.stdout.iter().any(|line| line == "2"));
    }

    #[test]
    fn ordinary_print_output_does_not_consume_privileged_host_call_budget() {
        let root = tempfile::tempdir().expect("root");
        let source = "for index = 1, 40 do print('entry', index) end";
        fs::write(root.path().join("main.lua"), source).expect("entrypoint");
        let hash = hex_lower(&Sha256::digest(source.as_bytes()));
        fs::write(
            root.path().join("skill.toml"),
            format!(
                r#"schema_version = 1
id = "print-budget"
name = "Print Budget"
version = "0.1.0"
description = "Exercises bounded stdout"
entrypoint = "main.lua"

[integrity]
entrypoint_sha256 = "{hash}"

[capabilities]
context_read = false
ui = false

[permissions]
fs_scope = "cwd_recursive"
max_level = "read"

[limits]
max_host_calls = 1
"#
            ),
        )
        .expect("manifest");
        let package = Arc::new(SkillPackage::load(root.path()).expect("package"));
        let result = execute(
            package.as_ref(),
            BTreeMap::new(),
            root.path().to_path_buf(),
            Vec::new(),
            Vec::new(),
            allow_all_broker(),
        )
        .expect("print output should use the output budget");
        assert_eq!(result.stdout.len(), 40);
    }

    #[test]
    fn package_local_require_loads_hashed_lua_modules_only() {
        let root = tempfile::tempdir().expect("root");
        fs::write(
            root.path().join("helper.lua"),
            "return { value = 'from-module' }",
        )
        .expect("module");
        let package = write_package(
            root.path(),
            "local helper = require('helper')\nlocal json = require('json')\nlocal lfs = require('lfs')\nassert(json ~= nil and lfs ~= nil)\nprint(helper.value)",
            "fs_scope = \"cwd_recursive\"\nmax_level = \"read\"",
        );
        let result = execute(
            package.as_ref(),
            BTreeMap::new(),
            root.path().to_path_buf(),
            Vec::new(),
            Vec::new(),
            allow_all_broker(),
        )
        .expect("run");
        assert!(result.stdout.iter().any(|line| line == "from-module"));
    }

    #[test]
    fn require_does_not_load_unhashed_cache_or_log_modules() {
        let root = tempfile::tempdir().expect("root");
        fs::create_dir(root.path().join("cache")).expect("cache");
        fs::write(root.path().join("cache/hidden.lua"), "return true").expect("module");
        let package = write_package(
            root.path(),
            "local ok = pcall(require, 'cache.hidden')\nassert(ok == false)",
            "fs_scope = \"cwd_recursive\"\nmax_level = \"read\"",
        );
        execute(
            package.as_ref(),
            BTreeMap::new(),
            root.path().to_path_buf(),
            Vec::new(),
            Vec::new(),
            allow_all_broker(),
        )
        .expect("run");
    }

    #[test]
    fn getenv_exposes_only_benign_compatibility_variables() {
        assert!(safe_environment_variable("PATH"));
        assert!(safe_environment_variable("LC_ALL"));
        assert!(!safe_environment_variable("AWS_PROFILE"));
        assert!(!safe_environment_variable("CUSTOM_CREDENTIAL"));
        assert!(!safe_environment_variable("SSH_AUTH_SOCK"));
    }

    #[test]
    fn read_update_mode_does_not_create_a_missing_file() {
        let root = tempfile::tempdir().expect("root");
        let package = write_package(
            root.path(),
            "local file, err = io.open('missing.txt', 'r+')\nassert(file == nil)\nassert(err ~= nil)",
            "fs_scope = \"cwd_recursive\"\nmax_level = \"write\"",
        );
        execute(
            package.as_ref(),
            BTreeMap::new(),
            root.path().to_path_buf(),
            Vec::new(),
            Vec::new(),
            allow_all_broker(),
        )
        .expect("run");
        assert!(!root.path().join("missing.txt").exists());
    }

    #[test]
    fn update_file_handles_support_seek_and_lines_without_new_authority() {
        let root = tempfile::tempdir().expect("root");
        let package = write_package(
            root.path(),
            r"local file = assert(io.open('roundtrip.txt', 'w+'))
file:write('one\ntwo\n')
assert(file:seek('set', 0) == 0)
local lines = file:lines()
assert(lines() == 'one')
assert(lines() == 'two')
file:close()",
            "fs_scope = \"cwd_recursive\"\nmax_level = \"write\"",
        );
        execute(
            package.as_ref(),
            BTreeMap::new(),
            root.path().to_path_buf(),
            Vec::new(),
            Vec::new(),
            allow_all_broker(),
        )
        .expect("run");
    }

    #[test]
    fn forbidden_real_os_library_is_replaced_by_safe_shim() {
        let root = tempfile::tempdir().expect("root");
        let package = write_package(
            root.path(),
            "assert(os ~= nil)\nassert(os.execute ~= nil)\nassert(os.date ~= nil)\nassert(package ~= nil)\nassert(package.loadlib == nil)",
            "fs_scope = \"cwd_recursive\"\nmax_level = \"read\"",
        );
        execute(
            package.as_ref(),
            BTreeMap::new(),
            root.path().to_path_buf(),
            Vec::new(),
            Vec::new(),
            allow_all_broker(),
        )
        .expect("run");
    }
}
