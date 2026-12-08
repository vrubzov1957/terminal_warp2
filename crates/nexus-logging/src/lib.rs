//! Diagnostics that survive a packaged application.
//!
//! A `.app` bundle launched from Finder has no attached terminal, so `eprintln!` and the
//! `just dev` console are both unreachable exactly when a defect is most interesting — a
//! hang. This crate is the bridge: it installs the `tracing` subscriber, mirrors records
//! to stderr when one exists, and persists them to a rotating file whose location is
//! discoverable from the running application.
//!
//! The three properties that matter are documented where they are implemented, in
//! [`sink`]: emission never blocks the caller, exactly one thread touches the file, and a
//! logging burst cannot turn into lock contention.
//!
//! Verbosity is runtime-switchable without reinstalling the subscriber, so the Settings
//! panel can raise the floor to `debug` on a running application and have the very next
//! record land at the new level.

mod sink;

use nexus_domain::{AppConfig, LOGGING_MAX_FILE_BYTES_DEFAULT, LogLevel, LoggingConfig};
use std::{
    io::{self, IsTerminal, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

use sink::{LogSink, LogSinkHandle, NullWriter};

/// Environment variable that raises file/line detail independently of the settings.
const DETAIL_ENV_VARS: [&str; 4] = [
    "NEXUS_AI_TRACE",
    "NEXUS_SEMANTIC_TRACE",
    "NEXUS_TERMINAL_GLYPH_TRACE",
    "NEXUS_TERMINAL_LAYOUT_TRACE",
];

/// How the subscriber was installed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LogInit {
    /// This call installed the global subscriber.
    Installed,
    /// A subscriber was already installed; settings were applied to it instead.
    AlreadyInstalled,
    /// The file ring could not be created. stderr logging still works.
    FileUnavailable(String),
}

/// Everything the Settings panel needs to describe the log destination.
#[derive(Clone, Debug)]
pub struct LogStatus {
    pub directory: PathBuf,
    pub active_file: Option<PathBuf>,
    pub file_enabled: bool,
    pub debug_enabled: bool,
    pub level: LogLevel,
    pub max_file_bytes: u64,
    pub max_files: usize,
    pub ring_budget_bytes: u64,
    /// Bytes written since the process started.
    pub written_bytes: u64,
    /// Size of the active file, as seen by the writer thread.
    pub active_bytes: u64,
    pub ring_files: usize,
    /// Records discarded because the queue was full or the sink was unavailable.
    pub dropped_records: u64,
    /// Set when the ring could not be created at all.
    pub error: Option<String>,
}

impl LogStatus {
    /// Human-readable destination line for the Settings panel.
    #[must_use]
    pub fn destination_summary(&self) -> String {
        match (&self.active_file, self.file_enabled) {
            (Some(path), true) => path.display().to_string(),
            (_, true) => self.directory.display().to_string(),
            (_, false) => format!("{} (file logging off)", self.directory.display()),
        }
    }
}

struct Controller {
    sink: Option<Arc<LogSink>>,
    set_level: Box<dyn Fn(LogLevel) + Send + Sync>,
    stderr_enabled: Arc<AtomicBool>,
    settings: Mutex<LoggingConfig>,
    error: Option<String>,
}

impl std::fmt::Debug for Controller {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Controller")
            .field("file_sink", &self.sink.is_some())
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

static CONTROLLER: OnceLock<Controller> = OnceLock::new();

/// Directory holding the rotating log ring.
///
/// Resolved without touching the subscriber, so the Settings panel can show the path
/// even when file logging has never been enabled.
#[must_use]
pub fn log_directory() -> PathBuf {
    AppConfig::log_dir().unwrap_or_else(|_| PathBuf::from(".").join("logs"))
}

/// Install the diagnostic subscriber.
///
/// Safe to call more than once: the first call installs, later calls re-apply settings.
pub fn init(config: &LoggingConfig) -> LogInit {
    if CONTROLLER.get().is_some() {
        apply(config);
        return LogInit::AlreadyInstalled;
    }

    let config = config.clone().normalized();
    let directory = log_directory();
    let (sink, error) = match LogSink::start(
        directory,
        AppConfig::LOG_FILE_NAME.to_owned(),
        config.max_file_bytes,
        config.max_files,
        config.file_enabled,
    ) {
        Ok(sink) => (Some(sink), None),
        Err(error) => (None, Some(error.to_string())),
    };

    let stderr_enabled = Arc::new(AtomicBool::new(config.stderr_enabled));
    let level = config.effective_level();
    let detailed = detail_requested(&config);
    let stderr_layer = build_stderr_layer(Arc::clone(&stderr_enabled), detailed);
    let file_destination = build_file_destination(sink.as_ref());
    let file_layer = tracing_subscriber::fmt::layer()
        .with_target(true)
        .compact()
        // A file has no terminal to interpret colour, and escape bytes make the log
        // unreadable in `less`, `grep` and every crash-report attachment.
        .with_ansi(false)
        .with_file(detailed)
        .with_line_number(detailed)
        .with_writer(file_destination);
    let (filter, reload) = tracing_subscriber::reload::Layer::new(build_filter(level));

    let registry = tracing_subscriber::registry()
        .with(stderr_layer)
        .with(file_layer)
        .with(filter);
    let installed = registry.try_init().is_ok();

    let set_level: Box<dyn Fn(LogLevel) + Send + Sync> = Box::new(move |level: LogLevel| {
        let _ = reload.reload(build_filter(level));
    });
    set_level(level);

    let controller = Controller {
        sink,
        set_level,
        stderr_enabled,
        settings: Mutex::new(config),
        error: error.clone(),
    };
    // A second thread may have won the race to install; in that case the first
    // controller stays authoritative and this one is dropped with its sink intact
    // because the subscriber already captured a handle to it.
    let _ = CONTROLLER.set(controller);

    if let Some(error) = error {
        LogInit::FileUnavailable(error)
    } else if installed {
        LogInit::Installed
    } else {
        LogInit::AlreadyInstalled
    }
}

/// Re-apply settings to the already-installed subscriber.
///
/// Does nothing before [`init`] has run; the settings file remains the source of truth
/// and the next launch picks them up.
pub fn apply(config: &LoggingConfig) {
    let Some(controller) = CONTROLLER.get() else {
        return;
    };
    let config = config.clone().normalized();
    if let Some(sink) = &controller.sink {
        sink.set_file_enabled(config.file_enabled);
    }
    controller
        .stderr_enabled
        .store(config.stderr_enabled, Ordering::Relaxed);
    (controller.set_level)(config.effective_level());
    let mut settings = controller
        .settings
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *settings = config;
}

/// Current settings, or the defaults when [`init`] has not run yet.
#[must_use]
pub fn settings() -> LoggingConfig {
    CONTROLLER.get().map_or_else(
        || LoggingConfig {
            max_file_bytes: LOGGING_MAX_FILE_BYTES_DEFAULT,
            ..LoggingConfig::default()
        },
        |controller| {
            controller
                .settings
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        },
    )
}

/// Live description of the log destination for the Settings panel.
#[must_use]
pub fn status() -> LogStatus {
    let settings = settings();
    let directory = log_directory();
    let Some(controller) = CONTROLLER.get() else {
        return LogStatus {
            active_file: None,
            directory,
            file_enabled: settings.file_enabled,
            debug_enabled: settings.debug_enabled,
            level: settings.effective_level(),
            max_file_bytes: settings.max_file_bytes,
            max_files: settings.max_files,
            ring_budget_bytes: settings.ring_budget_bytes(),
            written_bytes: 0,
            active_bytes: 0,
            ring_files: 0,
            dropped_records: 0,
            error: None,
        };
    };
    LogStatus {
        directory: controller
            .sink
            .as_ref()
            .map_or(directory, |sink| sink.directory().to_path_buf()),
        active_file: controller.sink.as_ref().and_then(|sink| sink.active_path()),
        file_enabled: controller
            .sink
            .as_ref()
            .is_some_and(|sink| sink.file_enabled()),
        debug_enabled: settings.debug_enabled,
        level: settings.effective_level(),
        max_file_bytes: settings.max_file_bytes,
        max_files: settings.max_files,
        ring_budget_bytes: settings.ring_budget_bytes(),
        written_bytes: controller
            .sink
            .as_ref()
            .map_or(0, |sink| sink.written_bytes()),
        active_bytes: controller
            .sink
            .as_ref()
            .map_or(0, |sink| sink.active_bytes()),
        ring_files: controller.sink.as_ref().map_or(0, |sink| sink.ring_files()),
        dropped_records: controller
            .sink
            .as_ref()
            .map_or(0, |sink| sink.dropped_records()),
        error: controller.error.clone(),
    }
}

/// `true` when high-frequency pipeline/UI instrumentation should be emitted.
///
/// Callers use this to skip building the arguments of an expensive `debug!` record that
/// would be filtered out anyway.
#[must_use]
pub fn verbose_diagnostics_enabled() -> bool {
    matches!(
        settings().effective_level(),
        LogLevel::Debug | LogLevel::Trace
    )
}

fn detail_requested(config: &LoggingConfig) -> bool {
    config.debug_enabled
        || DETAIL_ENV_VARS
            .iter()
            .any(|name| matches!(std::env::var(name).as_deref(), Ok("1")))
}

/// Module list used when `RUST_LOG` is not set.
///
/// The global `warn` floor keeps third-party crates (window server, TLS, HTTP) from
/// drowning the file, while every first-party pipeline that can stall a session is
/// raised to the requested level.
fn base_directives(level: LogLevel) -> String {
    let level = level.as_filter_name();
    format!(
        "warn,\
         nexus_app={level},nexus_client={level},nexus_daemon={level},nexus_session={level},\
         nexus_terminal={level},nexus_ssh={level},nexus_ui={level},nexus_activity={level},\
         nexus_logging={level},nexus_process={level},\
         nexus::cactus={level},nexus::intent_tip={level},nexus::bootstrap={level},\
         nexus::blocks={level},nexus::pipeline={level},nexus::timeline={level},\
         nexus::notifications={level},nexus::frames={level}"
    )
}

/// Build the level filter, honouring an explicit `RUST_LOG` when one is present.
fn build_filter(level: LogLevel) -> EnvFilter {
    if let Ok(raw) = std::env::var("RUST_LOG")
        && !raw.trim().is_empty()
        && let Ok(filter) = EnvFilter::try_new(raw.trim())
    {
        return filter;
    }
    EnvFilter::new(base_directives(level))
}

fn build_stderr_layer(
    enabled: Arc<AtomicBool>,
    detailed: bool,
) -> impl tracing_subscriber::Layer<tracing_subscriber::Registry> + Send + Sync {
    tracing_subscriber::fmt::layer()
        .with_target(true)
        .compact()
        .with_ansi(io::stderr().is_terminal())
        .with_file(detailed)
        .with_line_number(detailed)
        .with_writer(StderrWriter { enabled })
}

/// File destination that degrades to a discard writer when the ring could not be opened.
///
/// A single enum keeps the two cases behind one concrete type, which is what lets the
/// whole subscriber be assembled as one expression instead of a boxed layer whose
/// subscriber parameter cannot be named.
#[derive(Clone, Debug)]
enum FileDestination {
    Sink(LogSinkHandle),
    Unavailable(NullWriter),
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for FileDestination {
    type Writer = FileDestinationWriter;

    fn make_writer(&'a self) -> Self::Writer {
        match self {
            Self::Sink(handle) => FileDestinationWriter::Sink(handle.make_writer()),
            Self::Unavailable(null) => FileDestinationWriter::Unavailable(null.make_writer()),
        }
    }
}

#[derive(Debug)]
enum FileDestinationWriter {
    Sink(sink::LogSinkWriter),
    Unavailable(sink::NullWriterInner),
}

impl Write for FileDestinationWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Sink(writer) => writer.write(buf),
            Self::Unavailable(writer) => writer.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Sink(writer) => writer.flush(),
            Self::Unavailable(writer) => writer.flush(),
        }
    }
}

