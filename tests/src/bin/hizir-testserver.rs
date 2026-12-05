//! Standalone test server for benchmarks: `hizir-testserver [address]`.

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let address = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:8737".into());
    let server = hizir_testkit::TestServer::bind(&address).await?;
    println!("listening on http://{}", server.address());
    tokio::signal::ctrl_c().await
}
