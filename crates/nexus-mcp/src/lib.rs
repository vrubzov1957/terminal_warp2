//! Read-only MCP server and local stdio bridge support.
//!
//! The application process owns the [`ContextGateway`]. External MCP hosts
//! launch `nexus-mcp-stdio`, which forwards protocol messages over a protected
//! local Unix socket. No `SQLite` connection or GPUI entity crosses this boundary.

#[cfg(unix)]
use directories::ProjectDirs;
#[cfg(unix)]
use keyring::Entry;
use nexus_context::{
    ContextError, ContextGateway, ContextLimits, HistoryScope, RecentHistoryRequest,
};
use nexus_domain::McpServerConfig;
use nexus_policy::{AccessLevel, ActorKind, CapabilityClass, CapabilityGrant, ResourceScope};
use nexus_workspace_search::{WorkspaceSearchMode, WorkspaceSearchRequest};
#[cfg(unix)]
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
// The whole local MCP transport is a Unix-domain socket; its helpers are compiled out on
// Windows (see `start_local_server`), so their imports must be too, or `-D warnings` fails.
#[cfg(unix)]
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    thread,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use thiserror::Error;
#[cfg(unix)]
use uuid::Uuid;

const MCP_PROTOCOL_BASELINE: &str = "2025-11-25";
#[cfg(unix)]
const KEYCHAIN_SERVICE: &str = "NexusTerminal.MCP";
#[cfg(unix)]
const MAX_IPC_MESSAGE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, Error)]
pub enum McpError {
    #[error("MCP server is disabled")]
    Disabled,
    #[error("unable to determine Nexus runtime directory")]
    NoRuntimeDirectory,
    #[error("MCP Keychain error: {0}")]
    Keychain(String),
    #[error("MCP I/O error: {0}")]
    Io(String),
    #[error("MCP protocol error: {0}")]
    Protocol(String),
    #[error("MCP local app service is unavailable")]
    AppUnavailable,
    #[error("MCP is not supported on this platform")]
    UnsupportedPlatform,
}

#[cfg(unix)]
#[derive(Clone, Debug, Serialize, Deserialize)]
struct IpcRequest {
    token: String,
    message: Value,
}

#[derive(Clone, Debug)]
pub struct McpServer {
    config: McpServerConfig,
    gateway: ContextGateway,
    grants: Vec<CapabilityGrant>,
}

impl McpServer {
    #[must_use]
    pub fn new(config: McpServerConfig, gateway: ContextGateway) -> Self {
        let grants = grants_from_config(&config);
        Self {
            config,
            gateway,
            grants,
        }
    }

