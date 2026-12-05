//! Site grabber over real HTTP: follows linked pages to the chosen depth.

use hizir_core::{app::grabber, domain::GrabOptions};
use hizir_infra::{HttpConfig, HttpFetcher};
use hizir_testkit::TestServer;

#[tokio::test(flavor = "multi_thread")]
async fn grabs_files_from_linked_pages() {
    let server = TestServer::start().await.unwrap();
    let fetcher = HttpFetcher::new(&HttpConfig::default()).unwrap();
    let options = GrabOptions {
        url: server.media_url("/site/index").to_string(),
        depth: 1,
        ..GrabOptions::default()
    };
    let result = grabber::grab(&fetcher, &options, |_| Vec::new())
        .await
        .unwrap();
    let names: Vec<_> = result
        .files
        .iter()
        .map(|file| file.url.path().to_owned())
        .collect();
    assert_eq!(names, ["/files/1000/a.zip", "/files/2000/b.pdf"]);
    assert_eq!(result.pages, 2);

    let all = GrabOptions {
        depth: 2,
        extensions: "zip".into(),
        ..options
    };
    let result = grabber::grab(&fetcher, &all, |_| Vec::new()).await.unwrap();
    assert_eq!(result.files.len(), 2);
    assert_eq!(result.pages, 3);

    let missing = GrabOptions {
        url: server.media_url("/site/nope").to_string(),
        ..GrabOptions::default()
    };
    assert!(
        grabber::grab(&fetcher, &missing, |_| Vec::new())
            .await
            .is_err()
    );
}
