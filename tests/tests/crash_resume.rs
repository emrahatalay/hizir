//! "Pause → kill the process → resume" without data loss.
//!
//! The engine runs on its own runtime, which is torn down without a graceful shutdown: no
//! final checkpoint, tasks dropped mid-write. A fresh engine on the same database must resume
//! from the last checkpoint and produce an identical file.

mod common;

use std::time::Duration;

use common::{MIB, file_sha256, settings, start};
use hizir_core::domain::DownloadState;
use hizir_testkit::{TestServer, expected_sha256};

#[test]
fn hard_kill_then_resume_produces_identical_file() {
    let server_runtime = tokio::runtime::Runtime::new().unwrap();
    let server = server_runtime.block_on(TestServer::start()).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("db.sqlite");
    let size = 8 * MIB;
    let url = server.url(size, "crash.bin", "rate=400000");

    let first = tokio::runtime::Runtime::new().unwrap();
    let (id, before_kill) = first.block_on(async {
        let harness = start(directory.path(), &database, settings(directory.path())).await;
        let id = harness.add(url.clone()).await;
        harness.wait_for_progress(id, 2 * MIB).await;
        // Let at least one checkpoint (every 1.5 s) reach the database.
        tokio::time::sleep(Duration::from_secs(2)).await;
        let downloaded = harness.engine.snapshot()[0].downloaded;
        (id, downloaded)
    });
    first.shutdown_background();
    assert!(
        before_kill < size,
        "finished before the kill; slow the server down"
    );

    let second = tokio::runtime::Runtime::new().unwrap();
    second.block_on(async {
        let mut harness = start(directory.path(), &database, settings(directory.path())).await;
        let resumed_from = harness
            .engine
            .snapshot()
            .iter()
            .find(|view| view.id == id)
            .map(|view| view.downloaded);
        assert!(
            resumed_from.is_some_and(|bytes| bytes > 0),
            "progress was not persisted"
        );
        let view = harness.wait_for(id, DownloadState::Completed).await;
        assert_eq!(file_sha256(&view), expected_sha256(size, 0));
    });
}

/// A same-named file next to a paused download (whose `.hizir` partial is gone) is a user's
/// file, not an old-style partial: it is never renamed or deleted, and the download starts
/// over under a free name.
#[test]
fn same_named_file_is_not_taken_for_a_partial_download() {
    let server_runtime = tokio::runtime::Runtime::new().unwrap();
    let server = server_runtime.block_on(TestServer::start()).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("db.sqlite");
    let size = 4 * MIB;
    let url = server.url(size, "mine.bin", "rate=1000000");

    let first = tokio::runtime::Runtime::new().unwrap();
    let id = first.block_on(async {
        let mut harness = start(directory.path(), &database, settings(directory.path())).await;
        let id = harness.add(url.clone()).await;
        harness.wait_for_progress(id, MIB).await;
        harness.engine.pause(id).await.unwrap();
        harness.wait_for(id, DownloadState::Paused).await;
        harness.engine.shutdown().await;
        id
    });
    drop(first);
    let partial = directory.path().join("mine.bin.hizir");
    let users = directory.path().join("mine.bin");
    std::fs::remove_file(&partial).unwrap();
    std::fs::write(&users, b"the user's own file").unwrap();

    let second = tokio::runtime::Runtime::new().unwrap();
    second.block_on(async {
        let mut harness = start(directory.path(), &database, settings(directory.path())).await;
        harness.engine.resume(id).await.unwrap();
        let view = harness.wait_for(id, DownloadState::Completed).await;
        assert_eq!(view.file_name.as_deref(), Some("mine (1).bin"));
        assert_eq!(file_sha256(&view), expected_sha256(size, 0));
    });
    assert_eq!(std::fs::read(&users).unwrap(), b"the user's own file");
}