    #[must_use]
    pub fn handle(&self, request: &Value) -> Value {
        let notification = request.get("id").is_none();
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        if request.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return if notification {
                Value::Null
            } else {
                rpc_error(&id, -32600, "Invalid Request")
            };
        }
        let Some(method) = request.get("method").and_then(Value::as_str) else {
            return if notification {
                Value::Null
            } else {
                rpc_error(&id, -32600, "Invalid Request")
            };
        };
        let result = match method {
            "initialize" => Ok(json!({
                "protocolVersion": MCP_PROTOCOL_BASELINE,
                "capabilities": {
                    "resources": {"subscribe": false, "listChanged": false},
                    "tools": {"listChanged": false}
                },
                "serverInfo": {
                    "name": "nexus-terminal",
                    "version": env!("CARGO_PKG_VERSION")
                }
            })),
            "notifications/initialized" => return Value::Null,
            "ping" => Ok(json!({})),
            "resources/list" => Ok(json!({"resources": self.resources()})),
            "resources/read" => self.read_resource(request.get("params")),
            "tools/list" => Ok(json!({"tools": self.tools()})),
            "tools/call" => self.call_tool(request.get("params")),
            _ => Err((-32601, "Method not found".to_owned())),
        };
        if notification {
            return Value::Null;
        }
        match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, message)) => rpc_error(&id, code, &message),
        }
    }

    fn resources(&self) -> Vec<Value> {
        let mut resources = Vec::new();
        if self.config.allow_context_metadata {
            resources.push(json!({
                "uri": "nexus://context/active",
                "name": "Active Nexus context",
                "description": "Bounded metadata for the active Nexus terminal context.",
                "mimeType": "application/json"
            }));
        }
        if self.config.allow_command_history {
            resources.push(json!({
                "uri": "nexus://context/history/recent",
                "name": "Recent active-session history",
                "description": "Bounded user command history for the active session.",
                "mimeType": "application/json"
            }));
        }
        resources
    }

    fn tools(&self) -> Vec<Value> {
        let mut tools = Vec::new();
        if self.config.allow_context_metadata {
            tools.push(tool(
                "nexus_get_active_context",
                "Get active Nexus context",
                &json!({"type": "object", "properties": {}, "additionalProperties": false}),
            ));
        }
        if self.config.allow_command_history {
            tools.push(tool(
                "nexus_get_recent_history",
                "Get bounded recent user commands from the active session or workspace",
                &json!({
                    "type": "object",
                    "properties": {
                        "scope": {"type": "string", "enum": ["active_session", "active_tab", "workspace"]},
                        "limit": {"type": "integer", "minimum": 1, "maximum": 500},
                        "failures_only": {"type": "boolean"}
                    },
                    "additionalProperties": false
                }),
            ));
            tools.push(tool(
                "nexus_search_history",
                "Search bounded Nexus command history",
                &json!({
                    "type": "object",
                    "required": ["query"],
                    "properties": {
                        "query": {"type": "string", "maxLength": 4096},
                        "scope": {"type": "string", "enum": ["active_session", "active_tab", "workspace"]},
                        "limit": {"type": "integer", "minimum": 1, "maximum": 500},
                        "failures_only": {"type": "boolean"}
                    },
                    "additionalProperties": false
                }),
            ));
        }
        if self.config.allow_workspace_search {
            tools.push(tool(
                "nexus_search_workspace",
                "Search text and paths inside the active Project Workspace",
                &json!({
                    "type": "object",
                    "required": ["query"],
                    "properties": {
                        "query": {"type": "string", "maxLength": 4096},
                        "mode": {"type": "string", "enum": ["content", "path", "combined"]},
                        "limit": {"type": "integer", "minimum": 1, "maximum": 1000}
                    },
                    "additionalProperties": false
                }),
            ));
        }
        if self.config.allow_failure_summary {
            tools.push(tool(
                "nexus_get_last_failure",
                "Get the most recent failed user command in the active session",
                &json!({"type": "object", "properties": {}, "additionalProperties": false}),
            ));
        }
        tools
    }

    fn read_resource(&self, params: Option<&Value>) -> Result<Value, (i64, String)> {
        let params = params.ok_or_else(|| (-32602, "Missing resource params".to_owned()))?;
        validate_arguments(params, &["uri"])?;
        let uri = params
            .get("uri")
            .and_then(Value::as_str)
            .ok_or_else(|| (-32602, "Missing resource URI".to_owned()))?;
        let content = match uri {
            "nexus://context/active" if self.config.allow_context_metadata => serde_json::to_value(
                self.gateway
                    .active_context(
                        ActorKind::McpIntegration,
                        &self.grants,
                        self.config.disclose_absolute_paths,
                        self.config.disclose_host_labels,
                    )
                    .map_err(|error| context_rpc_error(&error))?,
            )
            .map_err(|error| (-32603, error.to_string()))?,
            "nexus://context/history/recent" if self.config.allow_command_history => {
                serde_json::to_value(self.recent_history("active_session", "", false, None)?)
                    .map_err(|error| (-32603, error.to_string()))?
            }
            _ => return Err((-32004, "Resource not found or not granted".to_owned())),
        };
        Ok(json!({
            "contents": [{
                "uri": uri,
                "mimeType": "application/json",
                "text": serde_json::to_string(&content).unwrap_or_else(|_| "{}".to_owned())
            }]
        }))
    }

    fn call_tool(&self, params: Option<&Value>) -> Result<Value, (i64, String)> {
        let params = params.ok_or_else(|| (-32602, "Missing tool call params".to_owned()))?;
        validate_arguments(params, &["name", "arguments"])?;
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| (-32602, "Missing tool name".to_owned()))?;
        let arguments = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let result = match name {
            "nexus_get_active_context" if self.config.allow_context_metadata => {
                validate_arguments(&arguments, &[])?;
                serde_json::to_value(
                    self.gateway
                        .active_context(
                            ActorKind::McpIntegration,
                            &self.grants,
                            self.config.disclose_absolute_paths,
                            self.config.disclose_host_labels,
                        )
                        .map_err(|error| context_rpc_error(&error))?,
                )
            }
            "nexus_get_recent_history" if self.config.allow_command_history => {
                validate_arguments(&arguments, &["scope", "limit", "failures_only"])?;
                let scope = history_scope_arg(&arguments)?.unwrap_or("active_session");
                let limit = usize_arg(&arguments, "limit", 1, 500)?;
                let failures = bool_arg(&arguments, "failures_only")?.unwrap_or(false);
                serde_json::to_value(self.recent_history(scope, "", failures, limit)?)
            }
            "nexus_search_history" if self.config.allow_command_history => {
                validate_arguments(&arguments, &["query", "scope", "limit", "failures_only"])?;
                let query = required_string_arg(&arguments, "query")?;
                let scope = history_scope_arg(&arguments)?.unwrap_or("workspace");
                let limit = usize_arg(&arguments, "limit", 1, 500)?;
                let failures = bool_arg(&arguments, "failures_only")?.unwrap_or(false);
                serde_json::to_value(self.recent_history(scope, query, failures, limit)?)
            }
            "nexus_search_workspace" if self.config.allow_workspace_search => {
                validate_arguments(&arguments, &["query", "mode", "limit"])?;
                let query = required_string_arg(&arguments, "query")?;
                let mode =
                    workspace_search_mode_arg(&arguments)?.unwrap_or(WorkspaceSearchMode::Combined);
                let limit = usize_arg(&arguments, "limit", 1, 1_000)?
                    .unwrap_or(self.config.max_items)
                    .min(self.config.max_items);
                let mut request = WorkspaceSearchRequest::interactive(PathBuf::new(), query);
                request.mode = mode;
                request.max_results = limit;
                serde_json::to_value(
                    self.gateway
                        .search_workspace(
                            ActorKind::McpIntegration,
                            &self.grants,
                            request,
                            ContextLimits {
                                max_items: limit,
                                max_bytes: self.config.max_bytes,
                                timeout: Duration::from_secs(2),
                            },
                        )
                        .map_err(|error| context_rpc_error(&error))?,
                )
            }
            "nexus_get_last_failure" if self.config.allow_failure_summary => {
                validate_arguments(&arguments, &[])?;
                serde_json::to_value(self.recent_history("active_session", "", true, Some(1))?)
            }
            _ => return Err((-32003, "Tool is not granted by the MCP profile".to_owned())),
        }
        .map_err(|error| (-32603, error.to_string()))?;
        Ok(json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string(&result).unwrap_or_else(|_| "{}".to_owned())
            }],
            "structuredContent": result,
            "isError": false
        }))
    }

    fn recent_history(
        &self,
        scope: &str,
        query: &str,
        failures_only: bool,
        requested_limit: Option<usize>,
    ) -> Result<nexus_context::ContextEnvelope<Vec<nexus_context::HistoryItem>>, (i64, String)>
    {
        let scope = match scope {
            "active_tab" => HistoryScope::ActiveTabLineage,
            "workspace" => HistoryScope::ActiveWorkspace,
            _ => HistoryScope::ActiveSession,
        };
        self.gateway
            .recent_history(RecentHistoryRequest {
                actor: ActorKind::McpIntegration,
                scope,
                query: query.to_owned(),
                failures_only,
                user_commands_only: true,
                limits: ContextLimits {
                    max_items: requested_limit
                        .unwrap_or(self.config.max_items)
                        .min(self.config.max_items),
                    max_bytes: self.config.max_bytes,
                    timeout: Duration::from_millis(500),
                },
                grants: self.grants.clone(),
                disclose_absolute_paths: self.config.disclose_absolute_paths,
            })
            .map_err(|error| context_rpc_error(&error))
    }
}

