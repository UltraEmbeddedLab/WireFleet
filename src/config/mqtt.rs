use std::path::PathBuf;

use laravel::config::Section;

/// The MQTT broker the web server runs for devices.
#[derive(Debug, Clone, Section)]
pub struct Mqtt {
    /// Where the broker accepts plain MQTT. Keep it on `127.0.0.1` in production and let devices
    /// use the TLS listener.
    #[env("MQTT_SERVER_HOST", default = "127.0.0.1")]
    pub server_host: String,
    #[env("MQTT_SERVER_PORT", default = 1883)]
    pub server_port: u16,

    /// How many connections one IP address may have open. Raise it when more devices than this
    /// share one public address, such as a fleet behind a NAT router.
    #[env("MQTT_MAX_CONNECTIONS_PER_IP", default = 100)]
    pub max_connections_per_ip: usize,

    /// Where the broker accepts MQTT over TLS, once a certificate and its key are set.
    #[env("MQTT_SERVER_TLS_HOST", default = "0.0.0.0")]
    pub server_tls_host: String,
    #[env("MQTT_SERVER_TLS_PORT", default = 8883)]
    pub server_tls_port: u16,
    /// The PEM file with the broker's certificate followed by any intermediate certificates.
    /// Relative paths start at the application's base path.
    #[env("MQTT_SERVER_TLS_CERT")]
    pub server_tls_certificate: Option<PathBuf>,
    #[env("MQTT_SERVER_TLS_KEY")]
    pub server_tls_key: Option<PathBuf>,

    /// The authority that issues device certificates, created with `mqtt:device-ca`. Devices with a
    /// certificate present it over TLS instead of a token. Relative paths start at the
    /// application's base path.
    #[env("MQTT_DEVICE_CA_CERT")]
    pub device_ca_certificate: Option<PathBuf>,
    #[env("MQTT_DEVICE_CA_KEY")]
    pub device_ca_key: Option<PathBuf>,
}