fn build_file_destination(sink: Option<&Arc<LogSink>>) -> FileDestination {
    match sink {
        Some(sink) => FileDestination::Sink(LogSinkHandle(Arc::clone(sink))),
        None => FileDestination::Unavailable(NullWriter),
    }
}

/// stderr writer that can be switched off without reinstalling the subscriber.
#[derive(Clone, Debug)]
struct StderrWriter {
    enabled: Arc<AtomicBool>,
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for StderrWriter {
    type Writer = StderrWriterInner;

    fn make_writer(&'a self) -> Self::Writer {
        StderrWriterInner {
            enabled: Arc::clone(&self.enabled),
        }
    }
}

#[derive(Debug)]
struct StderrWriterInner {
    enabled: Arc<AtomicBool>,
}

impl Write for StderrWriterInner {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !self.enabled.load(Ordering::Relaxed) {
            return Ok(buf.len());
        }
        let mut stderr = io::stderr().lock();
        stderr.write_all(buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stderr().flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn every_first_party_pipeline_is_covered_by_the_default_directives() {
        let directives = base_directives(LogLevel::Info);
        for module in [
            "nexus_app",
            "nexus_session",
            "nexus_terminal",
            "nexus_ui",
            "nexus_activity",
            "nexus::bootstrap",
            "nexus::blocks",
            "nexus::pipeline",
            "nexus::timeline",
            "nexus::frames",
        ] {
            assert!(
                directives.contains(&format!("{module}=info")),
                "{module} missing from {directives}"
            );
        }
        assert!(directives.starts_with("warn,"));
    }

    #[test]
    fn the_debug_level_raises_every_first_party_pipeline() {
        let directives = base_directives(LogLevel::Debug);
        assert!(directives.contains("nexus_ui=debug"));
        assert!(directives.contains("nexus::bootstrap=debug"));
        assert!(!directives.contains("=info"));
    }

    #[test]
    fn detail_is_implied_by_the_debug_switch() {
        let mut config = LoggingConfig::default();
        assert!(!detail_requested(&config));
        config.debug_enabled = true;
        assert!(detail_requested(&config));
    }

    #[test]
    fn status_before_init_still_reports_the_destination_directory() {
        let status = status();
        assert!(status.directory.ends_with("logs"));
        assert_eq!(status.written_bytes, 0);
        assert_eq!(status.ring_files, 0);
        assert!(status.error.is_none());
        assert_eq!(status.max_files, 5);
        assert_eq!(status.ring_budget_bytes, 50 * 1024 * 1024);
    }

    #[test]
    fn destination_summary_says_so_when_file_logging_is_off() {
        let mut status = status();
        status.file_enabled = false;
        status.active_file = None;
        assert!(status.destination_summary().contains("file logging off"));
        status.file_enabled = true;
        status.active_file = Some(PathBuf::from("/tmp/logs/nexus.log"));
        assert_eq!(status.destination_summary(), "/tmp/logs/nexus.log");
    }

    #[test]
    fn applying_settings_before_init_is_a_no_op_instead_of_a_panic() {
        // The Settings panel is constructed before `init` only in tests, but the
        // function must be total either way.
        apply(&LoggingConfig {
            file_enabled: true,
            debug_enabled: true,
            ..LoggingConfig::default()
        });
    }
}