fn tool(name: &str, description: &str, input_schema: &Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema
    })
}

fn grants_from_config(config: &McpServerConfig) -> Vec<CapabilityGrant> {
    let mut grants = Vec::new();
    let mut push = |enabled: bool, class: CapabilityClass| {
        if enabled {
            grants.push(CapabilityGrant {
                class,
                max_level: AccessLevel::Read,
                scope: ResourceScope::ActiveContext,
                approval_required: false,
            });
        }
    };
    push(
        config.allow_context_metadata,
        CapabilityClass::ContextMetadata,
    );
    push(
        config.allow_command_history,
        CapabilityClass::CommandHistory,
    );
    push(
        config.allow_workspace_search,
        CapabilityClass::WorkspaceSearch,
    );
    push(
        config.allow_failure_summary,
        CapabilityClass::CommandHistory,
    );
    push(config.allow_block_output, CapabilityClass::BlockOutput);
    grants
}

fn validate_arguments(arguments: &Value, allowed: &[&str]) -> Result<(), (i64, String)> {
    let object = arguments
        .as_object()
        .ok_or_else(|| (-32602, "Tool arguments must be a JSON object".to_owned()))?;
    if let Some(unexpected) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err((-32602, format!("Unexpected tool argument: {unexpected}")));
    }
    Ok(())
}

