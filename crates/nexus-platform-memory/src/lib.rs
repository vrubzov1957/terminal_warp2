//! Process-level memory probes and pressure handling shared by the Nexus crates.
//!
//! This crate deliberately sits outside the workspace lint set because it is the only place that
//! needs `unsafe`: macOS allocator control is a C API (`malloc_zone_pressure_relief`) and there is
//! no safe wrapper in the standard library. Everything exposed here is a small, documented
//! platform probe; no terminal or UI logic lives here.

use std::{
    sync::{
        atomic::{AtomicU8, AtomicU64, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::Duration,
};

/// Physical footprint at which the UI starts releasing caches. The steady-state target is
/// 512 MiB, so warning triggers before the process has to swap.
pub const PRESSURE_WARNING_BYTES: u64 = 640 * 1024 * 1024;
/// Physical footprint at which retained scrollback and restored history are also trimmed.
pub const PRESSURE_CRITICAL_BYTES: u64 = 896 * 1024 * 1024;
/// How often the monitor asks the OS for the footprint. One subprocess per interval, off the UI
/// thread; `footprint(1)` itself takes a few dozen milliseconds.
pub const DEFAULT_MONITOR_INTERVAL: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MemoryPressureLevel {
    #[default]
    Normal,
    Warning,
    Critical,
}

impl MemoryPressureLevel {
    const fn as_u8(self) -> u8 {
        match self {
            Self::Normal => 0,
            Self::Warning => 1,
            Self::Critical => 2,
        }
    }

    const fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Warning,
            2 => Self::Critical,
            _ => Self::Normal,
        }
    }

    #[must_use]
    pub const fn is_warning(self) -> bool {
        matches!(self, Self::Warning | Self::Critical)
    }

    #[must_use]
    pub const fn is_critical(self) -> bool {
        matches!(self, Self::Critical)
    }
}

static CURRENT_LEVEL: AtomicU8 = AtomicU8::new(0);

/// Latest level observed by [`start_monitor`]. Cheap enough to read from any thread.
#[must_use]
pub fn current_level() -> MemoryPressureLevel {
    MemoryPressureLevel::from_u8(CURRENT_LEVEL.load(Ordering::Relaxed))
}

/// Handle to the background footprint monitor. Dropping it stops the probe thread.
pub struct MemoryPressureMonitor {
    stop: Option<Sender<()>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl std::fmt::Debug for MemoryPressureMonitor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryPressureMonitor")
            .field("level", &current_level())
            .finish_non_exhaustive()
    }
}

impl MemoryPressureMonitor {
    /// Start the process-wide monitor. Call once, from the application entry point, and keep the
    /// returned handle alive: tests and library users never pay for a probe thread.
    #[must_use]
    pub fn start(interval: Duration) -> Self {
        let (stop, wait) = mpsc::channel::<()>();
        let handle = thread::Builder::new()
            .name("nexus-memory-pressure".to_owned())
            .spawn(move || {
                loop {
                    match wait.recv_timeout(interval) {
                        Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    let level = physical_footprint_bytes(std::process::id()).map_or(
                        MemoryPressureLevel::Normal,
                        |bytes| {
                            if bytes >= PRESSURE_CRITICAL_BYTES {
                                MemoryPressureLevel::Critical
                            } else if bytes >= PRESSURE_WARNING_BYTES {
                                MemoryPressureLevel::Warning
                            } else {
                                MemoryPressureLevel::Normal
                            }
                        },
                    );
                    CURRENT_LEVEL.store(level.as_u8(), Ordering::Relaxed);
                }
            })
            .ok();
        Self {
            stop: Some(stop),
            handle,
        }
    }
}

impl Drop for MemoryPressureMonitor {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        CURRENT_LEVEL.store(0, Ordering::Relaxed);
    }
}

