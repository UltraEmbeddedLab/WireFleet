use std::path::PathBuf;

use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Mqtt {
    /// Where `mqtt:start` accepts plain MQTT. Keep it on `127.0.0.1` in production and let devices
    /// use the TLS listener.
    #[env("MQTT_SERVER_HOST", default = "0.0.0.0")]
    pub server_host: String,
    #[env("MQTT_SERVER_PORT", default = 1883)]
    pub server_port: u16,

    /// Where `mqtt:start` accepts MQTT over TLS, once a certificate and its key are set.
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

    /// Where the application's own processes reach the broker to send commands to devices.
    #[env("MQTT_HOST", default = "127.0.0.1")]
    pub host: String,
    #[env("MQTT_PORT", default = 1883)]
    pub port: u16,
}
