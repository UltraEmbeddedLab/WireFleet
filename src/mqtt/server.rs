use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};

use laravel::container::{Inject, singleton};
use laravel::context::Context;
use laravel::str::Uuid;
use laravel::task;
use serde_json::{Map, Value};
use tokio::net::TcpListener;
use tracing::{info, warn};
use wirefleet_mqtt::broker::{Broker, Config};
use wirefleet_mqtt::packet::Publish;
use wirefleet_mqtt::tls::{self, ClientAuth, Identity, ServerConfig};

use super::{Certificates, Gateway, command};
use crate::config::mqtt::Mqtt;

/// The MQTT broker devices connect to. It runs in the web server's process, so one WireFleet
/// process serves both the dashboard and the devices.
#[derive(Default)]
pub struct Server {
    broker: OnceLock<Broker<Gateway>>,
}

#[singleton]
async fn server() -> laravel::Result<Server> {
    Ok(Server::default())
}

/// Starts the broker with the web server, then keeps the devices that stay connected without
/// publishing marked as seen. A broker that failed to start, such as on a busy port, tries again.
pub async fn tick(server: Inject<Server>) -> laravel::Result<()> {
    match server.broker.get() {
        Some(broker) => broker.handler().mark_seen(&server.connected_devices()).await,
        None => {
            server.start().await?;
        }
    }

    Ok(())
}

impl Server {
    /// Accepts devices on the configured listeners until the process stops, and returns where
    /// plain MQTT listens.
    pub async fn start(&self) -> laravel::Result<SocketAddr> {
        let context =
            Context::current().ok_or_else(|| laravel::Error::msg("start the MQTT broker inside the application"))?;
        let config = laravel::config();
        let mqtt = config.section::<Mqtt>();

        let tls = tls_config(mqtt, &config.app.base_path).await?;
        let plain = TcpListener::bind((mqtt.server_host.as_str(), mqtt.server_port)).await?;
        let address = plain.local_addr()?;
        let secure = match tls {
            Some(tls) => Some((
                TcpListener::bind((mqtt.server_tls_host.as_str(), mqtt.server_tls_port)).await?,
                tls,
            )),
            None => None,
        };

        let broker = Broker::new(broker_config(mqtt), Gateway::new(context));
        if self.broker.set(broker.clone()).is_err() {
            return Err(laravel::Error::msg("the MQTT broker is already running"));
        }

        info!("MQTT broker listening on {address}");
        if config.app.env.is_production() && !address.ip().is_loopback() {
            warn!("plain MQTT is reachable from the network; set MQTT_SERVER_HOST=127.0.0.1 and let devices use TLS");
        }
        task::spawn({
            let broker = broker.clone();
            async move { broker.serve(plain).await }
        });
        if let Some((listener, tls)) = secure {
            info!("MQTT broker listening on {} over TLS", listener.local_addr()?);
            task::spawn({
                let broker = broker.clone();
                async move { broker.serve_tls(listener, tls).await }
            });
        }
        task::spawn(async move {
            stopping().await;
            broker.shutdown();
        });

        Ok(address)
    }

    /// Sends desired values to a device right away when it's connected. A device that misses them
    /// still gets them: pending commands arrive when it subscribes again, or when it polls over HTTP.
    pub fn send(&self, device_id: Uuid, values: Map<String, Value>) {
        self.publish(command(device_id, values));
    }

    /// Sends a message to the devices subscribed to its topic right away, when the broker runs in
    /// this process.
    pub fn publish(&self, publish: Publish) {
        let Some(broker) = self.broker.get() else {
            return;
        };
        let topic = publish.topic.clone();
        if let Err(error) = broker.publish(publish) {
            warn!(%topic, %error, "could not publish over MQTT");
        }
    }

    /// The devices that are connected right now.
    pub fn connected_devices(&self) -> Vec<Uuid> {
        let clients = self.broker.get().map(Broker::connected_clients).unwrap_or_default();

        clients.iter().filter_map(|client_id| client_id.parse().ok()).collect()
    }

    /// Closes a device's connection right away, such as after its token changed or it was deleted,
    /// since the broker checks credentials only when a device connects.
    pub fn disconnect(&self, device_id: Uuid) {
        if let Some(broker) = self.broker.get() {
            broker.disconnect(&device_id.to_string());
        }
    }
}

fn broker_config(mqtt: &Mqtt) -> Config {
    Config {
        max_packet_size: 256 * 1024,
        max_keep_alive: Some(300),
        max_connections_per_ip: mqtt.max_connections_per_ip,
        // Devices publish to their own topics only, so retained messages would only let one device
        // fill the server's memory...
        retain_available: false,
        ..Config::default()
    }
}

/// The TLS listener's configuration. With a device authority, devices may present a certificate
/// from it; the others still connect with their token.
async fn tls_config(mqtt: &Mqtt, base_path: &std::path::Path) -> laravel::Result<Option<Arc<ServerConfig>>> {
    match (&mqtt.server_tls_certificate, &mqtt.server_tls_key) {
        (Some(certificate), Some(key)) => {
            let identity = Identity::from_pem_files(base_path.join(certificate), base_path.join(key))?;
            let client_auth = match laravel::resolve::<Certificates>().await?.authority() {
                Some(authority) => ClientAuth::Optional(authority.roots()?),
                None => ClientAuth::None,
            };
            Ok(Some(Arc::new(tls::server_config(identity, client_auth)?)))
        }
        (None, None) => Ok(None),
        _ => Err(laravel::Error::msg(
            "Set both MQTT_SERVER_TLS_CERT and MQTT_SERVER_TLS_KEY to serve MQTT over TLS.",
        )),
    }
}

/// Resolves when Ctrl+C or `SIGTERM` stops the server, so devices are told the server is going
/// away while the web server finishes its requests.
async fn stopping() {
    let interrupt = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut terminate) => {
                terminate.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    task::select! {
        () = interrupt => {}
        () = terminate => {}
    }
}
