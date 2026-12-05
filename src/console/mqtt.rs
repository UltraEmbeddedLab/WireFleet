use std::sync::Arc;
use std::time::Duration;

use laravel::Application;
use laravel::config::Section;
use laravel::console::{Console, Shutdown, command};
use laravel::str::Uuid;
use laravel::task;
use tokio::net::TcpListener;
use wirefleet_mqtt::broker::{Broker, Config};
use wirefleet_mqtt::tls::{self, Identity, ServerConfig};

use crate::config::mqtt::Mqtt;
use crate::mqtt::Gateway;

/// How often devices that stay connected are marked as seen, well within the dashboard's
/// five-minute online window.
const PRESENCE_INTERVAL: Duration = Duration::from_secs(60);

/// Run the MQTT broker that devices connect to.
#[command("mqtt:start", long_running)]
async fn start(app: &Application, mqtt: Section<Mqtt>, console: &mut Console) -> laravel::Result<()> {
    let shutdown = console.trap_shutdown()?;
    let config = Config {
        max_packet_size: 256 * 1024,
        max_keep_alive: Some(300),
        ..Config::default()
    };
    let broker = Broker::new(config, Gateway::new(app.clone()));

    let plain = TcpListener::bind((mqtt.server_host.as_str(), mqtt.server_port)).await?;
    console.info(format!("MQTT broker listening on {}.", plain.local_addr()?));
    if app.config().app.env.is_production() && !plain.local_addr()?.ip().is_loopback() {
        console
            .warn("Plain MQTT is reachable from the network. Set MQTT_SERVER_HOST=127.0.0.1 and let devices use TLS.");
    }
    let secure = match tls_config(app, &mqtt)? {
        Some(config) => {
            let listener = TcpListener::bind((mqtt.server_tls_host.as_str(), mqtt.server_tls_port)).await?;
            console.info(format!("MQTT broker listening on {} over TLS.", listener.local_addr()?));
            Some((listener, config))
        }
        None => None,
    };

    task::join!(
        broker.serve(plain),
        async {
            if let Some((listener, config)) = secure {
                broker.serve_tls(listener, config).await;
            }
        },
        keep_connected_devices_seen(&broker, shutdown.clone()),
        async {
            shutdown.wait().await;
            broker.shutdown();
        },
    );

    Ok(())
}

fn tls_config(app: &Application, mqtt: &Mqtt) -> laravel::Result<Option<Arc<ServerConfig>>> {
    let base_path = &app.config().app.base_path;
    match (&mqtt.server_tls_certificate, &mqtt.server_tls_key) {
        (Some(certificate), Some(key)) => {
            let identity = Identity::from_pem_files(base_path.join(certificate), base_path.join(key))?;
            Ok(Some(Arc::new(tls::server_config(identity, None)?)))
        }
        (None, None) => Ok(None),
        _ => Err(laravel::Error::msg(
            "Set both MQTT_SERVER_TLS_CERT and MQTT_SERVER_TLS_KEY to serve MQTT over TLS.",
        )),
    }
}

async fn keep_connected_devices_seen(broker: &Broker<Gateway>, shutdown: Shutdown) {
    loop {
        task::select! {
            () = task::sleep(PRESENCE_INTERVAL) => {}
            () = shutdown.wait() => return,
        }

        let devices: Vec<Uuid> = broker
            .connected_clients()
            .iter()
            .filter_map(|client_id| client_id.parse().ok())
            .collect();
        broker.handler().mark_seen(&devices).await;
    }
}