fn required_string_arg<'a>(arguments: &'a Value, key: &str) -> Result<&'a str, (i64, String)> {
    let value = string_arg(arguments, key)?
        .ok_or_else(|| (-32602, format!("Missing string argument: {key}")))?;
    if value.is_empty() || value.len() > 4_096 || value.contains('\0') {
        return Err((-32602, format!("Invalid string argument: {key}")));
    }
    Ok(value)
}

fn string_arg<'a>(arguments: &'a Value, key: &str) -> Result<Option<&'a str>, (i64, String)> {
    match arguments.get(key) {
        None => Ok(None),
        Some(value) => value
            .as_str()
            .map(Some)
            .ok_or_else(|| (-32602, format!("Argument {key} must be a string"))),
    }
}

fn history_scope_arg(arguments: &Value) -> Result<Option<&str>, (i64, String)> {
    let scope = string_arg(arguments, "scope")?;
    if scope.is_some_and(|value| !matches!(value, "active_session" | "active_tab" | "workspace")) {
        return Err((-32602, "Invalid history scope".to_owned()));
    }
    Ok(scope)
}

fn workspace_search_mode_arg(
    arguments: &Value,
) -> Result<Option<WorkspaceSearchMode>, (i64, String)> {
    string_arg(arguments, "mode")?
        .map(|mode| match mode {
            "content" => Ok(WorkspaceSearchMode::Content),
            "path" => Ok(WorkspaceSearchMode::Path),
            "combined" => Ok(WorkspaceSearchMode::Combined),
            _ => Err((-32602, "Invalid workspace search mode".to_owned())),
        })
        .transpose()
}

fn usize_arg(
    arguments: &Value,
    key: &str,
    minimum: usize,
    maximum: usize,
) -> Result<Option<usize>, (i64, String)> {
    let Some(value) = arguments.get(key) else {
        return Ok(None);
    };
    let parsed = value
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| (-32602, format!("Argument {key} must be an integer")))?;
    if !(minimum..=maximum).contains(&parsed) {
        return Err((-32602, format!("Argument {key} is outside allowed bounds")));
    }
    Ok(Some(parsed))
}

fn bool_arg(arguments: &Value, key: &str) -> Result<Option<bool>, (i64, String)> {
    match arguments.get(key) {
        None => Ok(None),
        Some(value) => value
            .as_bool()
            .map(Some)
            .ok_or_else(|| (-32602, format!("Argument {key} must be a boolean"))),
    }
}

fn context_rpc_error(error: &ContextError) -> (i64, String) {
    match error {
        ContextError::PermissionDenied => (-32003, error.to_string()),
        ContextError::NoActiveContext => (-32004, error.to_string()),
        ContextError::Timeout => (-32008, error.to_string()),
        ContextError::History(_) | ContextError::WorkspaceSearch(_) => (-32603, error.to_string()),
    }
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message}
    })
}

#[derive(Clone, Debug)]
pub struct McpRuntimeHandle {
    running: Arc<AtomicBool>,
    socket_path: PathBuf,
}

impl Drop for McpRuntimeHandle {
    fn drop(&mut self) {
        if Arc::strong_count(&self.running) <= 2 {
            self.running.store(false, Ordering::Release);
            let _ = wake_listener(&self.socket_path);
        }
    }
}

pub fn start_local_server(
    config: McpServerConfig,
    gateway: ContextGateway,
) -> Result<Option<McpRuntimeHandle>, McpError> {
    if !config.enabled {
        return Ok(None);
    }
    if config.protocol_baseline != MCP_PROTOCOL_BASELINE {
        return Err(McpError::Protocol(format!(
            "unsupported MCP protocol baseline {}; expected {MCP_PROTOCOL_BASELINE}",
            config.protocol_baseline
        )));
    }
    #[cfg(unix)]
    {
        start_unix_server(config, gateway).map(Some)
    }
    #[cfg(not(unix))]
    {
        let _ = (config, gateway);
        Err(McpError::UnsupportedPlatform)
    }
}

