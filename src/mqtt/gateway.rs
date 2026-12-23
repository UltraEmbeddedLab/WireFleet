use laravel::context::Context;
use laravel::http::StatusCode;
use laravel::rate_limit::{self, Limit};
use laravel::str::Uuid;
use laravel::validation::InvalidInput;
use serde_json::{Map, Value};
use tracing::{error, warn};
use wirefleet_mqtt::broker::{ClientInfo, ConnectRequest, Handler};
use wirefleet_mqtt::packet::{Publish, ReasonCode};

use super::{
    Server, command, commands_topic, fingerprint, firmware_chunks_topic, firmware_requests_topic,
    firmware_status_topic, firmware_topic, values_topic,
};
use crate::actions::{pending_commands, record_values};
use crate::firmware;
use crate::models::Device;

/// How many value messages a device may publish a minute, like the HTTP API allows. Firmware
/// requests don't count, so an update downloads at full speed.
const VALUES_PER_MINUTE: u32 = 120;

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

    async fn find(
        &self,
        query: impl Future<Output = laravel::Result<Option<Device>>>,
    ) -> Result<Option<Device>, ReasonCode> {
        self.context.clone().scope(query).await.map_err(|error| {
            error!(%error, "failed to look up an MQTT device");
            ReasonCode::ServerUnavailable
        })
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
    /// A device proves who it is with its certificate, which TLS already verified, or else with its
    /// token. A device that has a certificate can't connect with its token alone.
    async fn authenticate(&self, request: &ConnectRequest<'_>) -> Result<(), ReasonCode> {
        if request.username.is_some_and(|username| username != request.client_id) {
            return Err(ReasonCode::ClientIdentifierNotValid);
        }

        let device = match request.peer_certificates.first() {
            Some(certificate) => {
                let fingerprint = Some(fingerprint(certificate));
                // Built inside the context: the query reaches for the database as soon as it's made...
                self.find(async { Device::first_where(Device::certificate_fingerprint.eq(fingerprint)).await })
                    .await?
            }
            None => {
                let token = request
                    .password
                    .and_then(|password| std::str::from_utf8(password).ok())
                    .ok_or(ReasonCode::BadUserNameOrPassword)?;
                if request.username.is_none() {
                    return Err(ReasonCode::BadUserNameOrPassword);
                }
                // Another device's token gets the same answer as a wrong one, so it tells nothing...
                self.find(Device::find_by_token(token)).await?.filter(|device| {
                    device.certificate_fingerprint.is_none() && device.id.to_string() == request.client_id
                })
            }
        };

        match device {
            Some(device) if device.id.to_string() == request.client_id => Ok(()),
            Some(_) => Err(ReasonCode::ClientIdentifierNotValid),
            None => Err(ReasonCode::BadUserNameOrPassword),
        }
    }

    fn can_publish(&self, client: &ClientInfo, topic: &str) -> bool {
        topic == values_topic(&client.id)
            || topic == firmware_requests_topic(&client.id)
            || topic == firmware_status_topic(&client.id)
    }

    fn can_subscribe(&self, client: &ClientInfo, filter: &str) -> bool {
        filter == commands_topic(&client.id)
            || filter == firmware_topic(&client.id)
            || filter == firmware_chunks_topic(&client.id)
    }

    async fn published(&self, client: &ClientInfo, publish: &Publish) -> Result<(), ReasonCode> {
        let device_id = device_id(client).ok_or(ReasonCode::NotAuthorized)?;
        if publish.topic != values_topic(device_id) {
            return self.firmware(client, device_id, publish).await;
        }
        let values: Map<String, Value> =
            serde_json::from_slice(&publish.payload).map_err(|_| ReasonCode::PayloadFormatInvalid)?;

        let key = format!("mqtt-values:{device_id}");
        let allowed = self
            .context
            .clone()
            .scope(rate_limit::attempt(&key, Limit::per_minute(VALUES_PER_MINUTE)))
            .await;
        match allowed {
            Ok(Ok(_)) => {}
            Ok(Err(_)) => return Err(ReasonCode::QuotaExceeded),
            Err(error) => {
                error!(device = %client.id, %error, "failed to check a device's publish rate");
                return Err(ReasonCode::ServerUnavailable);
            }
        }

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
            Err(error) if error.status() == StatusCode::NOT_FOUND => Err(ReasonCode::NotAuthorized),
            // The broker leaves the message unacknowledged, so the device sends it again...
            Err(error) => {
                error!(device = %client.id, %error, "failed to record values a device published over MQTT");
                Err(ReasonCode::ServerUnavailable)
            }
        }
    }

    /// Sends what waits for the device on the topics it subscribed to: its pending commands, or the
    /// firmware update it hasn't finished.
    async fn subscribed(&self, client: &ClientInfo, filter: &str) -> Vec<Publish> {
        let Some(device_id) = device_id(client) else {
            return Vec::new();
        };

        let pending = self
            .context
            .clone()
            .scope(async {
                let device = Device::find_or_fail(device_id).await?;
                if filter == firmware_chunks_topic(device_id) {
                    return Ok(Vec::new());
                }
                if filter == firmware_topic(device_id) {
                    return Ok(firmware::pending_announcement(&device).await?.into_iter().collect());
                }
                let values = pending_commands(&device).await?;
                Ok::<_, laravel::Error>(match values.is_empty() {
                    true => Vec::new(),
                    false => vec![command(device_id, values)],
                })
            })
            .await;
        pending.unwrap_or_else(|error| {
            error!(device = %client.id, %error, "failed to load what waits for an MQTT device");
            Vec::new()
        })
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

impl Gateway {
    /// Answers a device's request for a firmware chunk, or records its firmware status.
    async fn firmware(&self, client: &ClientInfo, device_id: Uuid, publish: &Publish) -> Result<(), ReasonCode> {
        let handled = self
            .context
            .clone()
            .scope(async {
                let device = Device::find_or_fail(device_id).await?;
                if publish.topic != firmware_requests_topic(device_id) {
                    return firmware::record_status(device, &publish.payload).await;
                }
                if let Some(chunk) = firmware::chunk(&device, &publish.payload).await? {
                    laravel::resolve::<Server>().await?.publish(chunk);
                }
                Ok(())
            })
            .await;

        handled.map_err(|error| {
            warn!(device = %client.id, %error, "failed to handle a device's firmware message");
            match error.is::<serde_json::Error>() {
                true => ReasonCode::PayloadFormatInvalid,
                false => ReasonCode::ImplementationSpecificError,
            }
        })
    }
}

fn device_id(client: &ClientInfo) -> Option<Uuid> {
    client.id.parse().ok()
}
