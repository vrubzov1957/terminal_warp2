use super::*;
use nexus_domain::{StyledLine, StyledRun, TerminalColor, TextStyle};
use std::time::{Duration, Instant};

fn meta(block_id: BlockId) -> StoredBlockMeta {
    StoredBlockMeta {
        block_id,
        session_id: "session".to_owned(),
        pane_id: "pane".to_owned(),
        command: "seq 1 1000".to_owned(),
        cwd: Some("/tmp".to_owned()),
        status: "completed".to_owned(),
        created_at_ms: 1,
        completed_at_ms: Some(2),
        exit_code: Some(0),
    }
}

fn line(text: &str) -> StyledLine {
    StyledLine {
        runs: vec![StyledRun {
            text: text.to_owned(),
            style: TextStyle {
                foreground: Some(TerminalColor::rgb(nexus_domain::RgbColor::new(10, 20, 30))),
                ..TextStyle::default()
            },
            hyperlink: None,
            cell_widths: vec![1; text.len()],
        }],
        wrapped: false,
    }
}

fn wait_for_line(store: &OutputStore, block_id: BlockId, line: usize) -> Option<Arc<StyledLine>> {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(value) = store.line(block_id, line) {
            return Some(value);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn completed_block_pages_every_line_after_the_writer_commits() {
    let directory = tempfile::tempdir().expect("tempdir");
    let store = OutputStore::open(OutputStoreConfig::at_path(
        directory.path().join("output.sqlite3"),
    ));
    let block_id = BlockId::new();
    let lines = (0..600)
        .map(|index| line(&format!("line {index}")))
        .collect();
    assert!(store.import_block_sync(meta(block_id), 0, lines, 600, 80, false));
    let layout = store.layout(block_id).expect("layout");
    assert_eq!(layout.total_lines, 600);
    assert!(layout.chunks.len() >= 3);
    assert_eq!(
        wait_for_line(&store, block_id, 599)
            .expect("last line")
            .plain_text(),
        "line 599"
    );
    assert_eq!(
        wait_for_line(&store, block_id, 10)
            .expect("first line")
            .plain_text(),
        "line 10"
    );
}

#[test]
fn a_reopened_store_serves_previously_written_rows() {
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("output.sqlite3");
    let block_id = BlockId::new();
    {
        let store = OutputStore::open(OutputStoreConfig::at_path(&path));
        assert!(store.import_block_sync(meta(block_id), 0, vec![line("persisted")], 1, 20, false));
        assert!(store.flush_sync());
    }
    let store = OutputStore::open(OutputStoreConfig::at_path(&path));
    store.ensure_layout(block_id);
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(layout) = store.layout(block_id)
            && !layout.is_empty()
        {
            assert_eq!(layout.total_lines, 1);
            break;
        }
        assert!(Instant::now() < deadline, "layout did not load");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        wait_for_line(&store, block_id, 0)
            .expect("restored line")
            .plain_text(),
        "persisted"
    );
}

#[test]
fn corrupt_payload_is_reported_missing_instead_of_panicking() {
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("output.sqlite3");
    let block_id = BlockId::new();
    let store = OutputStore::open(OutputStoreConfig::at_path(&path));
    assert!(store.import_block_sync(meta(block_id), 0, vec![line("damaged")], 1, 20, false));
    assert!(store.flush_sync());
    drop(store);
    let connection = rusqlite::Connection::open(&path).expect("sqlite");
    connection
        .execute("UPDATE output_chunk SET payload = X'00'", [])
        .expect("corrupt payload");
    drop(connection);
    let store = OutputStore::open(OutputStoreConfig::at_path(&path));
    store.ensure_layout(block_id);
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let _ = store.line(block_id, 0);
        if let Some(state) = store.chunk_state(block_id, 0)
            && state == ChunkState::Missing
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "corrupt chunk was not marked missing"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(store.line(block_id, 0).is_none());
}

#[test]
fn quota_pruning_drops_the_oldest_block() {
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("output.sqlite3");
    let store = OutputStore::open(OutputStoreConfig {
        database_path: Some(path.clone()),
        quota_bytes: 256,
        max_blocks: 10,
        cache_bytes: 1024 * 1024,
    });
    let first = BlockId::new();
    let second = BlockId::new();
    assert!(store.import_block_sync(
        StoredBlockMeta {
            created_at_ms: 1,
            ..meta(first)
        },
        0,
        (0..40).map(|index| line(&format!("old {index}"))).collect(),
        40,
        80,
        false
    ));
    assert!(store.import_block_sync(
        StoredBlockMeta {
            created_at_ms: 2,
            ..meta(second)
        },
        0,
        (0..40).map(|index| line(&format!("new {index}"))).collect(),
        40,
        80,
        false
    ));
    assert!(store.flush_sync());
    let connection = rusqlite::Connection::open(&path).expect("sqlite");
    let count: i64 = connection
        .query_row("SELECT COUNT(*) FROM output_block", [], |row| row.get(0))
        .expect("count");
    assert!(count < 2, "quota pruning kept both blocks");
}