#[cfg(unix)]
fn start_unix_server(
    config: McpServerConfig,
    gateway: ContextGateway,
) -> Result<McpRuntimeHandle, McpError> {
    use std::os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    };

    let socket_path = socket_path(&config.profile_id)?;
    if let Some(parent) = socket_path.parent() {
        fs::create_dir_all(parent).map_err(|error| McpError::Io(error.to_string()))?;
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700))
            .map_err(|error| McpError::Io(error.to_string()))?;
    }
    if socket_path.exists() {
        if UnixStream::connect(&socket_path).is_ok() {
            return Err(McpError::Io(format!(
                "MCP profile {} is already served by another Nexus process",
                config.profile_id
            )));
        }
        fs::remove_file(&socket_path).map_err(|error| McpError::Io(error.to_string()))?;
    }
    let listener =
        UnixListener::bind(&socket_path).map_err(|error| McpError::Io(error.to_string()))?;
    fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o600))
        .map_err(|error| McpError::Io(error.to_string()))?;
    listener
        .set_nonblocking(true)
        .map_err(|error| McpError::Io(error.to_string()))?;
    let token = load_or_create_token(&config.profile_id)?;
    let server = McpServer::new(config, gateway);
    let running = Arc::new(AtomicBool::new(true));
    let worker_running = Arc::clone(&running);
    let worker_path = socket_path.clone();
    thread::Builder::new()
        .name("nexus-mcp-ipc".to_owned())
        .spawn(move || {
            while worker_running.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => handle_ipc_stream(stream, &token, &server),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(error) => {
                        eprintln!("nexus MCP IPC stopped: {error}");
                        break;
                    }
                }
            }
            let _ = fs::remove_file(worker_path);
        })
        .map_err(|error| McpError::Io(error.to_string()))?;
    Ok(McpRuntimeHandle {
        running,
        socket_path,
    })
}

#[cfg(unix)]
fn handle_ipc_stream(stream: std::os::unix::net::UnixStream, token: &str, server: &McpServer) {
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let reader = BufReader::new(stream);
    let mut line = String::new();
    if reader
        .take((MAX_IPC_MESSAGE_BYTES + 1) as u64)
        .read_line(&mut line)
        .is_err()
        || line.len() > MAX_IPC_MESSAGE_BYTES
    {
        return;
    }
    let response = match serde_json::from_str::<IpcRequest>(&line) {
        Ok(request) if constant_time_eq(request.token.as_bytes(), token.as_bytes()) => {
            server.handle(&request.message)
        }
        Ok(_) => rpc_error(&Value::Null, -32003, "Invalid MCP integration capability"),
        Err(error) => rpc_error(
            &Value::Null,
            -32700,
            &format!("Invalid IPC message: {error}"),
        ),
    };
    let _ = serde_json::to_writer(&mut writer, &response);
    let _ = writer.write_all(b"\n");
    let _ = writer.flush();
}

pub fn bridge_request(profile_id: &str, message: Value) -> Result<Value, McpError> {
    #[cfg(unix)]
    {
        use std::os::unix::net::UnixStream;
        let path = socket_path(profile_id)?;
        let token = load_token(profile_id)?;
        let mut stream = UnixStream::connect(path).map_err(|_| McpError::AppUnavailable)?;
        let request = IpcRequest { token, message };
        serde_json::to_writer(&mut stream, &request)
            .map_err(|error| McpError::Protocol(error.to_string()))?;
        stream
            .write_all(b"\n")
            .map_err(|error| McpError::Io(error.to_string()))?;
        stream
            .flush()
            .map_err(|error| McpError::Io(error.to_string()))?;
        let mut line = String::new();
        BufReader::new(stream)
            .take((MAX_IPC_MESSAGE_BYTES + 1) as u64)
            .read_line(&mut line)
            .map_err(|error| McpError::Io(error.to_string()))?;
        if line.len() > MAX_IPC_MESSAGE_BYTES {
            return Err(McpError::Protocol(
                "MCP response exceeds Nexus limit".to_owned(),
            ));
        }
        if line.is_empty() {
            return Err(McpError::Protocol(
                "Nexus MCP bridge returned an empty response".to_owned(),
            ));
        }
        serde_json::from_str(&line).map_err(|error| McpError::Protocol(error.to_string()))
    }
    #[cfg(not(unix))]
    {
        let _ = (profile_id, message);
        Err(McpError::UnsupportedPlatform)
    }
}

