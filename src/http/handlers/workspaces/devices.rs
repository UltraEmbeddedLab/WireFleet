use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::config::mqtt::Mqtt;
use crate::http::handlers::workspaces::alarms;
use crate::models::{Action, Device, DevicePolicy, Firmware, Template, User, Variable, Workspace, WorkspacePolicy};
use crate::mqtt::{Certificates, Endpoint, Server};
use crate::{audit, live};

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewDevice {
    #[validate(required, max_length(255))]
    name: String,
    /// A template of the workspace whose variables the device gets.
    template_id: Option<u64>,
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

    let templates = workspace.templates().order_by(Template::name.asc()).get().await?;

    Ok(inertia::render("devices/Create", props! { workspace, templates }))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    mqtt: Section<Mqtt>,
    Valid(input): Valid<NewDevice>,
) -> laravel::Result<Page> {
    let template = match input.template_id {
        Some(template_id) => {
            let template = Template::find(template_id)
                .await?
                .filter(|template| template.workspace_id == workspace.id);
            if template.is_none() {
                invalid!(template_id => "The selected template is invalid.");
            }
            template
        }
        None => None,
    };

    let token = Device::generate_token();
    let device = create!(workspace.devices() {
        name: &input.name,
        token_hash: Device::hash_token(&token),
        template_id: template.as_ref().map(|template| template.id),
    })
    .await?;
    let details = template
        .as_ref()
        .map(|template| format!("From the template {}", template.name));
    if let Some(template) = template {
        for variable in template.variables().get().await? {
            variable.add_to(&device).await?;
        }
    }
    let details = details.unwrap_or_default();
    audit::record(&user, workspace.id, Action::DeviceAdded, &device.name, &details).await?;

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
    let template = match device.template_id {
        Some(template_id) => Template::find(template_id).await?,
        None => None,
    };
    let alarms = alarms::latest_of(&device).await?;
    let firmwares = workspace
        .firmwares()
        .order_by(Firmware::created_at.desc())
        .get()
        .await?;

    let page = inertia::render(
        "devices/Show",
        props! {
            device,
            workspace,
            variables,
            template,
            firmwares,
            alarms,
            "canManage" => can_manage,
            "certificatesEnabled" => laravel::resolve::<Certificates>().await?.authority().is_some(),
            "mqtt" => Endpoint::from(mqtt),
        },
    );

    Ok(match token {
        Some(token) => page.with("token", token),
        None => page,
    })
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut device: Device,
    Valid(input): Valid<DeviceChanges>,
) -> laravel::Result<Redirect> {
    let old_name = device.name.clone();
    update!(device { name: input.name }).await?;
    live::device_changed(&device).await;

    let changes = audit::changes([("Name", old_name, device.name.clone())]);
    if !changes.is_empty() {
        audit::record(
            &user,
            device.workspace_id,
            Action::DeviceRenamed,
            &device.name,
            &changes,
        )
        .await?;
    }

    Ok(redirect!(show, &device))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    mqtt: Inject<Server>,
    device: Device,
) -> laravel::Result<Redirect> {
    user.authorize(DevicePolicy::delete, &device).await?;

    let (device_id, workspace_id, name) = (device.id, device.workspace_id, device.name.clone());
    device.delete().await?;
    mqtt.disconnect(device_id);
    audit::record(&user, workspace_id, Action::DeviceRemoved, &name, "").await?;

    Ok(redirect!(index, workspace_id))
}
