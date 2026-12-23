use laravel::auth::Authenticated;
use laravel::http::StatusCode;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use serde::Serialize;
use serde_json::{Value, json};

use crate::actions::{add_device, change_device, remove_device};
use crate::http::handlers::workspaces::devices::{Filters, chosen_template, parse_tags};
use crate::models::{ApiKey, ApiPolicy, Device, Permission, ValueType, Variable, Workspace};

const DEVICES_PER_PAGE: u64 = 50;

#[laravel::input]
#[validate(authorize(ApiPolicy::add_devices))]
pub struct NewDevice {
    #[validate(required, max_length(255))]
    name: String,
    #[serde(default)]
    tags: Vec<String>,
    /// A template of the workspace whose variables the device gets.
    template_id: Option<u64>,
}

/// What a request leaves out stays as it is.
#[laravel::input]
#[validate(authorize(ApiPolicy::manage, route("device")))]
pub struct DeviceChanges {
    #[validate(required, max_length(255))]
    name: Sometimes<String>,
    tags: Sometimes<Vec<String>>,
}

#[derive(Serialize)]
pub struct DeviceResource {
    id: Uuid,
    name: String,
    tags: Vec<String>,
    online: bool,
    last_seen_at: Option<Timestamp>,
    firmware_version: Option<String>,
    template_id: Option<u64>,
    created_at: Timestamp,
}

impl From<Device> for DeviceResource {
    fn from(device: Device) -> Self {
        Self {
            online: device.is_online(laravel::now().timestamp()),
            id: device.id,
            name: device.name,
            tags: device.tags.to_vec(),
            last_seen_at: device.last_seen_at,
            firmware_version: device.firmware_version,
            template_id: device.template_id,
            created_at: device.created_at,
        }
    }
}

#[derive(Serialize)]
pub struct VariableResource {
    key: String,
    name: String,
    value_type: ValueType,
    permission: Permission,
    unit: Option<String>,
    value: Option<Value>,
    value_at: Option<Timestamp>,
    /// The value the device was asked to apply, until it reports that value back.
    desired_value: Option<Value>,
    desired_value_at: Option<Timestamp>,
}

impl From<Variable> for VariableResource {
    fn from(variable: Variable) -> Self {
        Self {
            key: variable.key,
            name: variable.name,
            value_type: variable.value_type,
            permission: variable.permission,
            unit: variable.unit,
            value: variable.last_value,
            value_at: variable.last_value_at,
            desired_value: variable.desired_value,
            desired_value_at: variable.desired_value_at,
        }
    }
}

/// A device with its variables.
#[derive(Serialize)]
pub struct DeviceDetails {
    #[serde(flatten)]
    device: DeviceResource,
    variables: Vec<VariableResource>,
}

impl DeviceDetails {
    async fn of(device: Device) -> laravel::Result<Self> {
        let variables = device.variables().order_by(Variable::key.asc()).get().await?;

        Ok(Self {
            device: device.into(),
            variables: variables.into_iter().map(VariableResource::from).collect(),
        })
    }
}

pub async fn index(
    Authenticated(key): Authenticated<ApiKey>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Paginator<DeviceResource>>> {
    let devices = filters
        .shown(key.workspace_id)
        .order_by(Device::name.asc())
        .order_by(Device::id.asc())
        .paginate(DEVICES_PER_PAGE)
        .await?
        .appends(&filters)
        .map(DeviceResource::from);

    Ok(Json(devices))
}

/// Adds a device. The answer holds its token, which can't be read again later.
pub async fn store(
    Authenticated(key): Authenticated<ApiKey>,
    Valid(input): Valid<NewDevice>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    let workspace = Workspace::find_or_fail(key.workspace_id).await?;
    let template = chosen_template(&workspace, input.template_id).await?;
    let tags = parse_tags(&input.tags.join(","))?;
    let (device, token) = add_device(&key, &workspace, &input.name, tags, template.as_ref()).await?;
    let device = DeviceDetails::of(device).await?;

    Ok((StatusCode::CREATED, Json(json!({ "device": device, "token": token }))))
}

pub async fn show(Authenticated(key): Authenticated<ApiKey>, device: Device) -> laravel::Result<Json<DeviceDetails>> {
    key.authorize(ApiPolicy::view, &device).await?;

    Ok(Json(DeviceDetails::of(device).await?))
}

pub async fn update(
    Authenticated(key): Authenticated<ApiKey>,
    mut device: Device,
    Valid(input): Valid<DeviceChanges>,
) -> laravel::Result<Json<DeviceDetails>> {
    let name = input.name.present().unwrap_or(&device.name).clone();
    let tags = match input.tags.present() {
        Some(tags) => parse_tags(&tags.join(","))?,
        None => device.tags.to_vec(),
    };
    change_device(&key, &mut device, name, tags).await?;

    Ok(Json(DeviceDetails::of(device).await?))
}

pub async fn destroy(Authenticated(key): Authenticated<ApiKey>, device: Device) -> laravel::Result<StatusCode> {
    key.authorize(ApiPolicy::manage, &device).await?;

    remove_device(&key, device).await?;

    Ok(StatusCode::NO_CONTENT)
}
