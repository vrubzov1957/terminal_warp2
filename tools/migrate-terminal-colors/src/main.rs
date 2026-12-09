//! One-off local migration for the 156D terminal-color model.
//!
//! The runtime has no legacy color fallback: old data must be rewritten before the new build
//! opens it. This tool does that on the local machine, with a backup:
//!
//! - `open-sessions.json`: every `{"r":..,"g":..,"b":..}` color object becomes
//!   `{"kind":"rgb","r":..,"g":..,"b":..}`;
//! - `output.sqlite3`: every `nexus-binary-deflate/1` chunk is decoded, re-encoded as
//!   `nexus-binary-deflate/2` with a tagged color record, and its CRC and encoding are updated.
//!
//! It is not shipped as a daemon command and never runs automatically. If saved history is not
//! needed, deleting the two files is an accepted alternative.

use anyhow::{Context, Result, bail};
use nexus_output_store::{LEGACY_ENCODING_V1, decode_legacy_v1, encode};
use rusqlite::{Connection, params};
use serde_json::Value;
use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

fn main() {
    if let Err(error) = run() {
        eprintln!("migrate-terminal-colors: {error:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut options = Options::parse(std::env::args().skip(1))?;
    if options.help {
        print_help();
        return Ok(());
    }
    let default_dir = directories::ProjectDirs::from("dev", "nexus", "NexusTerminal")
        .map(|dirs| dirs.data_local_dir().to_path_buf());
    if options.topology.is_none() || options.store.is_none() {
        let Some(dir) = options.data_dir.clone().or(default_dir) else {
            bail!(
                "could not determine the Nexus data directory; pass --data-dir or explicit paths"
            );
        };
        options
            .topology
            .get_or_insert_with(|| dir.join("open-sessions.json"));
        options
            .store
            .get_or_insert_with(|| dir.join("output.sqlite3"));
    }
    let topology = options.topology.expect("topology path is resolved");
    let store = options.store.expect("store path is resolved");

    println!("topology: {}", topology.display());
    println!("output store: {}", store.display());
    if options.dry_run {
        println!("mode: dry run (no files are modified)");
    }

    migrate_topology(&topology, options.dry_run)?;
    migrate_store(&store, options.dry_run)?;
    if options.dry_run {
        println!("dry run complete; rerun without --dry-run to write the changes");
    } else {
        println!("migration complete; the app can open these stores with the new color model");
    }
    Ok(())
}

struct Options {
    data_dir: Option<PathBuf>,
    topology: Option<PathBuf>,
    store: Option<PathBuf>,
    dry_run: bool,
    help: bool,
}

impl Options {
    fn parse(args: impl Iterator<Item = String>) -> Result<Self> {
        let mut options = Self {
            data_dir: None,
            topology: None,
            store: None,
            dry_run: false,
            help: false,
        };
        let mut args = args;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--data-dir" => options.data_dir = Some(next_path(&mut args, "--data-dir")?),
                "--topology" => options.topology = Some(next_path(&mut args, "--topology")?),
                "--store" => options.store = Some(next_path(&mut args, "--store")?),
                "--dry-run" => options.dry_run = true,
                "-h" | "--help" => options.help = true,
                other => bail!("unknown argument {other:?}; try --help"),
            }
        }
        Ok(options)
    }
}

fn next_path(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<PathBuf> {
    args.next()
        .map(PathBuf::from)
        .with_context(|| format!("{flag} requires a path"))
}

fn print_help() {
    println!(
        "Usage: migrate-terminal-colors [OPTIONS]\n\
         \n\
         Options:\n\
           --data-dir <DIR>   Nexus data directory (defaults to the platform data dir)\n\
           --topology <PATH>  open-sessions.json to migrate\n\
           --store <PATH>     output.sqlite3 to migrate\n\
           --dry-run          report what would change without writing\n\
           -h, --help         show this help"
    );
}

fn backup_path(path: &Path) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    path.with_extension(format!("pre-156d-{stamp}.bak"))
}

fn backup(path: &Path) -> Result<PathBuf> {
    let target = backup_path(path);
    fs::copy(path, &target).with_context(|| {
        format!(
            "could not back up {} to {}; no files were modified",
            path.display(),
            target.display()
        )
    })?;
    Ok(target)
}

