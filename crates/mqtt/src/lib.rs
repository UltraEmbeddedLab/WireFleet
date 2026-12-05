//! MQTT 3.1.1 and 5.0 for Tokio.
//!
//! - [`packet`] encodes and decodes every control packet of both protocol versions.
//! - [`topic`] validates topic names and filters and matches them against each other.

pub mod packet;
pub mod topic;
