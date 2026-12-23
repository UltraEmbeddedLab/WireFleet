use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::http::handlers::workspaces::devices;
use crate::models::{Action, Device, DevicePolicy, Firmware, User};
use crate::{audit, firmware};

#[laravel::input]
#[validate(authorize(DevicePolicy::update, route("device")))]
pub struct FirmwareUpdate {
    #[validate(required)]
    firmware_id: u64,
}

/// Asks a device to update to a firmware of its workspace.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    device: Device,
    Valid(input): Valid<FirmwareUpdate>,
) -> laravel::Result<Redirect> {
    let firmware = Firmware::find(input.firmware_id)
        .await?
        .filter(|firmware| firmware.workspace_id == device.workspace_id);
    let Some(firmware) = firmware else {
        invalid!(firmware_id => "The selected firmware is invalid.");
    };

    let (device_id, name) = (device.id, device.name.clone());
    firmware::start(device, &firmware).await?;
    let details = format!("Firmware {}", firmware.version);
    audit::record(&user, firmware.workspace_id, Action::UpdateRequested, &name, &details).await?;

    Ok(redirect!(devices::show, device_id))
}

/// Stops asking a device to update.
pub async fn destroy(Authenticated(user): Authenticated<User>, device: Device) -> laravel::Result<Redirect> {
    user.authorize(DevicePolicy::update, &device).await?;

    let (device_id, workspace_id, name) = (device.id, device.workspace_id, device.name.clone());
    firmware::cancel(device).await?;
    audit::record(&user, workspace_id, Action::UpdateCanceled, &name, "").await?;

    Ok(redirect!(devices::show, device_id))
}
