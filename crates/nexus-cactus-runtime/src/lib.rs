//! Narrow, dynamically-loaded Cactus Engine FFI boundary.
//!
//! Cactus is optional at runtime. The application can compile and run without a
//! Cactus library or Needle bundle; discovery failure is surfaced as a normal
//! `RuntimeUnavailable` state to the higher-level intent service.
#![allow(unsafe_code)]

use serde::Deserialize;
use serde_json::Value;
use std::{
    env,
    ffi::{CStr, CString, c_char, c_int, c_void},
    fs,
    path::{Path, PathBuf},
    ptr,
    time::Instant,
};
use thiserror::Error;

const RESPONSE_BUFFER_BYTES: usize = 64 * 1024;
const CACTUS_LOG_INFO: c_int = 1;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimePaths {
    pub library: PathBuf,
    pub model: PathBuf,
}

impl RuntimePaths {
    #[must_use]
    pub fn discover() -> Option<Self> {
        let model = discover_model_path()?;
        let library = discover_library_path()?;
        Some(Self { library, model })
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct CompletionResponse {
    #[serde(default)]
    pub success: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub cloud_handoff: bool,
    #[serde(default)]
    pub response: Option<String>,
    #[serde(default)]
    pub function_calls: Vec<FunctionCall>,
    #[serde(default)]
    pub confidence: Option<f32>,
    #[serde(default)]
    pub confidence_threshold: Option<f32>,
    #[serde(default)]
    pub time_to_first_token_ms: Option<f32>,
    #[serde(default)]
    pub total_time_ms: Option<f32>,
    #[serde(default)]
    pub prefill_tps: Option<f32>,
    #[serde(default)]
    pub decode_tps: Option<f32>,
    #[serde(default)]
    pub ram_usage_mb: Option<f32>,
    #[serde(default)]
    pub prefill_tokens: Option<u32>,
    #[serde(default)]
    pub decode_tokens: Option<u32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FunctionCall {
    pub name: String,
    #[serde(default)]
    pub arguments: Value,
}

#[derive(Debug, Error)]
pub enum CactusError {
    #[error("Cactus runtime is unavailable: {0}")]
    Unavailable(String),
    #[error("Cactus model initialization failed: {0}")]
    Initialization(String),
    #[error("Cactus inference failed: {0}")]
    Inference(String),
    #[error("Cactus returned invalid JSON: {0}")]
    InvalidResponse(String),
}

type CactusModel = *mut c_void;
type CactusInit = unsafe extern "C" fn(*const c_char, *const c_char, bool) -> CactusModel;
type CactusComplete = unsafe extern "C" fn(
    CactusModel,
    *const c_char,
    *mut c_char,
    usize,
    *const c_char,
    *const c_char,
    Option<CactusTokenCallback>,
    *mut c_void,
    *const u8,
    usize,
) -> c_int;
type CactusDestroy = unsafe extern "C" fn(CactusModel);
type CactusReset = unsafe extern "C" fn(CactusModel);
type CactusStop = unsafe extern "C" fn(CactusModel);
type CactusLastError = unsafe extern "C" fn() -> *const c_char;
type CactusLogSetLevel = unsafe extern "C" fn(c_int);
type CactusLogSetCallback = unsafe extern "C" fn(Option<CactusLogCallback>, *mut c_void);
type CactusTelemetryShutdown = unsafe extern "C" fn();
type CactusTokenCallback = unsafe extern "C" fn(*const c_char, u32, *mut c_void);
type CactusLogCallback = unsafe extern "C" fn(c_int, *const c_char, *const c_char, *mut c_void);

struct Api {
    init: CactusInit,
    complete: CactusComplete,
    destroy: CactusDestroy,
    reset: CactusReset,
    stop: CactusStop,
    last_error: CactusLastError,
    log_set_level: CactusLogSetLevel,
    log_set_callback: CactusLogSetCallback,
    telemetry_shutdown: CactusTelemetryShutdown,
}

pub struct CactusRuntime {
    library: DynamicLibrary,
    api: Api,
    model: CactusModel,
    paths: RuntimePaths,
}

impl std::fmt::Debug for CactusRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CactusRuntime")
            .field("library", &self.paths.library)
            .field("model", &self.paths.model)
            .finish_non_exhaustive()
    }
}

impl CactusRuntime {
    pub fn discover_and_load() -> Result<Self, CactusError> {
        let Some(paths) = RuntimePaths::discover() else {
            return Err(CactusError::Unavailable(
                "set NEXUS_CACTUS_LIBRARY/NEXUS_NEEDLE_MODEL, run `just run` to restore a previous pinned cache, or run scripts/setup-cactus-needle.sh after reviewing the Cactus license"
                    .to_owned(),
            ));
        };
        Self::load(paths)
    }

