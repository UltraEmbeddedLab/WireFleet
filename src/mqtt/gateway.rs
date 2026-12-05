use laravel::Application;
use laravel::str::Uuid;
use laravel::validation::InvalidInput;
use serde_json::{Map, Value};
use tracing::{error, warn};
use wirefleet_mqtt::broker::{ClientInfo, ConnectRequest, Handler};
use wirefleet_mqtt::packet::{Publish, ReasonCode};

use super::{SERVICE_CLIENT_PREFIX, SERVICE_USERNAME, command, commands_topic, is_service_password, values_topic};
use crate::actions::{pending_commands, record_values};
use crate::models::Device;

/// Lets devices and the application's service account use the broker, and records what devices
/// publish.
pub struct Gateway {
    app: Application,
    app_key: Option<String>,
}

impl Gateway {
    pub fn new(app: Application) -> Self {
        let app_key = app.config().app.key.clone();
        Self { app, app_key }
    }

    /// Marks devices as seen now, such as the ones that stay connected without publishing.
    pub async fn mark_seen(&self, device_ids: &[Uuid]) {
        if device_ids.is_empty() {
            return;
        }

        let updated = self
            .app
            .scope(async || {
                Device::query()
                    .filter(Device::id.is_in(device_ids))
                    .update()
                    .last_seen_at(Some(laravel::now().timestamp()))
                    .await
            })
            .await;
        if let Err(error) = updated {
            error!(%error, "failed to mark MQTT devices as seen");
        }
    }

    fn authenticate_service(&self, client_id: &str, password: &str) -> Result<(), ReasonCode> {
        let Some(app_key) = &self.app_key else {
            return Err(ReasonCode::NotAuthorized);
        };
        if !client_id.starts_with(SERVICE_CLIENT_PREFIX) {
            return Err(ReasonCode::ClientIdentifierNotValid);
        }
        match is_service_password(app_key, password) {
            true => Ok(()),
            false => Err(ReasonCode::BadUserNameOrPassword),
        }
    }

    async fn authenticate_device(&self, device_id: &str, client_id: &str, token: &str) -> Result<(), ReasonCode> {
        if client_id != device_id {
            return Err(ReasonCode::ClientIdentifierNotValid);
        }

        let device = self
            .app
            .scope(async || Device::find_by_token(token).await)
            .await
            .map_err(|error| {
                error!(%error, "failed to look up an MQTT device");
                ReasonCode::ServerUnavailable
            })?;
        match device {
            Some(device) if device.id.to_string() == device_id => Ok(()),
            _ => Err(ReasonCode::BadUserNameOrPassword),
        }
    }
}

impl Handler for Gateway {
    async fn authenticate(&self, request: &ConnectRequest<'_>) -> Result<(), ReasonCode> {
        let password = request
            .password
            .and_then(|password| std::str::from_utf8(password).ok())
            .ok_or(ReasonCode::BadUserNameOrPassword)?;

        match request.username {
            Some(SERVICE_USERNAME) => self.authenticate_service(request.client_id, password),
            Some(device_id) => self.authenticate_device(device_id, request.client_id, password).await,
            None => Err(ReasonCode::BadUserNameOrPassword),
        }
    }

    fn can_publish(&self, client: &ClientInfo, topic: &str) -> bool {
        match is_service(client) {
            true => commanded_device(topic).is_some(),
            false => topic == values_topic(&client.id),
        }
    }

    fn can_subscribe(&self, client: &ClientInfo, filter: &str) -> bool {
        !is_service(client) && filter == commands_topic(&client.id)
    }

    async fn published(&self, client: &ClientInfo, publish: &Publish) -> Result<(), ReasonCode> {
        if is_service(client) {
            return Ok(());
        }
        let values: Map<String, Value> =
            serde_json::from_slice(&publish.payload).map_err(|_| ReasonCode::PayloadFormatInvalid)?;
        let device_id = device_id(client).ok_or(ReasonCode::NotAuthorized)?;

        let recorded = self
            .app
            .scope(async || {
                let device = Device::find_or_fail(device_id).await?;
                record_values(device, values).await
            })
            .await;
        match recorded {
            Ok(_) => Ok(()),
            Err(error) if error.is::<InvalidInput>() => {
                warn!(device = %client.id, %error, "rejected values a device published over MQTT");
                Err(ReasonCode::PayloadFormatInvalid)
            }
            Err(error) => {
                error!(device = %client.id, %error, "failed to record values a device published over MQTT");
                Err(ReasonCode::ImplementationSpecificError)
            }
        }
    }

    async fn subscribed(&self, client: &ClientInfo, _filter: &str) -> Vec<Publish> {
        let Some(device_id) = device_id(client) else {
            return Vec::new();
        };

        let pending = self
            .app
            .scope(async || {
                let device = Device::find_or_fail(device_id).await?;
                pending_commands(&device).await
            })
            .await;
        match pending {
            Ok(values) if values.is_empty() => Vec::new(),
            Ok(values) => vec![command(device_id, values)],
            Err(error) => {
                error!(device = %client.id, %error, "failed to load pending commands for MQTT");
                Vec::new()
            }
        }
    }

    async fn connected(&self, client: &ClientInfo) {
        if let Some(device_id) = device_id(client) {
            self.mark_seen(&[device_id]).await;
        }
    }

    async fn disconnected(&self, client: &ClientInfo) {
        if let Some(device_id) = device_id(client) {
            self.mark_seen(&[device_id]).await;
        }
    }
}

fn is_service(client: &ClientInfo) -> bool {
    client.username.as_deref() == Some(SERVICE_USERNAME)
}

/// The device a client is, once it authenticated as one.
fn device_id(client: &ClientInfo) -> Option<Uuid> {
    match is_service(client) {
        true => None,
        false => client.id.parse().ok(),
    }
}

/// The device a commands topic addresses.
fn commanded_device(topic: &str) -> Option<Uuid> {
    topic.strip_prefix("devices/")?.strip_suffix("/commands")?.parse().ok()
}
