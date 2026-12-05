use laravel::context::Context;
use laravel::str::Uuid;
use laravel::validation::InvalidInput;
use serde_json::{Map, Value};
use tracing::{error, warn};
use wirefleet_mqtt::broker::{ClientInfo, ConnectRequest, Handler};
use wirefleet_mqtt::packet::{Publish, ReasonCode};

use super::{command, commands_topic, values_topic};
use crate::actions::{pending_commands, record_values};
use crate::models::Device;

/// Lets devices use the broker, and records what they publish.
pub struct Gateway {
    /// The broker runs each connection in a task of its own, outside the application, so the
    /// gateway brings the context the broker started in to its database work.
    context: Context,
}

impl Gateway {
    pub fn new(context: Context) -> Self {
        Self { context }
    }

    /// Marks devices as seen now, such as the ones that stay connected without publishing.
    pub async fn mark_seen(&self, device_ids: &[Uuid]) {
        if device_ids.is_empty() {
            return;
        }

        let updated = self
            .context
            .clone()
            .scope(async {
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
}

impl Handler for Gateway {
    async fn authenticate(&self, request: &ConnectRequest<'_>) -> Result<(), ReasonCode> {
        let (Some(device_id), Some(token)) = (
            request.username,
            request.password.and_then(|password| std::str::from_utf8(password).ok()),
        ) else {
            return Err(ReasonCode::BadUserNameOrPassword);
        };
        if request.client_id != device_id {
            return Err(ReasonCode::ClientIdentifierNotValid);
        }

        let device = self
            .context
            .clone()
            .scope(Device::find_by_token(token))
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

    fn can_publish(&self, client: &ClientInfo, topic: &str) -> bool {
        topic == values_topic(&client.id)
    }

    fn can_subscribe(&self, client: &ClientInfo, filter: &str) -> bool {
        filter == commands_topic(&client.id)
    }

    async fn published(&self, client: &ClientInfo, publish: &Publish) -> Result<(), ReasonCode> {
        let values: Map<String, Value> =
            serde_json::from_slice(&publish.payload).map_err(|_| ReasonCode::PayloadFormatInvalid)?;
        let device_id = device_id(client).ok_or(ReasonCode::NotAuthorized)?;

        let recorded = self
            .context
            .clone()
            .scope(async {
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
            .context
            .clone()
            .scope(async {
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

fn device_id(client: &ClientInfo) -> Option<Uuid> {
    client.id.parse().ok()
}
