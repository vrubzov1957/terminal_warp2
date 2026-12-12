//! On-demand diagnostics export for the "the tab is frozen / memory keeps growing" reports.
//!
//! Every hop of a tab's pipeline runs on a *bounded* channel with blocking `send()`, and the
//! terminal model, projection engine and timeline caches all live in native threads that a user
//! cannot inspect from the UI. When a tab stops responding there is normally no evidence left
//! behind once the application is restarted, so the only durable answer is a snapshot taken
//! *while the tab is still wedged*.
//!
//! This module owns that snapshot: a single JSON document describing the application, the
//! process, and every tab's session phase, interaction mode, bounded-queue depths and timeline
//! cache occupancy. It deliberately reads state only — it never touches the terminal pipeline,
//! so taking a snapshot can never change the behaviour it is trying to observe.

use crate::pane::PaneDiagnostics;
use serde::Serialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

/// Schema marker so a future reader can tell documents apart without guessing.
const SNAPSHOT_FORMAT: &str = "nexus-terminal.diagnostics/1";
const DIAGNOSTICS_DIRECTORY: &str = "diagnostics";

/// Everything the workspace knows about one tab at snapshot time.
#[derive(Clone, Debug, Default)]
pub(crate) struct TabDiagnostics {
    pub title: String,
    pub remote: bool,
    pub pane: PaneDiagnostics,
}

#[derive(Serialize)]
struct SnapshotDocument {
    format: &'static str,
    generated_at_unix_ms: u64,
    application: ApplicationSection,
    process: ProcessSection,
    output_store: OutputStoreSection,
    tabs: Vec<TabSection>,
}

#[derive(Serialize)]
struct OutputStoreSection {
    installed: bool,
    enabled: bool,
    database_path: Option<String>,
    database_bytes: u64,
    stored_blocks: usize,
    stored_lines: usize,
    cache_bytes: usize,
    cache_hits: u64,
    cache_misses: u64,
    pending_writes: usize,
    last_error: Option<String>,
}

#[derive(Serialize)]
struct ApplicationSection {
    name: &'static str,
    version: &'static str,
    platform: &'static str,
    architecture: &'static str,
    /// Time since the diagnostics clock was started, i.e. roughly the current run's age.
    process_uptime_ms: u64,
    active_tab: usize,
    tab_count: usize,
}

#[derive(Serialize)]
struct ProcessSection {
    pid: u32,
    /// Resident set size in bytes. `null` when the platform probe is unavailable; the snapshot is
    /// still useful without it, so a failed probe must never fail the whole export.
    resident_bytes: Option<u64>,
    virtual_bytes: Option<u64>,
    /// macOS `Physical footprint` in bytes. This is the number Activity Monitor reports and the
    /// only one that answers "how much does this process cost": RSS can sit at 40 MiB while the
    /// same process is swapped out at 2.4 GiB. Reading only RSS was the report's §10.12 finding.
    physical_footprint_bytes: Option<u64>,
    /// Live OS threads. Session-topology persistence used to spawn one detached thread per change,
    /// each pinning a full snapshot, so this is the metric that shows whether that pile-up is gone.
    thread_count: Option<usize>,
}

#[derive(Serialize)]
struct TabSection {
    index: usize,
    active: bool,
    title: String,
    cwd: Option<String>,
    remote: bool,
    bootstrap_phase: String,
    interaction_mode: String,
    session_status: String,
    session_attached: bool,
    terminal_revision: u64,
    blocks_total: usize,
    blocks_running: usize,
    block_output_bytes: usize,
    plain_cache_bytes: usize,
    restored_blocks: usize,
    grid_rows: usize,
    grid_columns: usize,
    grid_history_rows: usize,
    grid_history_limit: usize,
    grid_budget_share_cells: usize,
    grid_row_capacity: usize,
    grid_reserved_cells: usize,
    grid_estimated_bytes: usize,
    row_memo_entries: usize,
    timeline_source_cache_items: usize,
    timeline_paint_cache_items: usize,
    glyph_cache_items: usize,
    channels: Vec<ChannelSection>,
}

#[derive(Serialize)]
struct ChannelSection {
    name: &'static str,
    depth: usize,
    capacity: usize,
    saturation_percent: u32,
}

