//! Engine-level benchmark for the two terminal backends (iteration 153, ADR 0046).
//!
//! The tool drives [`nexus_session::TerminalSurfaceHandle`] directly: no GUI, no PTY and no
//! rendering. Every scenario reports JSON so `scripts/bench-vt-engines.sh` can compare alacritty
//! and `libghostty-vt` on the same machine and build profile.
//!
//! ```bash
//! export PATH="$(dirname "$(rustup which cargo)"):$PATH"
//! NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh run -p nexus-vt-bench --release \
//!   --features vt-ghostty -- --engine ghostty --scenario snapshot-warm
//! ```
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation
)]

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Write as _;
use std::path::PathBuf;
use std::time::Instant;

use nexus_domain::{BlockId, TerminalDimensions, VtEngineKind};
use nexus_session::{GridBudget, TerminalSurfaceHandle};
use serde_json::{Map, Value, json};

const MIB: usize = 1024 * 1024;

struct Options {
    engine: VtEngineKind,
    scenarios: Vec<String>,
    json: Option<PathBuf>,
}

fn main() {
    let options = match parse_options() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("nexus-vt-bench: {message}");
            std::process::exit(2);
        }
    };
    let scenarios = if options.scenarios.is_empty() {
        all_scenarios()
    } else {
        options.scenarios.clone()
    };
    let mut results = Vec::with_capacity(scenarios.len());
    for name in &scenarios {
        let result = match name.as_str() {
            "parse-mixed" => parse_mixed(options.engine),
            "snapshot-warm" => snapshot_warm(options.engine),
            "snapshot-cold" => snapshot_cold(options.engine),
            "snapshot-nonblocking" => snapshot_nonblocking(options.engine),
            "completed-1m" => completed_1m(options.engine),
            "resize-storm" => resize_storm(options.engine),
            "memory-8x100k" => memory_8x100k(options.engine),
            "trim" => trim(options.engine),
            other => Err(format!("unknown scenario `{other}`")),
        };
        match result {
            Ok(value) => {
                println!("{}", serde_json::to_string(&value).unwrap_or_default());
                results.push(value);
            }
            Err(message) => {
                eprintln!("nexus-vt-bench: scenario `{name}` failed: {message}");
                std::process::exit(1);
            }
        }
    }
    if let Some(path) = options.json {
        let document = json!({
            "engine": options.engine.label(),
            "build": if cfg!(feature = "vt-ghostty") { "vt-ghostty" } else { "alacritty-only" },
            "results": results,
        });
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::File::create(&path).and_then(|mut file| {
            file.write_all(serde_json::to_string_pretty(&document)?.as_bytes())
        }) {
            Ok(()) => eprintln!("wrote {}", path.display()),
            Err(error) => {
                eprintln!("nexus-vt-bench: cannot write {}: {error}", path.display());
                std::process::exit(1);
            }
        }
    }
}

fn all_scenarios() -> Vec<String> {
    [
        "parse-mixed",
        "snapshot-warm",
        "snapshot-cold",
        "snapshot-nonblocking",
        "resize-storm",
        "trim",
        "memory-8x100k",
        "completed-1m",
    ]
    .iter()
    .map(|name| (*name).to_owned())
    .collect()
}