fn migrate_topology(path: &Path, dry_run: bool) -> Result<()> {
    if !path.exists() {
        println!("topology: not present, skipped");
        return Ok(());
    }
    let bytes = fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
    let mut value: Value = serde_json::from_slice(&bytes)
        .with_context(|| format!("{} is not valid JSON", path.display()))?;
    let mut changed = 0usize;
    rewrite_colors(&mut value, &mut changed);
    if changed == 0 {
        println!("topology: no old RGB colors found, unchanged");
        return Ok(());
    }
    if dry_run {
        println!("topology: would rewrite {changed} color objects");
        return Ok(());
    }
    let backup = backup(path)?;
    let temporary = path.with_extension("json.migrating");
    let mut file = fs::File::create(&temporary)
        .with_context(|| format!("could not create {}", temporary.display()))?;
    serde_json::to_writer(&mut file, &value)
        .with_context(|| format!("could not write {}", temporary.display()))?;
    file.write_all(b"\n")
        .with_context(|| format!("could not finish {}", temporary.display()))?;
    file.sync_all()
        .with_context(|| format!("could not flush {}", temporary.display()))?;
    drop(file);
    fs::rename(&temporary, path)
        .with_context(|| format!("could not replace {}", path.display()))?;
    println!(
        "topology: rewrote {changed} color objects (backup: {})",
        backup.display()
    );
    Ok(())
}

/// Rewrite any object that is exactly `{r,g,b}` with integer channels. That is the old
/// `RgbColor` shape; the new shape always carries a `kind` tag, so it is left untouched.
fn rewrite_colors(value: &mut Value, changed: &mut usize) {
    match value {
        Value::Object(map) => {
            if is_old_color(map) {
                let r = map.get("r").and_then(Value::as_u64).unwrap_or(0);
                let g = map.get("g").and_then(Value::as_u64).unwrap_or(0);
                let b = map.get("b").and_then(Value::as_u64).unwrap_or(0);
                *map = serde_json::Map::new();
                map.insert("kind".to_owned(), Value::String("rgb".to_owned()));
                map.insert("r".to_owned(), Value::from(r));
                map.insert("g".to_owned(), Value::from(g));
                map.insert("b".to_owned(), Value::from(b));
                *changed += 1;
                return;
            }
            for child in map.values_mut() {
                rewrite_colors(child, changed);
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite_colors(item, changed);
            }
        }
        _ => {}
    }
}

fn is_old_color(map: &serde_json::Map<String, Value>) -> bool {
    map.len() == 3
        && ["r", "g", "b"]
            .iter()
            .all(|key| map.get(*key).is_some_and(Value::is_u64))
}

fn migrate_store(path: &Path, dry_run: bool) -> Result<()> {
    if !path.exists() {
        println!("output store: not present, skipped");
        return Ok(());
    }
    let mut connection =
        Connection::open(path).with_context(|| format!("could not open {}", path.display()))?;
    let rows = read_legacy_chunks(&connection)?;
    if rows.is_empty() {
        println!("output store: no {LEGACY_ENCODING_V1} chunks, unchanged");
        return Ok(());
    }
    println!("output store: found {} old chunks", rows.len());
    if dry_run {
        return Ok(());
    }
    let backup = backup(path)?;
    let transaction = connection
        .transaction()
        .context("could not start the output-store transaction")?;
    for (block_id, chunk_index, payload, crc) in rows {
        let lines = decode_legacy_v1(&payload, crc).with_context(|| {
            format!("chunk {block_id}/{chunk_index} does not decode as {LEGACY_ENCODING_V1}")
        })?;
        let (payload, crc) = encode(&lines)
            .with_context(|| format!("chunk {block_id}/{chunk_index} could not be re-encoded"))?;
        transaction
            .execute(
                "UPDATE output_chunk
                 SET payload = ?1, payload_crc = ?2, encoding = ?3
                 WHERE block_id = ?4 AND chunk_index = ?5",
                params![
                    payload,
                    i64::from(crc),
                    nexus_output_store::ENCODING,
                    block_id,
                    chunk_index
                ],
            )
            .with_context(|| format!("could not update chunk {block_id}/{chunk_index}"))?;
    }
    transaction
        .commit()
        .context("could not commit the output-store migration")?;
    println!(
        "output store: rewrote chunks to {} (backup: {})",
        nexus_output_store::ENCODING,
        backup.display()
    );
    Ok(())
}