    pub fn load(paths: RuntimePaths) -> Result<Self, CactusError> {
        tracing::info!(
            target: "nexus::cactus",
            library = %paths.library.display(),
            model = %paths.model.display(),
            "initializing local Cactus/Needle runtime"
        );
        let started = Instant::now();
        let library = DynamicLibrary::open(&paths.library)
            .map_err(|error| CactusError::Unavailable(error.to_string()))?;
        let api = unsafe {
            Api {
                init: library.symbol(b"cactus_init\0")?,
                complete: library.symbol(b"cactus_complete\0")?,
                destroy: library.symbol(b"cactus_destroy\0")?,
                reset: library.symbol(b"cactus_reset\0")?,
                stop: library.symbol(b"cactus_stop\0")?,
                last_error: library.symbol(b"cactus_get_last_error\0")?,
                log_set_level: library.symbol(b"cactus_log_set_level\0")?,
                log_set_callback: library.symbol(b"cactus_log_set_callback\0")?,
                telemetry_shutdown: library.symbol(b"cactus_telemetry_shutdown\0")?,
            }
        };
        unsafe {
            (api.log_set_level)(CACTUS_LOG_INFO);
            (api.log_set_callback)(Some(cactus_log_bridge), ptr::null_mut());
            // Cactus documents engine telemetry as opt-out. Nexus command tips are a strictly
            // local feature, so shut down that subsystem before model initialization. Requiring
            // this symbol also prevents silently loading an older runtime without this privacy
            // control. Cloud handoff is independently disabled in every completion request.
            (api.telemetry_shutdown)();
        }
        tracing::info!(
            target: "nexus::cactus",
            "Cactus native logging bridged to tracing; telemetry subsystem shut down before model initialization; cloud handoff disabled per request"
        );
        let model_path = path_to_cstring(&paths.model)?;
        let model = unsafe { (api.init)(model_path.as_ptr(), ptr::null(), false) };
        if model.is_null() {
            return Err(CactusError::Initialization(last_error_message(&api)));
        }
        tracing::info!(
            target: "nexus::cactus",
            load_ms = started.elapsed().as_millis(),
            "Cactus Needle model initialized"
        );
        Ok(Self {
            library,
            api,
            model,
            paths,
        })
    }