#[cfg(unix)]
fn runtime_dir() -> Result<PathBuf, McpError> {
    ProjectDirs::from("dev", "nexus", "NexusTerminal")
        .map(|dirs| dirs.data_local_dir().join("runtime").join("mcp"))
        .ok_or(McpError::NoRuntimeDirectory)
}

#[cfg(unix)]
fn socket_path(profile_id: &str) -> Result<PathBuf, McpError> {
    let safe = profile_id
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
        .take(64)
        .collect::<String>();
    if safe.is_empty() || safe != profile_id {
        return Err(McpError::Protocol(
            "MCP profile id may contain only ASCII letters, digits, '-' and '_'".to_owned(),
        ));
    }
    Ok(runtime_dir()?.join(format!("{safe}.sock")))
}

#[cfg(unix)]
fn load_or_create_token(profile_id: &str) -> Result<String, McpError> {
    if let Ok(token) = load_token(profile_id) {
        Ok(token)
    } else {
        let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let entry = Entry::new(KEYCHAIN_SERVICE, profile_id)
            .map_err(|error| McpError::Keychain(error.to_string()))?;
        entry
            .set_password(&token)
            .map_err(|error| McpError::Keychain(error.to_string()))?;
        Ok(token)
    }
}

#[cfg(unix)]
fn load_token(profile_id: &str) -> Result<String, McpError> {
    let entry = Entry::new(KEYCHAIN_SERVICE, profile_id)
        .map_err(|error| McpError::Keychain(error.to_string()))?;
    entry
        .get_password()
        .map_err(|error| McpError::Keychain(error.to_string()))
}

#[cfg(unix)]
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0_u8, |difference, (left, right)| {
            difference | (*left ^ *right)
        })
        == 0
}

#[cfg(unix)]
fn wake_listener(path: &Path) -> std::io::Result<()> {
    use std::os::unix::net::UnixStream;
    let _ = UnixStream::connect(path)?;
    Ok(())
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)] // Windows stub: no Unix-domain sockets to wake.
fn wake_listener(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_context::ActiveContextSnapshot;
    use nexus_domain::{HistoryConfig, SessionId};
    use nexus_history::HistoryService;
    use nexus_workspace_search::WorkspaceSearchService;
    use pretty_assertions::assert_eq;

    fn server() -> McpServer {
        let gateway = ContextGateway::new(
            HistoryService::open(HistoryConfig {
                record: false,
                ..HistoryConfig::default()
            }),
            WorkspaceSearchService,
        );
        gateway.update_active_context(ActiveContextSnapshot {
            session_id: Some(SessionId::new()),
            workspace_name: Some("Nexus".to_owned()),
            ..ActiveContextSnapshot::default()
        });
        McpServer::new(
            McpServerConfig {
                enabled: true,
                allow_context_metadata: true,
                ..McpServerConfig::default()
            },
            gateway,
        )
    }

    #[test]
    fn initialize_declares_only_read_only_resources_and_tools() {
        let response = server().handle(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {}
        }));
        assert_eq!(response["result"]["protocolVersion"], "2025-11-25");
        assert!(response["result"]["capabilities"]["tools"].is_object());
    }

    #[test]
    fn unknown_mutating_tool_is_denied() {
        let response = server().handle(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {"name": "run_command", "arguments": {"command": "rm -rf /"}}
        }));
        assert_eq!(response["error"]["code"], -32003);
    }

    #[test]
    fn notifications_do_not_produce_protocol_responses() {
        let response = server().handle(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }));
        assert!(response.is_null());
    }

    #[test]
    fn tool_arguments_are_validated_locally_before_dispatch() {
        let response = server().handle(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "nexus_get_active_context",
                "arguments": {"unexpected": true}
            }
        }));
        assert_eq!(response["error"]["code"], -32602);
    }

    #[cfg(unix)]
    #[test]
    fn unsafe_profile_ids_are_rejected_before_path_construction() {
        let error = socket_path("../other-profile").expect_err("invalid profile id");
        assert!(matches!(error, McpError::Protocol(_)));
    }

    #[cfg(unix)]
    #[test]
    fn token_comparison_is_length_and_content_sensitive() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
