use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::db::Builder;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::actions::{add_device, change_device, remove_device};
use crate::config::mqtt::Mqtt;
use crate::http::handlers::workspaces::alarms;
use crate::http::pagination;
use crate::models::{Device, DevicePolicy, Firmware, Template, User, Variable, Workspace, WorkspacePolicy};
use crate::mqtt::{Certificates, Endpoint};

const DEVICES_PER_PAGE: u64 = 50;

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewDevice {
    #[validate(required, max_length(255))]
    name: String,
    /// Tags separated by commas.
    #[validate(max_length(1024))]
    tags: Option<String>,
    /// A template of the workspace whose variables the device gets.
    template_id: Option<u64>,
}

#[laravel::input]
#[validate(authorize(DevicePolicy::update, route("device")))]
pub struct DeviceChanges {
    #[validate(required, max_length(255))]
    name: String,
    /// Tags separated by commas; without any, the device loses the ones it had.
    #[validate(max_length(1024))]
    tags: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    All,
    Online,
    Offline,
}

#[laravel::query]
#[derive(Serialize)]
pub struct Filters {
    /// Part of a device's name, or its ID.
    search: Option<String>,
    #[transform(lowercase)]
    tag: Option<String>,
    #[default]
    status: Status,
}

impl Filters {
    /// A workspace's devices that match the search and the tag, whatever their status.
    fn found(&self, workspace_id: u64) -> Builder<Device> {
        let mut found = Device::query().filter(Device::workspace_id.eq(workspace_id));
        if let Some(search) = self.search.as_deref().map(str::trim) {
            found = match search.parse::<Uuid>() {
                // Boards may be named by a serial number that looks like an ID...
                Ok(id) => found.filter(Device::id.eq(id) | Device::name.contains(search)),
                Err(_) => found.filter(Device::name.contains(search)),
            };
        }
        match &self.tag {
            Some(tag) => found.filter(Device::tags.json_contains(tag)),
            None => found,
        }
    }

    /// A workspace's devices that match every filter.
    pub fn shown(&self, workspace_id: u64) -> Builder<Device> {
        self.status.among(self.found(workspace_id))
    }
}

impl Status {
    fn among(self, devices: Builder<Device>) -> Builder<Device> {
        let online_since = Some(Device::online_since(laravel::now().timestamp()));
        match self {
            Status::All => devices,
            Status::Online => devices.filter(Device::last_seen_at.gt(online_since)),
            Status::Offline => devices.filter(Device::last_seen_at.le(online_since) | Device::last_seen_at.is_null()),
        }
    }
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Query(filters): Query<Filters>,
) -> laravel::Result<Response> {
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    let found = filters.found(workspace.id);
    let counts = json!({
        "all": found.clone().count().await?,
        "online": Status::Online.among(found.clone()).count().await?,
        "offline": Status::Offline.among(found).count().await?,
    });
    let devices = filters
        .shown(workspace.id)
        .order_by(Device::name.asc())
        .order_by(Device::id.asc())
        .paginate(DEVICES_PER_PAGE)
        .await?
        .appends(&filters);
    if let Some(redirect) = pagination::back_to_last(&devices) {
        return Ok(redirect.into_response());
    }
    let tags = workspace.device_tags().await?;
    let can_manage = user.can(WorkspacePolicy::manage, &workspace).await?;

    Ok(inertia::render(
        "devices/Index",
        props! { workspace, devices, counts, tags, filters, "canManage" => can_manage },
    )
    .into_response())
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
    let template = chosen_template(&workspace, input.template_id).await?;
    let tags = parse_tags(input.tags.as_deref().unwrap_or_default())?;
    let (device, token) = add_device(&user, &workspace, &input.name, tags, template.as_ref()).await?;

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
    let tags = parse_tags(input.tags.as_deref().unwrap_or_default())?;
    change_device(&user, &mut device, input.name, tags).await?;

    Ok(redirect!(show, &device))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, device: Device) -> laravel::Result<Redirect> {
    user.authorize(DevicePolicy::delete, &device).await?;

    let workspace_id = device.workspace_id;
    remove_device(&user, device).await?;

    Ok(redirect!(index, workspace_id))
}

/// The tags of a form or a program, separated by commas.
pub fn parse_tags(input: &str) -> laravel::Result<Vec<String>> {
    match Device::parse_tags(input) {
        Ok(tags) => Ok(tags),
        Err(problem) => invalid!(tags => problem),
    }
}

/// The template picked for a new device, which must be one of the workspace's.
pub async fn chosen_template(workspace: &Workspace, template_id: Option<u64>) -> laravel::Result<Option<Template>> {
    let Some(template_id) = template_id else {
        return Ok(None);
    };
    let template = Template::find(template_id).await?;

    match template.filter(|template| template.workspace_id == workspace.id) {
        Some(template) => Ok(Some(template)),
        None => invalid!(template_id => "The selected template is invalid."),
    }
}
