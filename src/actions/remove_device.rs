use crate::audit::{self, Actor};
use crate::models::{Action, Device};
use crate::mqtt::Server;

/// Removes a device with everything it reported, and closes its connection.
pub async fn remove_device(actor: impl Into<Actor<'_>>, device: Device) -> laravel::Result<()> {
    let (device_id, workspace_id, name) = (device.id, device.workspace_id, device.name.clone());
    device.delete().await?;
    laravel::resolve::<Server>().await?.disconnect(device_id);

    audit::record(actor, workspace_id, Action::DeviceRemoved, &name, "").await
}
