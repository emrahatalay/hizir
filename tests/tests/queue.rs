//! Queue limits and the daily time window.

mod common;

use std::{collections::HashSet, time::Duration};

use common::{MIB, settings, start};
use hizir_core::{
    domain::{DownloadState, EVERY_DAY, LifecycleEvent, NewDownload, Queue, QueueWindow},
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
        days: EVERY_DAY,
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

#[tokio::test(flavor = "multi_thread")]
async fn each_queue_has_its_own_slots_and_window() {
    let server = TestServer::start().await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let now = SystemClock.local_minute_of_day();
    let mut config = settings(directory.path());
    config.max_concurrent = 1;
    config.queues = vec![
        Queue {
            id: 1,
            name: "Second".into(),
            max_concurrent: 1,
            window: None,
        },
        Queue {
            id: 2,
            name: "Night".into(),
            max_concurrent: 1,
            window: Some(QueueWindow {
                start_minute: (now + 120) % 1440,
                stop_minute: (now + 180) % 1440,
                days: EVERY_DAY,
            }),
        },
    ];
    let harness = start(
        directory.path(),
        &directory.path().join("db.sqlite"),
        config,
    )
    .await;
    let add = |name: &str, queue: u32| NewDownload {
        sources: vec![server.url(4 * MIB, name, "rate=500000")],
        queue,
        ..NewDownload::default()
    };
    let main = harness.add_new(add("main.bin", 0)).await;
    let second = harness.add_new(add("second.bin", 1)).await;
    let night = harness.add_new(add("night.bin", 2)).await;
    let moved = harness.add_new(add("moved.bin", 0)).await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let state = |id| {
        harness
            .engine
            .snapshot()
            .into_iter()
            .find(|view| view.id == id)
            .map(|view| view.state)
    };
    assert_eq!(state(main), Some(DownloadState::Running));
    assert_eq!(state(second), Some(DownloadState::Running), "own slot");
    assert_eq!(state(night), Some(DownloadState::Queued), "window closed");
    assert_eq!(
        state(moved),
        Some(DownloadState::Queued),
        "main queue is full"
    );

    harness.engine.set_queue(main, 2).await.unwrap();
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert_eq!(
        state(main),
        Some(DownloadState::Queued),
        "moved into the closed window"
    );
    assert_eq!(
        state(moved),
        Some(DownloadState::Running),
        "took the freed slot"
    );
}
