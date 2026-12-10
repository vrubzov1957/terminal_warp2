//! Small, permanent forensics layer for `the window stopped responding` reports.
//!
//! The main thread being idle in an `AppKit` event wait is not evidence that the UI was healthy: the
//! process may simply not have been scheduled. A background watchdog compares the last painted
//! frame with the wall clock and logs a marker when frames stop, independently of the GPUI thread.
//!
//! This deliberately logs once per stall, not every second: the goal is to timestamp the event and
//! distinguish "nobody asked for a frame" from "frames were expected but the app was throttled".

use std::{
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

static START: OnceLock<Instant> = OnceLock::new();
/// Milliseconds since the process started, updated by every painted frame.
static LAST_FRAME_MS: AtomicU64 = AtomicU64::new(0);
static WATCHDOG_STARTED: OnceLock<()> = OnceLock::new();

/// A terminal cursor blinks at roughly 2 Hz, so idle frames legitimately arrive ~500 ms apart.
/// The threshold sits above that cadence; a real stall is still caught within one second.
const STALL_THRESHOLD: Duration = Duration::from_millis(750);
/// After this long without a frame the window may simply be closed. Log at debug and stop
/// reporting until the next frame, so a resident app with no windows does not spam warnings.
const POSSIBLE_IDLE: Duration = Duration::from_secs(5);

fn now_ms() -> u64 {
    let start = *START.get_or_init(Instant::now);
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Record that the UI thread painted a frame. Cheap: one relaxed atomic store.
pub fn note_ui_frame() {
    LAST_FRAME_MS.store(now_ms(), Ordering::Relaxed);
}

/// Start the stall watchdog once per process. The thread only reads an atomic and sleeps; it never
/// touches the UI thread or any application lock.
pub fn spawn_ui_stall_watchdog() {
    if WATCHDOG_STARTED.set(()).is_err() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("nexus-ui-heartbeat".to_owned())
        .spawn(|| {
            let mut reported = false;
            loop {
                std::thread::sleep(Duration::from_millis(100));
                let now = now_ms();
                let last = LAST_FRAME_MS.load(Ordering::Relaxed);
                if last == 0 {
                    continue;
                }
                let gap = now.saturating_sub(last);
                let threshold = u64::try_from(STALL_THRESHOLD.as_millis()).unwrap_or(u64::MAX);
                let possible_idle = u64::try_from(POSSIBLE_IDLE.as_millis()).unwrap_or(u64::MAX);
                if gap < threshold {
                    reported = false;
                } else if !reported {
                    reported = true;
                    if gap < possible_idle {
                        tracing::warn!(
                            target: "nexus::frames",
                            stall_ms = gap,
                            "ui_stall: the interface thread stopped painting frames"
                        );
                    } else {
                        tracing::debug!(
                            target: "nexus::frames",
                            idle_ms = gap,
                            "ui heartbeat idle; assuming no window is painting"
                        );
                    }
                }
            }
        });
}
