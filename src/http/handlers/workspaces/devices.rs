use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::audit::{self, or_none};
use crate::config::mqtt::Mqtt;
use crate::http::handlers::workspaces::alarms;
use crate::http::pagination;
use crate::live;
use crate::models::{Action, Device, DevicePolicy, Firmware, Template, User, Variable, Workspace, WorkspacePolicy};
use crate::mqtt::{Certificates, Endpoint, Server};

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
    tag: Option<String>,
    #[default]
    status: Status,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Query(filters): Query<Filters>,
) -> laravel::Result<Response> {
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    let mut found = Device::query().filter(Device::workspace_id.eq(workspace.id));
    if let Some(search) = filters.search.as_deref().map(str::trim) {
        found = match search.parse::<Uuid>() {
            Ok(id) => found.filter(Device::id.eq(id)),
            Err(_) => found.filter(Device::name.contains(search)),
        };
    }
    if let Some(tag) = &filters.tag {
        found = found.filter(Device::tags.json_contains(tag));
    }
    let online_since = Some(Device::online_since(laravel::now().timestamp()));
    let online = found.clone().filter(Device::last_seen_at.gt(online_since));
    let offline = found
        .clone()
        .filter(Device::last_seen_at.le(online_since) | Device::last_seen_at.is_null());
    let counts = json!({
        "all": found.clone().count().await?,
        "online": online.clone().count().await?,
        "offline": offline.clone().count().await?,
    });

    let shown = match filters.status {
        Status::All => found,
        Status::Online => online,
        Status::Offline => offline,
    };
    let devices = shown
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

    let tags = parse_tags(input.tags.as_deref())?;
    let token = Device::generate_token();
    let device = create!(workspace.devices() {
        name: &input.name,
        tags,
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
    let tags = parse_tags(input.tags.as_deref())?;
    let before = device.clone();
    update!(device { name: input.name, tags }).await?;
    live::device_changed(&device).await;

    let tags_of = |device: &Device| or_none((!device.tags.is_empty()).then(|| device.tags.join(", ")));
    let changes = audit::changes([
        ("Name", before.name.clone(), device.name.clone()),
        ("Tags", tags_of(&before), tags_of(&device)),
    ]);
    if !changes.is_empty() {
        audit::record(
            &user,
            device.workspace_id,
            Action::DeviceChanged,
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

fn parse_tags(input: Option<&str>) -> laravel::Result<Vec<String>> {
    match Device::parse_tags(input.unwrap_or_default()) {
        Ok(tags) => Ok(tags),
        Err(problem) => invalid!(tags => problem),
    }
}
