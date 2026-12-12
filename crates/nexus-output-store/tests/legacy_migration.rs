//! A legacy chunk must never disable the durable store.
//!
//! Disabling it sent every completed block back to full in-memory retention, which is how a
//! long-running app reached ~1.6 GB while the archive sat unused. The migration now rewrites
//! version-1 chunks in place and drops the ones the current decoder cannot read.

use std::sync::Arc;
use std::time::{Duration, Instant};

use nexus_domain::BlockId;
use nexus_domain::{StyledLine, StyledRun, TextStyle};
use nexus_output_store::{OutputStore, OutputStoreConfig, StoredBlockMeta};

fn line(text: &str) -> StyledLine {
    StyledLine {
        runs: vec![StyledRun {
            text: text.to_owned(),
            style: TextStyle::default(),
            hyperlink: None,
            cell_widths: Vec::new(),
        }],
        wrapped: false,
    }
}

#[test]
fn a_legacy_chunk_does_not_disable_the_store() {
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("output.sqlite3");
    let block = BlockId::new();
    {
        let store = OutputStore::open(OutputStoreConfig::at_path(&path));
        assert!(store.is_enabled(), "the fresh store must be enabled");
        assert!(store.import_block_sync(
            StoredBlockMeta {
                block_id: block,
                command: "seq 1 3".to_owned(),
                status: "completed".to_owned(),
                ..StoredBlockMeta::default()
            },
            0,
            vec![line("one"), line("two"), line("three")],
            3,
            80,
            false,
        ));
        assert!(store.flush_sync());
    }
    // Rewrite the chunk label the way a pre-156D archive looks. Its payload is a version-2
    // body, so the decoder rejects it and the migration drops the chunk instead of keeping a
    // row that would migrate on every startup.
    {
        let connection = rusqlite::Connection::open(&path).expect("sqlite");
        connection
            .execute(
                "UPDATE output_chunk SET encoding = 'nexus-binary-deflate/1'",
                [],
            )
            .expect("relabel");
    }

    let store = OutputStore::open(OutputStoreConfig::at_path(&path));
    assert!(
        store.is_enabled(),
        "a legacy archive must migrate instead of disabling the store: {:?}",
        store.status().last_error
    );
    let connection = rusqlite::Connection::open(&path).expect("sqlite");
    let legacy: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM output_chunk WHERE encoding = 'nexus-binary-deflate/1'",
            [],
            |row| row.get(0),
        )
        .expect("count");
    assert_eq!(legacy, 0, "no version-1 chunk may survive the migration");

    // The store still writes after the migration.
    let other = BlockId::new();
    assert!(store.import_block_sync(
        StoredBlockMeta {
            block_id: other,
            command: "echo hi".to_owned(),
            status: "completed".to_owned(),
            ..StoredBlockMeta::default()
        },
        0,
        vec![line("hi")],
        1,
        80,
        false,
    ));
    assert!(store.flush_sync());
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(served) = store.line(other, 0) {
            assert_eq!(served.plain_text(), "hi");
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the migrated store stopped serving rows"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(Arc::clone(&store));
}