    pub fn complete(
        &mut self,
        messages_json: &str,
        options_json: &str,
        tools_json: &str,
    ) -> Result<CompletionResponse, CactusError> {
        let messages = CString::new(messages_json)
            .map_err(|_| CactusError::Inference("messages contain NUL".to_owned()))?;
        let options = CString::new(options_json)
            .map_err(|_| CactusError::Inference("options contain NUL".to_owned()))?;
        let tools = CString::new(tools_json)
            .map_err(|_| CactusError::Inference("tools contain NUL".to_owned()))?;
        let mut response = vec![0_u8; RESPONSE_BUFFER_BYTES];
        let started = Instant::now();
        tracing::info!(
            target: "nexus::cactus",
            message_bytes = messages_json.len(),
            tool_bytes = tools_json.len(),
            "calling cactus_complete for Needle command intent"
        );
        let written = unsafe {
            (self.api.complete)(
                self.model,
                messages.as_ptr(),
                response.as_mut_ptr().cast::<c_char>(),
                response.len(),
                options.as_ptr(),
                tools.as_ptr(),
                None,
                ptr::null_mut(),
                ptr::null(),
                0,
            )
        };
        if written < 0 {
            return Err(CactusError::Inference(last_error_message(&self.api)));
        }
        let written = usize::try_from(written)
            .map_err(|_| CactusError::Inference("negative response size".to_owned()))?;
        if written >= response.len() {
            return Err(CactusError::Inference(
                "response exceeded the bounded 64 KiB buffer".to_owned(),
            ));
        }
        response.truncate(written);
        while response.last().is_some_and(|byte| *byte == 0) {
            response.pop();
        }
        let parsed: CompletionResponse = serde_json::from_slice(&response).map_err(|error| {
            CactusError::InvalidResponse(format!("{error}; response_bytes={written}"))
        })?;
        tracing::info!(
            target: "nexus::cactus",
            elapsed_ms = started.elapsed().as_millis(),
            success = parsed.success,
            cloud_handoff = parsed.cloud_handoff,
            confidence = parsed.confidence,
            function_calls = parsed.function_calls.len(),
            engine_total_ms = parsed.total_time_ms,
            engine_prefill_tps = parsed.prefill_tps,
            engine_decode_tps = parsed.decode_tps,
            engine_ram_mb = parsed.ram_usage_mb,
            "cactus_complete finished"
        );
        if parsed.cloud_handoff {
            return Err(CactusError::Inference(
                "Cactus reported a cloud handoff although Nexus disables auto_handoff".to_owned(),
            ));
        }
        if !parsed.success {
            return Err(CactusError::Inference(
                parsed
                    .error
                    .clone()
                    .unwrap_or_else(|| "unknown Cactus error".to_owned()),
            ));
        }
        Ok(parsed)
    }

    pub fn reset(&mut self) {
        unsafe { (self.api.reset)(self.model) };
    }

    pub fn stop(&mut self) {
        unsafe { (self.api.stop)(self.model) };
    }

