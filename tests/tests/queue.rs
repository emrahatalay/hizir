//! Queue limits and the daily time window.

mod common;

use std::{collections::HashSet, time::Duration};

use common::{MIB, settings, start};
use hizir_core::{
    domain::{DownloadState, LifecycleEvent, QueueWindow},
    ports::Clock,
};
use hizir_infra::SystemClock;
use hizir_testkit::TestServer;

#[tokio::test(flavor = "multi_thread")]
async fn never_runs_more_than_max_concurrent() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut config = settings(directory.path());
    config.max_concurrent = 2;
    let mut harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        config,
    )
    .await;
    let mut ids = HashSet::new();
    for index in 0..5 {
        ids.insert(
            harness
                .add(server.url(MIB, &format!("{index}.bin"), "rate=2000000"))
                .await,
        );
    }
    let mut running = HashSet::new();
    let mut completed = HashSet::new();
    let mut peak = 0;
    let wait = async {
        while completed.len() < ids.len() {
            if let Ok(LifecycleEvent::Upserted(view)) = harness.events.recv().await {
                match view.state {
                    DownloadState::Running => {
                        running.insert(view.id);
                    }
                    DownloadState::Completed => {
                        running.remove(&view.id);
                        completed.insert(view.id);
                    }
                    DownloadState::Queued => {}
                    other => panic!("unexpected {other:?}"),
                }
                peak = peak.max(running.len());
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(60), wait)
        .await
        .expect("timed out");
    assert_eq!(peak, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn closed_window_keeps_downloads_queued() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let now = SystemClock.local_minute_of_day();
    let mut config = settings(directory.path());
    config.queue_window = Some(QueueWindow {
        start_minute: (now + 120) % 1440,
        stop_minute: (now + 180) % 1440,
    });
    let harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        config,
    )
    .await;
    let id = harness.add(server.url(MIB, "later.bin", "")).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let state = harness
        .engine
        .snapshot()
        .into_iter()
        .find(|view| view.id == id)
        .map(|view| view.state);
    assert_eq!(state, Some(DownloadState::Queued));
    assert_eq!(server.requests(), 0);
}
