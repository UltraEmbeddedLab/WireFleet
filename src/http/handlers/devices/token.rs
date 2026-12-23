use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::Page;
use laravel::model::update;
use laravel::prelude::*;

use crate::audit;
use crate::config::mqtt::Mqtt;
use crate::http::handlers::workspaces::devices;
use crate::models::{Action, Device, DevicePolicy, User};
use crate::mqtt::Server;

/// Replaces a device's token, such as one that leaked. The old token stops working at once, also
/// for a connection the device already has open.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    server: Inject<Server>,
    mqtt: Section<Mqtt>,
    mut device: Device,
) -> laravel::Result<Page> {
    user.authorize(DevicePolicy::update, &device).await?;

    let token = Device::generate_token();
    update!(device {
        token_hash: Device::hash_token(&token)
    })
    .await?;
    server.disconnect(device.id);
    audit::record(&user, device.workspace_id, Action::TokenReplaced, &device.name, "").await?;

    devices::page(device, true, Some(token), &mqtt).await
}