    #[must_use]
    pub fn paths(&self) -> &RuntimePaths {
        &self.paths
    }
}

impl Drop for CactusRuntime {
    fn drop(&mut self) {
        tracing::info!(target: "nexus::cactus", "shutting down local Cactus/Needle runtime");
        unsafe {
            (self.api.log_set_callback)(None, ptr::null_mut());
            (self.api.destroy)(self.model);
        }
        // Keep the dynamic library alive until after model destruction.
        let _ = &self.library;
    }
}

fn path_to_cstring(path: &Path) -> Result<CString, CactusError> {
    CString::new(path.to_string_lossy().as_bytes()).map_err(|_| {
        CactusError::Initialization(format!("model path contains NUL: {}", path.display()))
    })
}

fn last_error_message(api: &Api) -> String {
    let ptr = unsafe { (api.last_error)() };
    if ptr.is_null() {
        return "Cactus did not expose a last-error message".to_owned();
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

unsafe extern "C" fn cactus_log_bridge(
    level: c_int,
    component: *const c_char,
    message: *const c_char,
    _user_data: *mut c_void,
) {
    let component = c_string_lossy(component);
    let message = c_string_lossy(message);
    match level {
        0 => tracing::debug!(target: "nexus::cactus", cactus_component = %component, "{message}"),
        1 => tracing::info!(target: "nexus::cactus", cactus_component = %component, "{message}"),
        2 => tracing::warn!(target: "nexus::cactus", cactus_component = %component, "{message}"),
        _ => tracing::error!(target: "nexus::cactus", cactus_component = %component, "{message}"),
    }
}

fn c_string_lossy(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

fn cactus_cache_root() -> Option<PathBuf> {
    if let Some(path) = env::var_os("NEXUS_CACTUS_CACHE") {
        return Some(PathBuf::from(path));
    }
    if let Some(path) = env::var_os("XDG_CACHE_HOME") {
        return Some(PathBuf::from(path).join("nexus-terminal/cactus"));
    }
    env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| home.join(".cache/nexus-terminal/cactus"))
}

fn discover_model_path() -> Option<PathBuf> {
    if let Some(path) = env::var_os("NEXUS_NEEDLE_MODEL").map(PathBuf::from)
        && path.is_dir()
    {
        return Some(path);
    }
    let exe = env::current_exe().ok();
    let cwd = env::current_dir().ok();
    let cache = cactus_cache_root();
    let candidates = [
        exe.as_deref()
            .and_then(|path| path.parent())
            .map(|path| path.join("Resources/models/needle-cq4")),
        exe.as_deref()
            .and_then(|path| path.parent())
            .map(|path| path.join("../Resources/models/needle-cq4")),
        exe.as_deref()
            .and_then(|path| path.parent())
            .map(|path| path.join("models/needle-cq4")),
        cwd.as_deref()
            .map(|path| path.join("assets/models/needle-cq4")),
        cache.as_deref().map(|path| path.join("models/needle-cq4")),
    ];
    candidates.into_iter().flatten().find(|path| path.is_dir())
}

fn discover_library_path() -> Option<PathBuf> {
    if let Some(path) = env::var_os("NEXUS_CACTUS_LIBRARY").map(PathBuf::from)
        && path.is_file()
    {
        return Some(path);
    }
    let exe = env::current_exe().ok();
    let cwd = env::current_dir().ok();
    let cache = cactus_cache_root();
    let mut roots = Vec::new();
    if let Some(parent) = exe.as_deref().and_then(|path| path.parent()) {
        // Portable Windows/Linux folder first, then the macOS bundle layout.
        roots.push(parent.join("Resources/cactus"));
        roots.push(parent.join("../Resources/cactus"));
        roots.push(parent.to_path_buf());
    }
    if let Some(cwd) = cwd {
        roots.push(cwd.join("assets/cactus"));
        roots.push(cwd.join("third_party/cactus/runtime"));
    }
    if let Some(cache) = cache {
        // Only the stable cache is trusted here. `scripts/prepare-cactus-needle.sh` validates the
        // exact legacy git revision before migrating an older iteration-72 build into this path.
        roots.push(cache.join("runtime"));
    }
    for root in roots {
        if let Some(found) = find_library_bounded(&root, 0) {
            return Some(found);
        }
    }
    None
}

fn find_library_bounded(root: &Path, depth: u8) -> Option<PathBuf> {
    if depth > 6 || !root.exists() {
        return None;
    }
    if root.is_file() && cactus_library_filename(root) {
        return Some(root.to_path_buf());
    }
    let entries = fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && cactus_library_filename(&path) {
            return Some(path);
        }
        if path.is_dir()
            && let Some(found) = find_library_bounded(&path, depth.saturating_add(1))
        {
            return Some(found);
        }
    }
    None
}

fn cactus_library_filename(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    matches!(
        name,
        "libcactus_engine.dylib" | "libcactus_engine.so" | "cactus_engine.dll" | "cactus_engine"
    )
}

struct DynamicLibrary {
    handle: *mut c_void,
}

impl DynamicLibrary {
    fn open(path: &Path) -> Result<Self, CactusError> {
        platform::open(path).map(|handle| Self { handle })
    }

    unsafe fn symbol<T: Copy>(&self, name: &[u8]) -> Result<T, CactusError> {
        let address = unsafe { platform::symbol(self.handle, name)? };
        if std::mem::size_of::<T>() != std::mem::size_of::<*mut c_void>() {
            return Err(CactusError::Unavailable(
                "Cactus symbol pointer size mismatch".to_owned(),
            ));
        }
        Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&address) })
    }
}

impl Drop for DynamicLibrary {
    fn drop(&mut self) {
        platform::close(self.handle);
    }
}

#[cfg(unix)]
mod platform {
    use super::{CactusError, Path, c_char, c_int, c_void};
    use std::ffi::{CStr, CString};

    const RTLD_NOW: c_int = 2;

