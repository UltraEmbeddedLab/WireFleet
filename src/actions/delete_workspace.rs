use std::collections::BTreeMap;

use laravel::storage;

use crate::models::{Firmware, Workspace};
use crate::mqtt::Server;

/// Deletes a workspace with everything in it, closes its devices' MQTT sessions and removes the
/// firmware images no other workspace uploaded.
pub async fn delete_workspace(workspace: Workspace) -> laravel::Result<()> {
    let devices = workspace.devices().get().await?;
    let images: BTreeMap<String, String> = workspace
        .firmwares()
        .get()
        .await?
        .into_iter()
        .map(|firmware| (firmware.path(), firmware.sha256))
        .collect();

    workspace.delete().await?;

    let mqtt = laravel::resolve::<Server>().await?;
    for device in devices {
        mqtt.disconnect(device.id);
    }
    for (path, sha256) in images {
        if Firmware::query().filter(Firmware::sha256.eq(sha256)).count().await? == 0 {
            storage::delete(&path).await?;
        }
    }

    Ok(())
}
