//! MQTT 3.1.1 and 5.0 for Tokio.
//!
//! - [`packet`] encodes and decodes every control packet of both protocol versions.
//! - [`topic`] validates topic names and filters and matches them against each other.
//! - [`broker`] accepts clients, keeps their sessions and routes their messages.
//! - [`client`] connects to a broker, publishes and subscribes.

pub mod broker;
pub mod client;
mod error;
pub mod packet;
pub mod topic;
mod transport;

pub use error::Error;