type LegacyChunk = (String, i64, Vec<u8>, u32);

fn read_legacy_chunks(connection: &Connection) -> Result<Vec<LegacyChunk>> {
    let mut statement = connection
        .prepare(
            "SELECT block_id, chunk_index, payload, payload_crc
             FROM output_chunk WHERE encoding = ?1",
        )
        .context("could not prepare the legacy chunk query")?;
    let rows = statement
        .query_map([LEGACY_ENCODING_V1], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Vec<u8>>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .context("could not read legacy chunks")?;
    let mut chunks = Vec::new();
    for row in rows {
        let (block_id, chunk_index, payload, crc) = row.context("could not read a legacy chunk")?;
        chunks.push((
            block_id,
            chunk_index,
            payload,
            u32::try_from(crc).unwrap_or(0),
        ));
    }
    Ok(chunks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::DeflateEncoder};
    use nexus_domain::{StyledLine, TerminalColor, TextStyle};
    use rusqlite::Connection;

    fn legacy_chunk(foreground: Option<(u8, u8, u8)>) -> (Vec<u8>, u32) {
        let mut body = Vec::new();
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.push(0);
        match foreground {
            Some((r, g, b)) => {
                body.push(1);
                body.extend_from_slice(&[r, g, b]);
            }
            None => body.push(0),
        }
        body.push(0);
        body.extend_from_slice(&u32::MAX.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.push(0);
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(&body).expect("deflate");
        let payload = encoder.finish().expect("deflate");
        let crc = crc32fast::hash(&payload);
        (payload, crc)
    }

    #[test]
    fn rewrites_only_the_untagged_color_shape() {
        let mut value: serde_json::Value = serde_json::from_str(
            r#"{"a":{"foreground":{"r":9,"g":8,"b":7}},
                "b":{"foreground":{"kind":"rgb","r":1,"g":2,"b":3}},
                "c":{"kind":"indexed","index":4}}"#,
        )
        .expect("json");
        let mut changed = 0;
        rewrite_colors(&mut value, &mut changed);
        assert_eq!(changed, 1);
        assert_eq!(
            value["a"]["foreground"],
            serde_json::json!({"kind":"rgb","r":9,"g":8,"b":7})
        );
        assert_eq!(
            value["b"]["foreground"],
            serde_json::json!({"kind":"rgb","r":1,"g":2,"b":3})
        );
        assert_eq!(value["c"], serde_json::json!({"kind":"indexed","index":4}));
    }

    #[test]
    fn migrates_a_v1_chunk_and_updates_encoding_and_crc() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("output.sqlite3");
        let connection = Connection::open(&path).expect("sqlite");
        connection
            .execute_batch(
                "CREATE TABLE output_chunk (
                    block_id TEXT NOT NULL,
                    chunk_index INTEGER NOT NULL,
                    payload BLOB NOT NULL,
                    payload_crc INTEGER NOT NULL,
                    encoding TEXT NOT NULL
                );",
            )
            .expect("schema");
        let (payload, crc) = legacy_chunk(Some((9, 8, 7)));
        connection
            .execute(
                "INSERT INTO output_chunk(block_id, chunk_index, payload, payload_crc, encoding)
                 VALUES ('block', 0, ?1, ?2, ?3)",
                params![payload, i64::from(crc), LEGACY_ENCODING_V1],
            )
            .expect("insert");
        drop(connection);

        migrate_store(&path, false).expect("migrate");

        let connection = Connection::open(&path).expect("sqlite");
        let (payload, crc, encoding): (Vec<u8>, i64, String) = connection
            .query_row(
                "SELECT payload, payload_crc, encoding FROM output_chunk",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("row");
        assert_eq!(encoding, nexus_output_store::ENCODING);
        let lines: Vec<StyledLine> =
            nexus_output_store::decode(&payload, u32::try_from(crc).expect("crc"))
                .expect("v2 decode");
        assert_eq!(
            lines[0].runs[0].style,
            TextStyle {
                foreground: Some(TerminalColor::Rgb { r: 9, g: 8, b: 7 }),
                ..TextStyle::default()
            }
        );
        assert!(lines[0].runs[0].cell_widths.is_empty());
        assert_eq!(
            lines[0].runs[0].text,
            String::new(),
            "the fixture stores no text; only colors are under test"
        );
    }
}
