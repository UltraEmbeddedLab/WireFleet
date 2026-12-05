use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;

use crate::config::mqtt::Mqtt;
use crate::models::{Device, DevicePolicy, User, Variable, Workspace, WorkspacePolicy};
use crate::mqtt::Endpoint;

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewDevice {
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

    // Rendered directly instead of flashed so the plaintext token never touches the session store...
    Ok(inertia::render(
        "devices/Show",
        props! {
            device,
            workspace,
            "variables" => Vec::<Variable>::new(),
            "canManage" => true,
            token,
            "mqtt" => Endpoint::from(&*mqtt),
        },
    ))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    mqtt: Section<Mqtt>,
    device: Device,
) -> laravel::Result<Page> {
    user.authorize(DevicePolicy::view, &device).await?;

    let workspace = Workspace::find_or_fail(device.workspace_id).await?;
    let variables = device.variables().order_by(Variable::key.asc()).get().await?;
    let can_manage = user.can(DevicePolicy::update, &device).await?;

    Ok(inertia::render(
        "devices/Show",
        props! { device, workspace, variables, "canManage" => can_manage, "mqtt" => Endpoint::from(&*mqtt) },
    ))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, device: Device) -> laravel::Result<Redirect> {
    user.authorize(DevicePolicy::delete, &device).await?;

    let workspace_id = device.workspace_id;
    device.delete().await?;

    Ok(redirect!(index, workspace_id))
}
