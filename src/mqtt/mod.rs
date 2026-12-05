//! Devices talk to WireFleet over MQTT as well as HTTP.
//!
//! A device connects with its id as both client id and user name and its token as password. It
//! publishes JSON objects of variable keys and values to `devices/{id}/values`, as it would post
//! them to `/api/v1/values`, and subscribes to `devices/{id}/commands` for the desired values of its
//! read & write variables. Commands still pending arrive right after it subscribes.
//!
//! The application's own processes send commands through the broker with a service account whose
//! password derives from `APP_KEY`, so they share no other secret with `mqtt:start`.

mod commands;
mod gateway;

use std::fmt::Display;

use hmac::{Hmac, KeyInit, Mac};
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::Sha256;
use wirefleet_mqtt::packet::{Publish, QoS};

use crate::config::mqtt::Mqtt;

pub use commands::Commands;
pub use gateway::Gateway;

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

const SERVICE_USERNAME: &str = "wirefleet";
const SERVICE_CLIENT_PREFIX: &str = "wirefleet-";
const SERVICE_PASSWORD_PURPOSE: &str = "mqtt-service-account";

pub fn values_topic(device_id: impl Display) -> String {
    format!("devices/{device_id}/values")
}

pub fn commands_topic(device_id: impl Display) -> String {
    format!("devices/{device_id}/commands")
}

/// A command with desired values, delivered at least once.
fn command(device_id: impl Display, values: Map<String, Value>) -> Publish {
    Publish {
        qos: QoS::AtLeastOnce,
        ..Publish::new(commands_topic(device_id), Value::Object(values).to_string())
    }
}

fn service_password(app_key: &str) -> String {
    hex::encode(service_mac(app_key).finalize().into_bytes())
}

fn is_service_password(app_key: &str, password: &str) -> bool {
    hex::decode(password).is_ok_and(|password| service_mac(app_key).verify_slice(&password).is_ok())
}

fn service_mac(app_key: &str) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(app_key.as_bytes()).expect("HMAC accepts keys of any length");
    mac.update(SERVICE_PASSWORD_PURPOSE.as_bytes());
    mac
}
