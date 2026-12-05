//! Pages that show devices refresh as soon as a device's values change. The web server records
//! every value, over HTTP and over MQTT, so it tells the pages it streams to itself.

use laravel::container::singleton;
use laravel::str::Uuid;
use tokio::sync::broadcast;
use tracing::warn;

use crate::models::Device;

/// Changes a page may miss before it refreshes everything instead.
const BACKLOG: usize = 1024;

/// A device whose values or desired values changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub workspace_id: u64,
    pub device_id: Uuid,
}

pub struct Changes(broadcast::Sender<Change>);

#[singleton]
async fn changes() -> laravel::Result<Changes> {
    Ok(Changes(broadcast::channel(BACKLOG).0))
}

impl Changes {
    pub fn subscribe(&self) -> broadcast::Receiver<Change> {
        self.0.subscribe()
    }
}

/// Tells the open pages of the device's workspace that the device changed.
pub async fn device_changed(device: &Device) {
    match laravel::resolve::<Changes>().await {
        // Sending fails only when no page listens...
        Ok(changes) => drop(changes.0.send(Change {
            workspace_id: device.workspace_id,
            device_id: device.id,
        })),
        Err(error) => warn!(%error, "could not announce a device change to open pages"),
    }
}
