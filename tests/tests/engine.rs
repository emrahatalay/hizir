//! End-to-end scenarios required by the spec, against the local Range server.

mod common;

use std::time::{Duration, Instant};

use common::{MIB, file_sha256, settings, start};
use hizir_core::domain::{
    Checksum, ConnectionState, Connections, DownloadState, FailureReason, HashAlgorithm,
    NewDownload, Phase,
};
use hizir_testkit::{TestServer, expected_sha256};

#[tokio::test(flavor = "multi_thread")]
async fn multi_segment_download_matches_source() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        settings(directory.path()),
    )
    .await;
    let size = 24 * MIB + 123;
    let id = harness.add(server.url(size, "big.bin", "")).await;
    let view = harness.wait_for(id, DownloadState::Completed).await;
    assert_eq!(view.size, Some(size));
    assert_eq!(view.downloaded, size);
    assert_eq!(file_sha256(&view), expected_sha256(size, 0));
    assert!(server.requests() > 4, "expected several range requests");
}

#[tokio::test(flavor = "multi_thread")]
async fn server_without_range_support_falls_back_to_one_connection() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        settings(directory.path()),
    )
    .await;
    let size = 5 * MIB;
    let id = harness
        .add(server.url(size, "plain.bin", "norange=1"))
        .await;
    let view = harness.wait_for(id, DownloadState::Completed).await;
    assert_eq!(file_sha256(&view), expected_sha256(size, 0));
    assert_eq!(server.requests(), 2, "one probe plus one full download");
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_length_streams_to_the_end() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        settings(directory.path()),
    )
    .await;
    let size = 3 * MIB + 7;
    let id = harness
        .add(server.url(size, "chunked.bin", "nolength=1"))
        .await;
    let view = harness.wait_for(id, DownloadState::Completed).await;
    assert_eq!(view.size, Some(size));
    assert_eq!(file_sha256(&view), expected_sha256(size, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn dropped_connections_and_throttling_are_retried() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        settings(directory.path()),
    )
    .await;
    let size = 8 * MIB;
    let id = harness
        .add(server.url(size, "flaky.bin", "drop_after=300000&drops=4&throttle=2"))
        .await;
    let view = harness.wait_for(id, DownloadState::Completed).await;
    assert_eq!(file_sha256(&view), expected_sha256(size, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn details_show_connections_and_missing_parts() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        settings(directory.path()),
    )
    .await;
    let size = 8 * MIB;
    let id = harness
        .add(server.url(size, "details.bin", "rate=1000000"))
        .await;
    harness.wait_for_progress(id, MIB).await;
    let live = harness.engine.details(id).unwrap();
    assert_eq!(live.phase, Phase::Receiving);
    assert_eq!(live.size, Some(size));
    assert!(live.connections.len() > 1, "{:?}", live.connections);
    assert!(
        live.connections
            .iter()
            .any(|connection| connection.state == ConnectionState::Receiving
                && connection.downloaded > 0)
    );
    assert!(live.segments.iter().any(|segment| segment.active));
    for segment in &live.segments {
        assert!(segment.start <= segment.head && segment.head <= segment.end);
        assert!(segment.end <= size);
    }

    harness.engine.pause(id).await.unwrap();
    harness.wait_for(id, DownloadState::Paused).await;
    let paused = harness.engine.details(id).unwrap();
    assert_eq!(paused.phase, Phase::Idle);
    assert_eq!(paused.connections, Vec::new());
    let missing: u64 = paused.segments.iter().map(|s| s.end - s.start).sum();
    let view = harness.engine.view(id).await.unwrap().unwrap();
    assert_eq!(
        missing,
        size - view.downloaded,
        "missing parts match progress"
    );
    assert!(paused.segments.iter().all(|segment| !segment.active));
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_and_resume_in_process() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        settings(directory.path()),
    )
    .await;
    let size = 6 * MIB;
    let id = harness
        .add(server.url(size, "pause.bin", "rate=1000000"))
        .await;
    harness.wait_for_progress(id, MIB).await;
    harness.engine.pause(id).await.unwrap();
    let paused = harness.wait_for(id, DownloadState::Paused).await;
    assert!(paused.downloaded > 0 && paused.downloaded < size);
    harness.engine.resume(id).await.unwrap();
    let view = harness.wait_for(id, DownloadState::Completed).await;
    assert_eq!(file_sha256(&view), expected_sha256(size, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn source_change_is_detected_and_restart_downloads_new_content() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        settings(directory.path()),
    )
    .await;
    let size = 6 * MIB;
    let id = harness
        .add(server.url(size, "changing.bin", "rate=1000000"))
        .await;
    harness.wait_for_progress(id, MIB).await;
    harness.engine.pause(id).await.unwrap();
    harness.wait_for(id, DownloadState::Paused).await;
    server.change_content();
    harness.engine.resume(id).await.unwrap();
    let failed = harness.wait_for_failure(id).await;
    assert_eq!(failed.error, Some(FailureReason::SourceChanged));
    harness.engine.restart(id).await.unwrap();
    let view = harness.wait_for(id, DownloadState::Completed).await;
    assert_eq!(file_sha256(&view), expected_sha256(size, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn per_download_speed_limit_is_respected() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        settings(directory.path()),
    )
    .await;
    let size = 3 * MIB;
    let started = Instant::now();
    let id = harness
        .add_new(NewDownload {
            sources: vec![server.url(size, "limited.bin", "")],
            speed_limit: Some(MIB),
            ..NewDownload::default()
        })
        .await;
    harness.wait_for(id, DownloadState::Completed).await;
    let elapsed = started.elapsed();
    // 3 MiB at 1 MiB/s, minus the small initial burst, plus probe and setup.
    assert!(
        elapsed >= Duration::from_millis(2600),
        "too fast: {elapsed:?}"
    );
    assert!(
        elapsed <= Duration::from_millis(4500),
        "too slow: {elapsed:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn checksum_is_verified_while_streaming() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        settings(directory.path()),
    )
    .await;
    let size = 10 * MIB;
    let good = harness
        .add_new(NewDownload {
            sources: vec![server.url(size, "good.bin", "")],
            checksum: Some(Checksum {
                algorithm: HashAlgorithm::Sha256,
                expected: expected_sha256(size, 0),
            }),
            connections: Some(Connections::Adaptive),
            ..NewDownload::default()
        })
        .await;
    harness.wait_for(good, DownloadState::Completed).await;
    let bad = harness
        .add_new(NewDownload {
            sources: vec![server.url(MIB, "bad.bin", "")],
            checksum: Some(Checksum {
                algorithm: HashAlgorithm::Md5,
                expected: "00".repeat(16),
            }),
            ..NewDownload::default()
        })
        .await;
    let failed = harness.wait_for_failure(bad).await;
    assert_eq!(failed.error, Some(FailureReason::ChecksumMismatch));
}

#[tokio::test(flavor = "multi_thread")]
async fn mirrors_with_different_content_are_ignored() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        settings(directory.path()),
    )
    .await;
    let size = 8 * MIB;
    let id = harness
        .add_new(NewDownload {
            sources: vec![
                server.url(size, "m.bin", ""),
                server.url(size, "m.bin", "mirror=1"),
                server.url(size + 1, "m.bin", ""),
            ],
            ..NewDownload::default()
        })
        .await;
    let view = harness.wait_for(id, DownloadState::Completed).await;
    assert_eq!(file_sha256(&view), expected_sha256(size, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn preview_reports_name_size_and_folder_without_adding() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        settings(directory.path()),
    )
    .await;
    let new = NewDownload {
        sources: vec![server.url(5 * MIB, "setup.bin", "")],
        ..NewDownload::default()
    };
    let preview = harness.engine.preview(&new).await.unwrap();
    assert_eq!(preview.file_name, "setup.bin");
    assert_eq!(preview.size, Some(5 * MIB));
    assert!(preview.resumable);
    assert_eq!(preview.directory, directory.path());
    assert!(harness.engine.snapshot().is_empty(), "nothing was added");

    let plain = NewDownload {
        sources: vec![server.url(MIB, "plain.bin", "norange=1")],
        file_name: Some("renamed.bin".into()),
        ..NewDownload::default()
    };
    let preview = harness.engine.preview(&plain).await.unwrap();
    assert_eq!(preview.file_name, "renamed.bin");
    assert!(!preview.resumable);
}

#[tokio::test(flavor = "multi_thread")]
async fn uses_hizir_partial_file_until_completed_and_prevents_name_races() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        settings(directory.path()),
    )
    .await;
    let size = 4 * MIB;
    let id = harness
        .add(server.url(size, "atomic.bin", "rate=1000000"))
        .await;
    harness.wait_for_progress(id, MIB).await;
    harness.engine.pause(id).await.unwrap();
    harness.wait_for(id, DownloadState::Paused).await;
    assert!(
        directory.path().join("atomic.bin.hizir").exists(),
        "partial file must carry .hizir extension"
    );
    assert!(
        !directory.path().join("atomic.bin").exists(),
        "final file must not exist before completion"
    );
    harness.engine.resume(id).await.unwrap();
    let done = harness.wait_for(id, DownloadState::Completed).await;
    assert_eq!(done.file_name.as_deref(), Some("atomic.bin"));
    assert!(directory.path().join("atomic.bin").exists());
    assert!(!directory.path().join("atomic.bin.hizir").exists());
    assert_eq!(file_sha256(&done), expected_sha256(size, 0));

    // Concurrent downloads with identical desired file names must reserve unique names atomically.
    let mut ids = Vec::new();
    for _ in 0..3 {
        ids.push(harness.add(server.url(MIB, "dup.bin", "")).await);
    }
    let mut names = Vec::new();
    for dup_id in ids {
        let view = loop {
            let current = harness.engine.view(dup_id).await.unwrap().unwrap();
            if current.state == DownloadState::Completed {
                break current;
            }
            assert_ne!(current.state, DownloadState::Failed, "{:?}", current.error);
            tokio::time::sleep(Duration::from_millis(25)).await;
        };
        assert_eq!(file_sha256(&view), expected_sha256(MIB, 0));
        names.push(view.file_name.unwrap());
    }
    names.sort();
    assert_eq!(names, ["dup (1).bin", "dup (2).bin", "dup.bin"]);
}
