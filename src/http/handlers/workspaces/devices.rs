use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::config::mqtt::Mqtt;
use crate::live;
use crate::models::{Device, DevicePolicy, User, Variable, Workspace, WorkspacePolicy};
use crate::mqtt::{Endpoint, Server};

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewDevice {
    #[validate(required, max_length(255))]
    name: String,
}

#[laravel::input]
#[validate(authorize(DevicePolicy::update, route("device")))]
pub struct DeviceChanges {
    #[validate(required, max_length(255))]
    name: String,
}

pub async fn index(Authenticated(user): Authenticated<User>, workspace: Workspace) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    let devices = workspace.devices().order_by(Device::name.asc()).get().await?;
    let can_manage = user.can(WorkspacePolicy::manage, &workspace).await?;

    Ok(inertia::render(
        "devices/Index",
        props! { workspace, devices, "canManage" => can_manage },
    ))
}

pub async fn create(Authenticated(user): Authenticated<User>, workspace: Workspace) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::manage, &workspace).await?;

    Ok(inertia::render("devices/Create", props! { workspace }))
}

pub async fn store(workspace: Workspace, mqtt: Section<Mqtt>, Valid(input): Valid<NewDevice>) -> laravel::Result<Page> {
    let token = Device::generate_token();
    let device = create!(workspace.devices() {
        name: &input.name,
        token_hash: Device::hash_token(&token),
    })
    .await?;

    page(device, true, Some(token), &mqtt).await
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    mqtt: Section<Mqtt>,
    device: Device,
) -> laravel::Result<Page> {
    user.authorize(DevicePolicy::view, &device).await?;

    let can_manage = user.can(DevicePolicy::update, &device).await?;
    page(device, can_manage, None, &mqtt).await
}

/// The device page. A device's token is shown only right after it was created or replaced, and
/// rendered directly instead of flashed, so the plaintext token never touches the session store.
pub async fn page(device: Device, can_manage: bool, token: Option<String>, mqtt: &Mqtt) -> laravel::Result<Page> {
    let workspace = Workspace::find_or_fail(device.workspace_id).await?;
    let variables = device.variables().order_by(Variable::key.asc()).get().await?;

    let page = inertia::render(
        "devices/Show",
        props! { device, workspace, variables, "canManage" => can_manage, "mqtt" => Endpoint::from(mqtt) },
    );

    Ok(match token {
        Some(token) => page.with("token", token),
        None => page,
    })
}

pub async fn update(mut device: Device, Valid(input): Valid<DeviceChanges>) -> laravel::Result<Redirect> {
    update!(device { name: input.name }).await?;
    live::device_changed(&device).await;

    Ok(redirect!(show, &device))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    mqtt: Inject<Server>,
    device: Device,
) -> laravel::Result<Redirect> {
    user.authorize(DevicePolicy::delete, &device).await?;

    let (device_id, workspace_id) = (device.id, device.workspace_id);
    device.delete().await?;
    mqtt.disconnect(device_id);

    Ok(redirect!(index, workspace_id))
}
