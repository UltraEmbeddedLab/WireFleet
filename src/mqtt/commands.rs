use std::time::Duration;

use laravel::config::Section;
use laravel::config::app::App;
use laravel::container::singleton;
use laravel::str::{self, Uuid};
use serde_json::{Map, Value};
use tokio::sync::Mutex;
use tokio::time::timeout;
use tracing::warn;
use wirefleet_mqtt::Error;
use wirefleet_mqtt::client::Client;
use wirefleet_mqtt::packet::{Connect, ProtocolVersion};

use super::{SERVICE_CLIENT_PREFIX, SERVICE_USERNAME, command, service_password};
use crate::config::mqtt::Mqtt;

const SEND_TIMEOUT: Duration = Duration::from_secs(5);

/// Sends commands to devices through the broker that `mqtt:start` runs, over one connection per
/// process that reconnects when needed.
pub struct Commands {
    host: String,
    port: u16,
    password: Option<String>,
    client: Mutex<Option<Client>>,
}

#[singleton]
async fn commands(mqtt: Section<Mqtt>, app: Section<App>) -> laravel::Result<Commands> {
    Ok(Commands::new(&mqtt.host, mqtt.port, app.key.as_deref()))
}

impl Commands {
    /// Commands sent to the broker at `host:port`, with the service account `app_key` unlocks.
    pub fn new(host: &str, port: u16, app_key: Option<&str>) -> Self {
        Self {
            host: host.to_owned(),
            port,
            password: app_key.map(service_password),
            client: Mutex::new(None),
        }
    }

    /// Sends desired values to a device. A device that misses them still gets them: pending
    /// commands arrive when it subscribes again, or when it polls over HTTP.
    pub async fn send(&self, device_id: Uuid, values: Map<String, Value>) {
        match timeout(SEND_TIMEOUT, self.publish(device_id, values)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => warn!(%device_id, %error, "could not send a command over MQTT"),
            Err(_) => warn!(%device_id, "timed out sending a command over MQTT"),
        }
    }

    async fn publish(&self, device_id: Uuid, values: Map<String, Value>) -> Result<(), Error> {
        let client = self.client().await?;
        client.publish(command(device_id, values)).await
    }

    async fn client(&self) -> Result<Client, Error> {
        let mut client = self.client.lock().await;
        if let Some(connected) = client.as_ref().filter(|client| client.is_connected()) {
            return Ok(connected.clone());
        }

        let password = self
            .password
            .clone()
            .ok_or(Error::InvalidRequest("APP_KEY is not set"))?;
        let client_id = format!("{SERVICE_CLIENT_PREFIX}{}", str::random(16));
        let connect = Connect {
            username: Some(SERVICE_USERNAME.into()),
            password: Some(password.into()),
            ..Connect::new(ProtocolVersion::V5, client_id)
        };
        let (connected, _events) = Client::connect_tcp((self.host.as_str(), self.port), connect).await?;

        *client = Some(connected.clone());
        Ok(connected)
    }
}
