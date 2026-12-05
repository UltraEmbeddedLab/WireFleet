//! Devices talk to WireFleet over MQTT as well as HTTP, through the broker the web server runs.
//!
//! A device connects with its id as both client id and user name and its token as password. It
//! publishes JSON objects of variable keys and values to `devices/{id}/values`, as it would post
//! them to `/api/v1/values`, and subscribes to `devices/{id}/commands` for the desired values of its
//! read & write variables. Commands still pending arrive right after it subscribes.

mod certificates;
mod gateway;
mod server;

use std::fmt::Display;

use serde::Serialize;
use serde_json::{Map, Value};
use wirefleet_mqtt::packet::{Publish, QoS};

use crate::config::mqtt::Mqtt;

pub use certificates::{Authority, Certificates, Issued, fingerprint};
pub use gateway::Gateway;
pub use server::{Server, tick};

/// The ports devices reach the broker on, for the connection instructions on a device's page.
#[derive(Debug, Serialize)]
pub struct Endpoint {
    pub port: u16,
    pub tls_port: Option<u16>,
}

impl From<&Mqtt> for Endpoint {
    fn from(mqtt: &Mqtt) -> Self {
        Self {
            port: mqtt.server_port,
            tls_port: mqtt.server_tls_certificate.is_some().then_some(mqtt.server_tls_port),
        }
    }
}

pub fn values_topic(device_id: impl Display) -> String {
    format!("devices/{device_id}/values")
}

pub fn commands_topic(device_id: impl Display) -> String {
    format!("devices/{device_id}/commands")
}

/// Where a device hears about firmware updates. It subscribes to this topic and to its chunks topic
/// by name, since a wildcard would also bring back its own requests and status.
pub fn firmware_topic(device_id: impl Display) -> String {
    format!("devices/{device_id}/firmware")
}

pub fn firmware_chunks_topic(device_id: impl Display) -> String {
    format!("devices/{device_id}/firmware/chunks")
}

pub fn firmware_requests_topic(device_id: impl Display) -> String {
    format!("devices/{device_id}/firmware/requests")
}

pub fn firmware_status_topic(device_id: impl Display) -> String {
    format!("devices/{device_id}/firmware/status")
}

/// A command with desired values, delivered at least once.
fn command(device_id: impl Display, values: Map<String, Value>) -> Publish {
    Publish {
        qos: QoS::AtLeastOnce,
        ..Publish::new(commands_topic(device_id), Value::Object(values).to_string())
    }
}