/// Renders the document and writes it next to the other Nexus application data.
///
/// Returns the absolute path that was written.
pub(crate) fn write_snapshot(
    data_directory: &Path,
    process_uptime: Duration,
    active_tab: usize,
    tabs: &[TabDiagnostics],
) -> io::Result<PathBuf> {
    let document = SnapshotDocument {
        format: SNAPSHOT_FORMAT,
        generated_at_unix_ms: unix_time_millis(),
        application: ApplicationSection {
            name: "Nexus Terminal",
            version: env!("CARGO_PKG_VERSION"),
            platform: std::env::consts::OS,
            architecture: std::env::consts::ARCH,
            process_uptime_ms: u64::try_from(process_uptime.as_millis()).unwrap_or(u64::MAX),
            active_tab,
            tab_count: tabs.len(),
        },
        process: process_section(),
        output_store: output_store_section(),
        tabs: tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| tab_section(index, index == active_tab, tab))
            .collect(),
    };

    let directory = data_directory.join(DIAGNOSTICS_DIRECTORY);
    fs::create_dir_all(&directory)?;
    let path = directory.join(format!("nexus-diagnostics-{}.json", unix_time_millis()));
    let mut json = serde_json::to_vec_pretty(&document).map_err(io::Error::other)?;
    json.push(b'\n');
    fs::write(&path, json)?;
    Ok(path)
}

fn tab_section(index: usize, active: bool, tab: &TabDiagnostics) -> TabSection {
    TabSection {
        index,
        active,
        title: tab.title.clone(),
        cwd: tab.pane.cwd.clone(),
        remote: tab.remote,
        bootstrap_phase: tab.pane.bootstrap_phase.clone(),
        interaction_mode: tab.pane.interaction_mode.clone(),
        session_status: tab.pane.session_status.clone(),
        session_attached: tab.pane.session_attached,
        terminal_revision: tab.pane.terminal_revision,
        blocks_total: tab.pane.blocks_total,
        blocks_running: tab.pane.blocks_running,
        block_output_bytes: tab.pane.block_output_bytes,
        plain_cache_bytes: tab.pane.plain_cache_bytes,
        restored_blocks: tab.pane.restored_blocks,
        grid_rows: tab.pane.grid_rows,
        grid_columns: tab.pane.grid_columns,
        grid_history_rows: tab.pane.grid_history_rows,
        grid_history_limit: tab.pane.grid_history_limit,
        grid_budget_share_cells: tab.pane.grid_budget_share_cells,
        grid_row_capacity: tab.pane.grid_row_capacity,
        grid_reserved_cells: tab.pane.grid_reserved_cells,
        grid_estimated_bytes: tab.pane.grid_estimated_bytes,
        row_memo_entries: tab.pane.row_memo_entries,
        timeline_source_cache_items: tab.pane.timeline_source_cache_items,
        timeline_paint_cache_items: tab.pane.timeline_paint_cache_items,
        glyph_cache_items: tab.pane.glyph_cache_items,
        channels: tab
            .pane
            .channel_gauges
            .iter()
            .map(|gauge| ChannelSection {
                name: gauge.name,
                depth: gauge.len,
                capacity: gauge.capacity,
                saturation_percent: gauge.saturation_percent(),
            })
            .collect(),
    }
}

fn process_section() -> ProcessSection {
    let pid = std::process::id();
    let (resident_bytes, virtual_bytes) = resident_memory(pid);
    ProcessSection {
        pid,
        resident_bytes,
        virtual_bytes,
        physical_footprint_bytes: nexus_platform_memory::physical_footprint_bytes(pid),
        thread_count: thread_count(pid),
    }
}

fn output_store_section() -> OutputStoreSection {
    let Some(store) = nexus_output_store::global() else {
        return OutputStoreSection {
            installed: false,
            enabled: false,
            database_path: None,
            database_bytes: 0,
            stored_blocks: 0,
            stored_lines: 0,
            cache_bytes: 0,
            cache_hits: 0,
            cache_misses: 0,
            pending_writes: 0,
            last_error: None,
        };
    };
    let status = store.status();
    OutputStoreSection {
        installed: true,
        enabled: status.enabled,
        database_path: status.database_path.map(|path| path.display().to_string()),
        database_bytes: status.database_bytes,
        stored_blocks: status.stored_blocks,
        stored_lines: status.stored_lines,
        cache_bytes: status.cache_bytes,
        cache_hits: status.cache_hits,
        cache_misses: status.cache_misses,
        pending_writes: status.pending_writes,
        last_error: status.last_error,
    }
}