    #[cfg_attr(target_os = "linux", link(name = "dl"))]
    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
        fn dlerror() -> *const c_char;
    }

    pub fn open(path: &Path) -> Result<*mut c_void, CactusError> {
        let path = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| {
            CactusError::Unavailable(format!("library path contains NUL: {}", path.display()))
        })?;
        let handle = unsafe { dlopen(path.as_ptr(), RTLD_NOW) };
        if handle.is_null() {
            return Err(CactusError::Unavailable(last_dl_error()));
        }
        Ok(handle)
    }

    pub unsafe fn symbol(handle: *mut c_void, name: &[u8]) -> Result<*mut c_void, CactusError> {
        let name = CStr::from_bytes_with_nul(name).map_err(|error| {
            CactusError::Unavailable(format!("invalid Cactus symbol name: {error}"))
        })?;
        let address = unsafe { dlsym(handle, name.as_ptr()) };
        if address.is_null() {
            return Err(CactusError::Unavailable(last_dl_error()));
        }
        Ok(address)
    }

    pub fn close(handle: *mut c_void) {
        if !handle.is_null() {
            unsafe {
                let _ = dlclose(handle);
            }
        }
    }

    fn last_dl_error() -> String {
        let error = unsafe { dlerror() };
        if error.is_null() {
            "dynamic loader returned no diagnostic".to_owned()
        } else {
            unsafe { CStr::from_ptr(error) }
                .to_string_lossy()
                .into_owned()
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::{CactusError, Path, c_void};
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(filename: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
    }

    pub fn open(path: &Path) -> Result<*mut c_void, CactusError> {
        let mut path: Vec<u16> = path.as_os_str().encode_wide().collect();
        path.push(0);
        let handle = unsafe { LoadLibraryW(path.as_ptr()) };
        if handle.is_null() {
            return Err(CactusError::Unavailable(
                "LoadLibraryW failed for cactus_engine.dll".to_owned(),
            ));
        }
        Ok(handle)
    }

    pub unsafe fn symbol(handle: *mut c_void, name: &[u8]) -> Result<*mut c_void, CactusError> {
        let address = unsafe { GetProcAddress(handle, name.as_ptr()) };
        if address.is_null() {
            return Err(CactusError::Unavailable(
                "GetProcAddress failed for a required Cactus Engine symbol".to_owned(),
            ));
        }
        Ok(address)
    }

    pub fn close(handle: *mut c_void) {
        if !handle.is_null() {
            unsafe {
                let _ = FreeLibrary(handle);
            }
        }
    }
}

#[cfg(not(any(unix, windows)))]
mod platform {
    use super::{CactusError, Path, c_void};

    pub fn open(_path: &Path) -> Result<*mut c_void, CactusError> {
        Err(CactusError::Unavailable(
            "dynamic Cactus loading is unsupported on this platform".to_owned(),
        ))
    }

    pub unsafe fn symbol(_handle: *mut c_void, _name: &[u8]) -> Result<*mut c_void, CactusError> {
        Err(CactusError::Unavailable(
            "dynamic Cactus loading is unsupported on this platform".to_owned(),
        ))
    }

    pub fn close(_handle: *mut c_void) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognized_runtime_library_names_are_bounded() {
        for name in [
            "libcactus_engine.dylib",
            "libcactus_engine.so",
            "cactus_engine.dll",
            "cactus_engine",
        ] {
            assert!(cactus_library_filename(Path::new(name)));
        }
        assert!(!cactus_library_filename(Path::new("cactus")));
    }

    #[test]
    fn completion_response_parses_function_call_metrics() {
        let response: CompletionResponse = serde_json::from_value(serde_json::json!({
            "success": true,
            "cloud_handoff": false,
            "function_calls": [{"name":"net_close_port","arguments":{"port":8080}}],
            "confidence": 0.91,
            "total_time_ms": 12.5,
            "ram_usage_mb": 31.0
        }))
        .expect("valid response");
        assert_eq!(response.function_calls[0].name, "net_close_port");
        assert_eq!(response.confidence, Some(0.91));
    }
}
