use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::InvalidInput;

use crate::models::{Condition, Device, DevicePolicy, Trigger, User, Variable, Workspace, WorkspacePolicy};

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewTrigger {
    condition: Condition,
    #[validate(required_unless(condition, "offline"))]
    variable_id: Option<u64>,
    #[validate(required_unless(condition, "offline"), max_length(1024))]
    threshold: Option<String>,
    #[validate(required_if(condition, "offline"))]
    device_id: Option<Uuid>,
    #[validate(required_if(condition, "offline"), min_value(1), max_value(1440))]
    offline_minutes: Option<i32>,
    #[validate(required_without(webhook_url), email, max_length(255))]
    email: Option<String>,
    #[validate(url, max_length(2048))]
    webhook_url: Option<String>,
}

pub async fn index(Authenticated(user): Authenticated<User>, workspace: Workspace) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    let devices = workspace.devices().order_by(Device::name.asc()).get().await?;
    let device_ids: Vec<Uuid> = devices.iter().map(|device| device.id).collect();
    let triggers = Trigger::query()
        .filter(Trigger::device_id.is_in(device_ids))
        .order_by(Trigger::id.asc())
        .get()
        .await?;
    let variables = workspace.variables().await?;
    let can_manage = user.can(WorkspacePolicy::manage, &workspace).await?;

    Ok(inertia::render(
        "triggers/Index",
        props! { workspace, triggers, devices, variables, "canManage" => can_manage },
    ))
}

pub async fn store(workspace: Workspace, Valid(input): Valid<NewTrigger>) -> laravel::Result<Redirect> {
    let mut errors = InvalidInput::new();

    let (device_id, variable_id, threshold) = match input.condition {
        Condition::Offline => {
            let device = Device::find(input.device_id.unwrap_or_default())
                .await?
                .filter(|device| device.workspace_id == workspace.id);
            let Some(device) = device else {
                errors.add("device_id", "The selected device is invalid.");
                return Err(errors.into());
            };
            (device.id, None, None)
        }
        condition => {
            let variable = Variable::find(input.variable_id.unwrap_or_default()).await?;
            let device = match &variable {
                Some(variable) => Device::find(variable.device_id).await?,
                None => None,
            };
            let (Some(variable), Some(device)) =
                (variable, device.filter(|device| device.workspace_id == workspace.id))
            else {
                errors.add("variable_id", "The selected variable is invalid.");
                return Err(errors.into());
            };

            if !condition.supports(variable.value_type) {
                errors.add("condition", "This condition needs a number variable.");
                return Err(errors.into());
            }
            let threshold = input
                .threshold
                .as_deref()
                .and_then(|value| variable.value_type.parse(value));
            if threshold.is_none() {
                errors.add("threshold", format!("Enter a {} value.", variable.value_type.label()));
                return Err(errors.into());
            }
            (device.id, Some(variable.id), threshold)
        }
    };

    create!(Trigger {
        device_id,
        variable_id,
        condition: input.condition,
        threshold,
        offline_minutes: input.offline_minutes.filter(|_| input.condition == Condition::Offline),
        email: input.email,
        webhook_url: input.webhook_url,
        firing: false,
    })
    .await?;

    Ok(redirect!(index, workspace.id))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, trigger: Trigger) -> laravel::Result<Redirect> {
    let device = Device::find_or_fail(trigger.device_id).await?;
    user.authorize(DevicePolicy::update, &device).await?;

    trigger.delete().await?;

    Ok(redirect!(index, device.workspace_id))
}