fn unix_time_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Reads this process's resident and virtual size in bytes.
///
/// `ps` is used instead of a native call because the whole `nexus-ui` crate forbids `unsafe` and
/// a diagnostic snapshot is an explicit, user-triggered action rather than a hot path. A probe
/// failure is reported as `None` instead of failing the export: the queue depths and session
/// phases are the parts that explain a frozen tab, and they must survive a missing `ps`.
#[cfg(unix)]
fn resident_memory(pid: u32) -> (Option<u64>, Option<u64>) {
    let Ok(output) = std::process::Command::new("ps")
        .args(["-o", "rss=,vsz=", "-p", &pid.to_string()])
        .output()
    else {
        return (None, None);
    };
    if !output.status.success() {
        return (None, None);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut fields = text.split_whitespace();
    let kib_to_bytes = |value: Option<&str>| {
        value
            .and_then(|value| value.parse::<u64>().ok())
            .map(|kib| kib.saturating_mul(1024))
    };
    (kib_to_bytes(fields.next()), kib_to_bytes(fields.next()))
}

#[cfg(not(unix))]
fn resident_memory(_pid: u32) -> (Option<u64>, Option<u64>) {
    (None, None)
}

/// Counts this process's live OS threads.
///
/// `ps -M -p <pid>` lists one row per thread, so the count is simply the number of data rows.
/// Every row belongs to the requested pid, which makes the row count robust: it does not depend on
/// the pid landing in a particular column. A probe failure yields `None`, never a failed export.
#[cfg(unix)]
fn thread_count(pid: u32) -> Option<usize> {
    let output = std::process::Command::new("ps")
        .args(["-M", "-p", &pid.to_string()])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let count = count_thread_rows(&String::from_utf8_lossy(&output.stdout));
    (count > 0).then_some(count)
}

#[cfg(not(unix))]
fn thread_count(_pid: u32) -> Option<usize> {
    None
}

/// Number of thread rows in `ps -M` output, ignoring the column header and blank lines.
/// Only the Unix `thread_count` probe calls it in production, but the tests run everywhere.
#[cfg_attr(not(unix), allow(dead_code))]
fn count_thread_rows(output: &str) -> usize {
    output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter(|line| !is_ps_thread_header(line))
        .count()
}

/// Recognises the `USER ... PID ...` column header without depending on its column spacing.
#[cfg_attr(not(unix), allow(dead_code))]
fn is_ps_thread_header(line: &str) -> bool {
    let mut tokens = line.split_whitespace();
    tokens.next() == Some("USER") && tokens.next() == Some("PID")
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_session::SessionChannelGauge;

    fn sample_tab() -> TabDiagnostics {
        TabDiagnostics {
            title: "build".to_owned(),
            remote: false,
            pane: PaneDiagnostics {
                cwd: Some("/Users/example/project".to_owned()),
                bootstrap_phase: "Warming up terminal".to_owned(),
                interaction_mode: "classicterminalfallback".to_owned(),
                session_status: "running".to_owned(),
                session_attached: true,
                terminal_revision: 42,
                blocks_total: 7,
                blocks_running: 1,
                block_output_bytes: 0,
                plain_cache_bytes: 0,
                restored_blocks: 0,
                grid_rows: 36,
                grid_columns: 120,
                grid_history_rows: 100,
                grid_history_limit: 10_000,
                grid_budget_share_cells: 2_400_000,
                grid_row_capacity: 120,
                grid_reserved_cells: 16_320,
                grid_estimated_bytes: 391_680,
                row_memo_entries: 4,
                timeline_source_cache_items: 12,
                timeline_paint_cache_items: 3,
                glyph_cache_items: 900,
                channel_gauges: vec![
                    SessionChannelGauge {
                        name: "pty-reader->terminal-model",
                        len: 128,
                        capacity: 128,
                    },
                    SessionChannelGauge {
                        name: "projection->ui-snapshots",
                        len: 0,
                        capacity: 64,
                    },
                ],
            },
        }
    }

    #[test]
    fn snapshot_is_written_as_readable_json_with_channel_saturation() {
        let directory = std::env::temp_dir().join(format!(
            "nexus-diagnostics-test-{}-{}",
            std::process::id(),
            unix_time_millis()
        ));
        let path = write_snapshot(&directory, Duration::from_secs(90), 0, &[sample_tab()])
            .expect("snapshot is written");
        let text = fs::read_to_string(&path).expect("snapshot is readable");
        let value: serde_json::Value = serde_json::from_str(&text).expect("snapshot is valid JSON");

        assert_eq!(value["format"], SNAPSHOT_FORMAT);
        assert_eq!(value["application"]["tab_count"], 1);
        assert_eq!(value["application"]["process_uptime_ms"], 90_000);
        assert_eq!(value["tabs"][0]["active"], true);
        assert_eq!(value["tabs"][0]["bootstrap_phase"], "Warming up terminal");
        assert_eq!(value["tabs"][0]["channels"][0]["depth"], 128);
        assert_eq!(value["tabs"][0]["channels"][0]["saturation_percent"], 100);
        assert_eq!(value["tabs"][0]["channels"][1]["saturation_percent"], 0);
        assert_eq!(value["tabs"][0]["grid_reserved_cells"], 16_320);
        assert_eq!(value["tabs"][0]["row_memo_entries"], 4);
        // A process probe must always yield a pid, even where RSS cannot be read.
        assert_eq!(value["process"]["pid"], std::process::id());
        // The thread probe may be unavailable in a restricted sandbox, but the field must exist.
        assert!(
            value["process"]
                .as_object()
                .expect("process section")
                .contains_key("thread_count")
        );
        assert!(
            value["process"]
                .as_object()
                .expect("process section")
                .contains_key("physical_footprint_bytes")
        );

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn footprint_parser_reads_the_current_line_not_the_peak() {
        let sample = "\
Process:         nexus-terminal [1076]
Physical footprint:         2.3G
Physical footprint (peak):  3.1G
";
        assert_eq!(
            nexus_platform_memory::parse_footprint_bytes(sample),
            Some(2_469_606_195)
        );
        assert_eq!(
            nexus_platform_memory::parse_footprint_bytes("Physical footprint:  512M\n"),
            Some(536_870_912)
        );
        assert_eq!(
            nexus_platform_memory::parse_footprint_bytes("no footprint here\n"),
            None
        );
    }

    /// Real `ps -M` shape captured on the target Mac: one header row, then one row per thread.
    /// Continuation rows repeat the pid in the first column, so counting data rows is the reliable
    /// rule — it never depends on which column the pid lands in.
    #[test]
    fn thread_rows_are_counted_from_real_ps_output() {
        let sample = "\
USER   PID   TT   %CPU STAT PRI     STIME     UTIME COMMAND
user 56792 s000    0.0 S    31T   0:00.00   0:00.00 /Users/example/.cache/gitstatus/gitstatusd-darwin-arm64 -G v1.5.4
     56792         0.0 S    31T   0:00.00   0:00.00 
     56792         0.0 S    31T   0:00.00   0:00.00 
     56792         0.0 S    31T   0:00.00   0:00.00 
";
        assert_eq!(count_thread_rows(sample), 4);

        // A single-threaded process still reports exactly one row.
        assert_eq!(
            count_thread_rows("user  4015 s003    0.0 S    31T   0:00.61   0:01.19 -zsh\n"),
            1
        );
        // An empty or header-only probe must not be mistaken for a live thread.
        assert_eq!(count_thread_rows(""), 0);
        assert_eq!(
            count_thread_rows("USER   PID   TT   %CPU STAT PRI     STIME     UTIME COMMAND\n"),
            0
        );
    }

    #[test]
    fn every_tab_is_exported_with_its_own_active_flag() {
        let directory = std::env::temp_dir().join(format!(
            "nexus-diagnostics-tabs-{}-{}",
            std::process::id(),
            unix_time_millis()
        ));
        let mut second = sample_tab();
        second.title = "logs".to_owned();
        let path = write_snapshot(
            &directory,
            Duration::from_secs(1),
            1,
            &[sample_tab(), second],
        )
        .expect("snapshot is written");
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("readable"))
                .expect("valid JSON");
        assert_eq!(value["tabs"].as_array().expect("tabs").len(), 2);
        assert_eq!(value["tabs"][0]["active"], false);
        assert_eq!(value["tabs"][1]["active"], true);
        assert_eq!(value["tabs"][1]["title"], "logs");

        let _ = fs::remove_dir_all(&directory);
    }
}
