//! A broker that lets every client in, for trying the crate out and for interoperability tests:
//!
//! ```sh
//! cargo run -p wirefleet-mqtt --example broker -- 127.0.0.1:1883
//! ```

use tokio::net::TcpListener;
use wirefleet_mqtt::broker::{AllowAll, Broker, Config};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let address = std::env::args().nth(1).unwrap_or_else(|| "127.0.0.1:1883".into());
    let listener = TcpListener::bind(&address).await?;
    let broker = Broker::new(Config::default(), AllowAll);
    let serving = broker.clone();
    let server = tokio::spawn(async move { serving.serve(listener).await });
    println!("MQTT broker listening on {address}");

    tokio::signal::ctrl_c().await?;
    broker.shutdown();
    server.await?;

    Ok(())
}
