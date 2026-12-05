use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::firmware;
use crate::http::handlers::workspaces::devices;
use crate::models::{Device, DevicePolicy, Firmware, User};

#[laravel::input]
#[validate(authorize(DevicePolicy::update, route("device")))]
pub struct FirmwareUpdate {
    #[validate(required)]
    firmware_id: u64,
}

/// Asks a device to update to a firmware of its workspace.
pub async fn update(device: Device, Valid(input): Valid<FirmwareUpdate>) -> laravel::Result<Redirect> {
    let firmware = Firmware::find(input.firmware_id)
        .await?
        .filter(|firmware| firmware.workspace_id == device.workspace_id);
    let Some(firmware) = firmware else {
        invalid!(firmware_id => "The selected firmware is invalid.");
    };

    let device_id = device.id;
    firmware::start(device, &firmware).await?;

    Ok(redirect!(devices::show, device_id))
}

/// Stops asking a device to update.
pub async fn destroy(Authenticated(user): Authenticated<User>, device: Device) -> laravel::Result<Redirect> {
    user.authorize(DevicePolicy::update, &device).await?;

    let device_id = device.id;
    firmware::cancel(device).await?;

    Ok(redirect!(devices::show, device_id))
}