/// Physical footprint of `pid` in bytes, or `None` when the probe is unavailable.
///
/// `footprint` is Apple's own accounting tool: it reports dirty + swapped + compressed + GPU,
/// which is the number Activity Monitor shows. RSS is useless for this process, whose pages are
/// mostly swapped.
#[cfg(target_os = "macos")]
#[must_use]
pub fn physical_footprint_bytes(pid: u32) -> Option<u64> {
    let output = std::process::Command::new("footprint")
        .args(["-p", &pid.to_string()])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_footprint_bytes(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn physical_footprint_bytes(_pid: u32) -> Option<u64> {
    None
}

/// Parse the footprint line of `footprint(1)` output (not the `(peak)` line).
///
/// macOS 26 and earlier print `Physical footprint: 276 MB`. macOS 27 prints a single header line,
/// `nexus-terminal [40017]: 64-bit    Footprint: 276 MB (16384 bytes per page)`, so matching only
/// the old prefix silently disabled the memory-pressure monitor. Both shapes are accepted here.
#[must_use]
pub fn parse_footprint_bytes(output: &str) -> Option<u64> {
    let line = output.lines().find(|line| {
        if line.contains("(peak)") {
            return false;
        }
        let trimmed = line.trim_start();
        trimmed.starts_with("Physical footprint:")
            || trimmed.contains("Footprint:")
            || trimmed.contains("footprint:")
    })?;
    let index = line
        .rfind("Footprint:")
        .or_else(|| line.rfind("footprint:"))?
        + "Footprint:".len();
    let value = line[index..].trim();
    let split = value
        .find(|character: char| !character.is_ascii_digit() && character != '.')
        .unwrap_or(value.len());
    let (number, unit) = value.split_at(split);
    let number: f64 = number.trim().parse().ok()?;
    let unit = unit
        .trim()
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .collect::<String>();
    let multiplier = match unit.as_str() {
        "" | "B" => 1.0,
        "K" | "KB" => 1024.0,
        "M" | "MB" => 1024.0 * 1024.0,
        "G" | "GB" => 1024.0 * 1024.0 * 1024.0,
        "T" | "TB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some((number * multiplier) as u64)
}

/// Ask the allocator to return free pages to the OS.
///
/// macOS keeps freed malloc regions in the default zone, so a transient 58 MiB JSON buffer can
/// leave a `Malloc Large (empty)` tail long after it is gone. This walks the zone and releases the
/// empty pages. It is not a substitute for holding less data: live rows cannot be returned.
///
/// Rate-limited to once every five seconds because it is a zone-wide walk.
#[must_use]
pub fn relieve_allocator_pressure() -> bool {
    static LAST_RELIEF_MS: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        });
    let previous = LAST_RELIEF_MS.load(Ordering::Relaxed);
    if now.saturating_sub(previous) < 5_000 {
        return false;
    }
    if LAST_RELIEF_MS
        .compare_exchange(previous, now, Ordering::AcqRel, Ordering::Relaxed)
        .is_err()
    {
        return false;
    }
    relieve_allocator_pressure_now()
}

#[cfg(target_os = "macos")]
fn relieve_allocator_pressure_now() -> bool {
    use std::ffi::c_void;

    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut c_void, goal: usize) -> usize;
        fn malloc_default_zone() -> *mut c_void;
    }

    // SAFETY: both functions are the documented macOS allocator API; the default zone handle is a
    // process-wide singleton and neither call retains or frees caller memory. `goal = 0` means
    // "release as much as possible", which is the documented best-effort mode.
    unsafe { malloc_zone_pressure_relief(malloc_default_zone(), 0) > 0 }
}

#[cfg(not(target_os = "macos"))]
fn relieve_allocator_pressure_now() -> bool {
    false
}

/// Run [`relieve_allocator_pressure`] on a detached thread.
///
/// The call walks every malloc zone and can take milliseconds, so it must never run on the UI or
/// terminal hot path. Detached is safe here: the operation holds no borrowed state.
pub fn relieve_allocator_pressure_in_background() {
    let _ = thread::Builder::new()
        .name("nexus-memory-relief".to_owned())
        .spawn(|| {
            let _ = relieve_allocator_pressure();
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footprint_parser_reads_the_current_line_not_the_peak() {
        let sample = "\
Process:         nexus-terminal [1076]
Physical footprint:         2.3G
Physical footprint (peak):  3.1G
";
        assert_eq!(parse_footprint_bytes(sample), Some(2_469_606_195));
        assert_eq!(
            parse_footprint_bytes("Physical footprint:  512M\n"),
            Some(536_870_912)
        );
        assert_eq!(
            parse_footprint_bytes(
                "nexus-terminal [40017]: 64-bit    Footprint: 276 MB (16384 bytes per page)\n"
            ),
            Some(276 * 1024 * 1024)
        );
        assert_eq!(parse_footprint_bytes("no footprint here\n"), None);
    }

    #[test]
    fn pressure_levels_are_ordered() {
        assert!(!MemoryPressureLevel::Normal.is_warning());
        assert!(MemoryPressureLevel::Warning.is_warning());
        assert!(!MemoryPressureLevel::Warning.is_critical());
        assert!(MemoryPressureLevel::Critical.is_critical());
    }
}
