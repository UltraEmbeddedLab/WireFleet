//! A broker that lets every client in, for trying the crate out and for interoperability tests:
//!
//! ```sh
//! cargo run -p wirefleet-mqtt --example broker -- 127.0.0.1:1883
//! cargo run -p wirefleet-mqtt --example broker -- 127.0.0.1:1883 127.0.0.1:8883 server.pem server.key
//! ```

use std::sync::Arc;

use tokio::net::TcpListener;
use tokio::task::JoinSet;
use wirefleet_mqtt::broker::{AllowAll, Broker, Config};
use wirefleet_mqtt::tls::{self, ClientAuth, Identity};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let broker = Broker::new(Config::default(), AllowAll);
    let mut listeners = JoinSet::new();

    let address = arguments.first().map_or("127.0.0.1:1883", String::as_str);
    let listener = TcpListener::bind(address).await?;
    let serving = broker.clone();
    listeners.spawn(async move { serving.serve(listener).await });
    println!("MQTT on {address}");

    if let [_, tls_address, certificate, key] = &arguments[..] {
        let config = tls::server_config(Identity::from_pem_files(certificate, key)?, ClientAuth::None)?;
        let listener = TcpListener::bind(tls_address).await?;
        let serving = broker.clone();
        listeners.spawn(async move { serving.serve_tls(listener, Arc::new(config)).await });
        println!("MQTT over TLS on {tls_address}");
    }

    tokio::signal::ctrl_c().await?;
    broker.shutdown();
    listeners.join_all().await;

    Ok(())
}