fn parse_options() -> Result<Options, String> {
    let mut engine = VtEngineKind::Alacritty;
    let mut scenarios = Vec::new();
    let mut json = None;
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--engine" => {
                engine = match arguments.next().as_deref() {
                    Some("alacritty") => VtEngineKind::Alacritty,
                    Some("ghostty") => VtEngineKind::Ghostty,
                    other => return Err(format!("unsupported engine {other:?}")),
                };
            }
            "--scenario" => {
                scenarios.push(
                    arguments
                        .next()
                        .ok_or_else(|| "--scenario needs a value".to_owned())?,
                );
            }
            "--json" => {
                json = Some(PathBuf::from(
                    arguments
                        .next()
                        .ok_or_else(|| "--json needs a path".to_owned())?,
                ));
            }
            "--help" | "-h" => {
                println!(
                    "usage: nexus-vt-bench [--engine alacritty|ghostty] \
                     [--scenario NAME]... [--json PATH]"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    Ok(Options {
        engine,
        scenarios,
        json,
    })
}

fn dimensions(cols: u16, rows: u16) -> TerminalDimensions {
    TerminalDimensions {
        cols,
        rows,
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn surface(
    engine: VtEngineKind,
    cols: u16,
    rows: u16,
    line_limit: usize,
    budget: GridBudget,
) -> Result<TerminalSurfaceHandle, String> {
    let (writer, _reader) = flume::bounded(64);
    let surface = TerminalSurfaceHandle::new_budgeted_with_writer_for_engine(
        dimensions(cols, rows),
        line_limit,
        usize::MAX,
        budget,
        writer,
        engine,
    );
    if engine == VtEngineKind::Ghostty && surface.engine() != VtEngineKind::Ghostty {
        return Err(
            "the requested Ghostty backend was not selected; build with `--features vt-ghostty` \
             and stage the library through NEXUS_LIBGHOSTTY_VT=1"
                .to_owned(),
        );
    }
    Ok(surface)
}

fn feed(surface: &TerminalSurfaceHandle, payload: &[u8], chunk: usize) {
    for part in payload.chunks(chunk.max(1)) {
        surface.advance(part);
    }
}

fn mixed_payload(target_bytes: usize) -> Vec<u8> {
    const PATTERNS: [&str; 8] = [
        "plain ascii line with words and punctuation\r\n",
        "\x1b[31mred\x1b[0m \x1b[1;32mbold green\x1b[0m \x1b[38;5;196mpalette\x1b[0m\r\n",
        "日本語のワイドグリフ wide glyphs\r\n",
        "\x1b[38;2;10;200;30mtruecolor\x1b[0m and \x1b[48;5;17mbackground\x1b[0m\r\n",
        "10%\r20%\r50%\r100%\rdone\r\n",
        "\x1b[?1049hTUI alternate screen redraw\x1b[?1049l",
        "\x1b[2;5r\x1b[1;1Hscroll region write\r\n",
        "\x1b]8;;https://example.com/a\x1b\\linked\x1b]8;;\x1b\\ plain\r\n",
    ];
    let mut payload = Vec::with_capacity(target_bytes + 128);
    let mut index = 0;
    while payload.len() < target_bytes {
        payload.extend_from_slice(PATTERNS[index % PATTERNS.len()].as_bytes());
        index += 1;
    }
    payload
}

fn lines_payload(lines: usize) -> Vec<u8> {
    let mut payload = String::with_capacity(lines.saturating_mul(40));
    for line in 0..lines {
        if line % 17 == 0 {
            payload.push_str("\x1b[32m");
        }
        payload.push_str("line ");
        payload.push_str(&line.to_string());
        payload.push_str(" with some output text");
        if line % 17 == 0 {
            payload.push_str("\x1b[0m");
        }
        payload.push_str("\r\n");
    }
    payload.into_bytes()
}

fn percentiles(samples: &mut [f64]) -> (f64, f64) {
    if samples.is_empty() {
        return (0.0, 0.0);
    }
    samples.sort_by(f64::total_cmp);
    let index = |percent: f64| {
        let raw = (percent / 100.0) * (samples.len().saturating_sub(1)) as f64;
        raw.round() as usize
    };
    (samples[index(50.0)], samples[index(95.0)])
}

fn time_ms(operation: impl FnOnce()) -> f64 {
    let start = Instant::now();
    operation();
    start.elapsed().as_secs_f64() * 1_000.0
}

fn base_result(scenario: &str, engine: VtEngineKind, metrics: Map<String, Value>) -> Value {
    json!({
        "scenario": scenario,
        "engine": engine.label(),
        "metrics": Value::Object(metrics),
    })
}

fn parse_mixed(engine: VtEngineKind) -> Result<Value, String> {
    const TARGET: usize = 64 * MIB;
    let payload = mixed_payload(TARGET);
    let surface = surface(engine, 200, 50, 200_000, GridBudget::unlimited())?;
    let elapsed = time_ms(|| feed(&surface, &payload, 64 * 1024));
    let mut metrics = Map::new();
    metrics.insert("bytes".to_owned(), json!(payload.len()));
    metrics.insert("wall_ms".to_owned(), json!(elapsed));
    metrics.insert(
        "mib_per_second".to_owned(),
        json!(payload.len() as f64 / MIB as f64 / (elapsed / 1_000.0).max(1e-9)),
    );
    Ok(base_result("parse-mixed", engine, metrics))
}

fn warm_surface(engine: VtEngineKind, lines: usize) -> Result<TerminalSurfaceHandle, String> {
    let surface = surface(engine, 200, 50, lines, GridBudget::unlimited())?;
    let payload = lines_payload(lines);
    feed(&surface, &payload, 256 * 1024);
    Ok(surface)
}

fn snapshot_warm(engine: VtEngineKind) -> Result<Value, String> {
    let surface = warm_surface(engine, 200_000)?;
    let mut samples = Vec::with_capacity(20);
    let mut rows = 0;
    for _ in 0..20 {
        let elapsed = time_ms(|| {
            rows = surface.frame_for_viewport().lines.len();
        });
        samples.push(elapsed);
    }
    let (p50, p95) = percentiles(&mut samples);
    let mut metrics = Map::new();
    metrics.insert("samples".to_owned(), json!(samples.len()));
    metrics.insert("p50_ms".to_owned(), json!(p50));
    metrics.insert("p95_ms".to_owned(), json!(p95));
    metrics.insert("viewport_rows".to_owned(), json!(rows));
    metrics.insert(
        "scrollback_rows".to_owned(),
        json!(surface.grid_stats().history_rows),
    );
    Ok(base_result("snapshot-warm", engine, metrics))
}

fn snapshot_cold(engine: VtEngineKind) -> Result<Value, String> {
    let surface = surface(engine, 200, 50, 200_000, GridBudget::unlimited())?;
    let payload = lines_payload(200_000);
    feed(&surface, &payload, 256 * 1024);
    let mut rows = 0;
    let elapsed = time_ms(|| {
        rows = surface.frame_for_viewport().lines.len();
    });
    let mut metrics = Map::new();
    metrics.insert("first_snapshot_ms".to_owned(), json!(elapsed));
    metrics.insert("viewport_rows".to_owned(), json!(rows));
    metrics.insert(
        "scrollback_rows".to_owned(),
        json!(surface.grid_stats().history_rows),
    );
    Ok(base_result("snapshot-cold", engine, metrics))
}

fn snapshot_nonblocking(engine: VtEngineKind) -> Result<Value, String> {
    let surface = warm_surface(engine, 200_000)?;
    let mut samples = Vec::with_capacity(100);
    let mut hits = 0usize;
    let mut misses = 0usize;
    for _ in 0..100 {
        let elapsed = time_ms(|| {
            if surface.try_frame_for_viewport().is_some() {
                hits += 1;
            } else {
                misses += 1;
            }
        });
        samples.push(elapsed);
    }
    let (p50, p95) = percentiles(&mut samples);
    let mut metrics = Map::new();
    metrics.insert("hits".to_owned(), json!(hits));
    metrics.insert("misses".to_owned(), json!(misses));
    metrics.insert("p50_ms".to_owned(), json!(p50));
    metrics.insert("p95_ms".to_owned(), json!(p95));
    Ok(base_result("snapshot-nonblocking", engine, metrics))
}

fn completed_1m(engine: VtEngineKind) -> Result<Value, String> {
    let surface = surface(engine, 200, 50, 1_000_000, GridBudget::unlimited())?;
    let _ = surface.begin_block(BlockId::new());
    let payload = lines_payload(1_000_000);
    feed(&surface, &payload, 256 * 1024);
    let mut frame_rows = 0;
    let mut truncated = false;
    let elapsed = time_ms(|| {
        let frame = surface.frame_for_completed_block(5_000, None, false);
        frame_rows = frame.lines.len();
        truncated = frame.truncated_before;
    });
    let mut metrics = Map::new();
    metrics.insert("snapshot_ms".to_owned(), json!(elapsed));
    metrics.insert("requested_max_live_lines".to_owned(), json!(5_000));
    metrics.insert("returned_rows".to_owned(), json!(frame_rows));
    metrics.insert("truncated_before".to_owned(), json!(truncated));
    metrics.insert(
        "scrollback_rows".to_owned(),
        json!(surface.grid_stats().history_rows),
    );
    Ok(base_result("completed-1m", engine, metrics))
}

fn viewport_digest(surface: &TerminalSurfaceHandle) -> u64 {
    let mut hasher = DefaultHasher::new();
    for line in surface.frame_for_viewport().lines.iter() {
        line.plain_text().hash(&mut hasher);
        line.wrapped.hash(&mut hasher);
    }
    hasher.finish()
}

fn resize_storm(engine: VtEngineKind) -> Result<Value, String> {
    let surface = surface(engine, 120, 40, 50_000, GridBudget::unlimited())?;
    feed(&surface, &lines_payload(5_000), 256 * 1024);
    let mut samples = Vec::new();
    let mut digests = Vec::new();
    for (cols, rows) in [(200u16, 40u16), (80, 40), (200, 40), (120, 40)] {
        let elapsed = time_ms(|| {
            surface.resize(dimensions(cols, rows), 1_000_000);
        });
        samples.push(elapsed);
        digests.push(viewport_digest(&surface));
    }
    let (p50, p95) = percentiles(&mut samples);
    let mut metrics = Map::new();
    metrics.insert("p50_ms".to_owned(), json!(p50));
    metrics.insert("p95_ms".to_owned(), json!(p95));
    metrics.insert("digests".to_owned(), json!(digests));
    metrics.insert(
        "lost_rows".to_owned(),
        json!(surface.grid_stats().history_rows < 4_000),
    );
    Ok(base_result("resize-storm", engine, metrics))
}

fn memory_8x100k(engine: VtEngineKind) -> Result<Value, String> {
    let payload = lines_payload(100_000);
    let mut surfaces = Vec::with_capacity(8);
    let mut reserved_cells = 0usize;
    for _ in 0..8 {
        let surface = surface(engine, 200, 50, 100_000, GridBudget::unlimited())?;
        feed(&surface, &payload, 256 * 1024);
        let stats = surface.grid_stats();
        reserved_cells = reserved_cells.saturating_add(stats.reserved_cells);
        surfaces.push(surface);
    }
    let mut metrics = Map::new();
    metrics.insert("panes".to_owned(), json!(surfaces.len()));
    metrics.insert("reserved_cells".to_owned(), json!(reserved_cells));
    metrics.insert(
        "reserved_cells_per_pane".to_owned(),
        json!(reserved_cells / surfaces.len().max(1)),
    );
    metrics.insert(
        "history_rows".to_owned(),
        json!(
            surfaces
                .iter()
                .map(|surface| surface.grid_stats().history_rows)
                .collect::<Vec<_>>()
        ),
    );
    Ok(base_result("memory-8x100k", engine, metrics))
}

fn trim(engine: VtEngineKind) -> Result<Value, String> {
    let surface = surface(engine, 200, 50, 50_000, GridBudget::unlimited())?;
    feed(&surface, &lines_payload(50_000), 256 * 1024);
    let before = surface.grid_stats().history_rows;
    let mut after = 0usize;
    let elapsed = time_ms(|| {
        after = surface.trim_history(10_000);
    });
    let mut metrics = Map::new();
    metrics.insert("before_rows".to_owned(), json!(before));
    metrics.insert("after_rows".to_owned(), json!(after));
    metrics.insert("trim_ms".to_owned(), json!(elapsed));
    Ok(base_result("trim", engine, metrics))
}
