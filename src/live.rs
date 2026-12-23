//! Pages that show devices refresh as soon as a device's values change. The web server records
//! every value, over HTTP and over MQTT, so it tells the pages it streams to itself.

use laravel::container::singleton;
use laravel::str::Uuid;
use tokio::sync::broadcast;
use tracing::warn;

use crate::models::Device;

/// Changes a page may miss before it refreshes everything instead.
const BACKLOG: usize = 1024;

/// A device whose values, desired values or alarms changed, or something else in its workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub workspace_id: u64,
    pub device_id: Option<Uuid>,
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
    announce(device.workspace_id, device.id).await;
}

/// Tells the open pages of a workspace that something about one of its devices changed, such as an
/// alarm.
pub async fn announce(workspace_id: u64, device_id: Uuid) {
    send(Change {
        workspace_id,
        device_id: Some(device_id),
    })
    .await;
}

/// Tells every open page of a workspace to refresh, whichever devices it shows.
pub async fn workspace_changed(workspace_id: u64) {
    send(Change {
        workspace_id,
        device_id: None,
    })
    .await;
}

async fn send(change: Change) {
    match laravel::resolve::<Changes>().await {
        // Sending fails only when no page listens...
        Ok(changes) => drop(changes.0.send(change)),
        Err(error) => warn!(%error, "could not announce a change to open pages"),
    }
}
