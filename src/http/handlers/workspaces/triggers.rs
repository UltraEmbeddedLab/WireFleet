use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::{InvalidInput, ValidatesRequest};
use serde_json::Value;

use crate::models::{Condition, Device, Trigger, User, Workspace, WorkspacePolicy};

/// A new trigger, or the changes to one. On a change, a blank webhook URL keeps the current
/// webhook, and `remove_webhook` drops it.
#[laravel::input]
pub struct TriggerInput {
    condition: Condition,
    #[validate(required_unless(condition, "offline"))]
    variable_id: Option<u64>,
    #[validate(required_unless(condition, "offline"), max_length(1024))]
    threshold: Option<String>,
    #[validate(required_if(condition, "offline"))]
    device_id: Option<Uuid>,
    #[validate(required_if(condition, "offline"), min_value(1), max_value(1440))]
    offline_minutes: Option<i32>,
    #[validate(email, max_length(255))]
    email: Option<String>,
    #[validate(url, max_length(2048))]
    webhook_url: Option<String>,
    remove_webhook: Option<bool>,
    alert_on_clear: Option<bool>,
}

impl ValidatesRequest for TriggerInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        manages_trigger(request).await
    }
}

/// Whether the user manages the workspace a trigger belongs to: the workspace in the URL for a
/// new trigger, or the trigger's own. Checked before the input, so others learn nothing from it.
pub async fn manages_trigger(request: &Request) -> laravel::Result<bool> {
    let Some(user) = request.user::<User>().await? else {
        return Ok(false);
    };
    let workspace = match request.route("workspace") {
        Some(_) => request.model::<Workspace>("workspace").await?,
        None => workspace_of(&request.model::<Trigger>("trigger").await?).await?,
    };
    user.authorize(WorkspacePolicy::manage, &workspace).await?;

    Ok(true)
}

/// What a trigger watches.
struct Watched {
    device_id: Uuid,
    variable_id: Option<u64>,
    threshold: Option<Value>,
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
    // Managers set up the receivers, so only they see the secrets that sign webhooks...
    let secrets: HashMap<u64, String> = triggers
        .iter()
        .filter(|_| can_manage)
        .filter_map(|trigger| Some((trigger.id, trigger.webhook_secret.as_deref()?.to_owned())))
        .collect();

    Ok(inertia::render(
        "triggers/Index",
        props! { workspace, triggers, devices, variables, secrets, "canManage" => can_manage },
    ))
}

pub async fn store(workspace: Workspace, Valid(input): Valid<TriggerInput>) -> laravel::Result<Redirect> {
    let watched = watched(&workspace, &input).await?;
    let webhook_url = input.webhook_url.filter(|url| !url.is_empty());
    alerts_somewhere(input.email.as_deref(), webhook_url.as_deref())?;
    member_email(&workspace, input.email.as_deref()).await?;

    create!(Trigger {
        device_id: watched.device_id,
        variable_id: watched.variable_id,
        condition: input.condition,
        threshold: watched.threshold,
        offline_minutes: input.offline_minutes.filter(|_| input.condition == Condition::Offline),
        email: input.email,
        webhook_secret: webhook_url.as_ref().map(|_| Trigger::generate_webhook_secret()),
        webhook_url,
        enabled: true,
        alert_on_clear: input.alert_on_clear.unwrap_or(false),
        firing: false,
    })
    .await?;

    Ok(redirect!(index, workspace.id))
}

pub async fn update(mut trigger: Trigger, Valid(input): Valid<TriggerInput>) -> laravel::Result<Redirect> {
    let workspace = workspace_of(&trigger).await?;
    let watched = watched(&workspace, &input).await?;
    let (webhook_url, webhook_secret) = match input.webhook_url.filter(|url| !url.is_empty()) {
        Some(url) => (Some(url), Some(Trigger::generate_webhook_secret())),
        None if input.remove_webhook == Some(true) => (None, None),
        None => (trigger.webhook_url.clone(), trigger.webhook_secret.as_deref().cloned()),
    };
    alerts_somewhere(input.email.as_deref(), webhook_url.as_deref())?;
    member_email(&workspace, input.email.as_deref()).await?;

    // The condition may hold already; the next report or check tells, and alerts if it does...
    update!(trigger {
        device_id: watched.device_id,
        variable_id: watched.variable_id,
        condition: input.condition,
        threshold: watched.threshold,
        offline_minutes: input.offline_minutes.filter(|_| input.condition == Condition::Offline),
        email: input.email,
        webhook_url,
        webhook_secret,
        alert_on_clear: input.alert_on_clear.unwrap_or(false),
        firing: false,
    })
    .await?;

    Ok(redirect!(index, workspace.id))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, trigger: Trigger) -> laravel::Result<Redirect> {
    let workspace = workspace_of(&trigger).await?;
    user.authorize(WorkspacePolicy::manage, &workspace).await?;

    trigger.delete().await?;

    Ok(redirect!(index, workspace.id))
}

pub async fn workspace_of(trigger: &Trigger) -> laravel::Result<Workspace> {
    let device = Device::find_or_fail(trigger.device_id).await?;
    Workspace::find_or_fail(device.workspace_id).await
}

/// The device of the workspace an offline trigger watches, or the variable a value trigger
/// watches, with the threshold read as the variable's type.
async fn watched(workspace: &Workspace, input: &TriggerInput) -> laravel::Result<Watched> {
    let mut errors = InvalidInput::new();

    if input.condition == Condition::Offline {
        let device = Device::find(input.device_id.unwrap_or_default())
            .await?
            .filter(|device| device.workspace_id == workspace.id);
        let Some(device) = device else {
            errors.add("device_id", "The selected device is invalid.");
            return Err(errors.into());
        };
        return Ok(Watched {
            device_id: device.id,
            variable_id: None,
            threshold: None,
        });
    }

    let Some((variable, device)) = workspace.variable(input.variable_id.unwrap_or_default()).await? else {
        errors.add("variable_id", "The selected variable is invalid.");
        return Err(errors.into());
    };
    if !input.condition.supports(variable.value_type) {
        errors.add("condition", "This condition needs a number variable.");
        return Err(errors.into());
    }
    let Some(threshold) = input
        .threshold
        .as_deref()
        .and_then(|value| variable.value_type.parse(value))
    else {
        errors.add("threshold", format!("Enter a {} value.", variable.value_type.label()));
        return Err(errors.into());
    };

    Ok(Watched {
        device_id: device.id,
        variable_id: Some(variable.id),
        threshold: Some(threshold),
    })
}

/// Alerts go only to the workspace's own members, so nobody can make WireFleet mail strangers.
async fn member_email(workspace: &Workspace, email: Option<&str>) -> laravel::Result<()> {
    let Some(email) = email.filter(|email| !email.is_empty()) else {
        return Ok(());
    };
    let members = workspace.members().query().get().await?;
    if members.iter().any(|member| member.email.eq_ignore_ascii_case(email)) {
        return Ok(());
    }
    let mut errors = InvalidInput::new();
    errors.add("email", "Enter the email address of a member of this workspace.");
    Err(errors.into())
}

fn alerts_somewhere(email: Option<&str>, webhook_url: Option<&str>) -> laravel::Result<()> {
    if email.is_some_and(|email| !email.is_empty()) || webhook_url.is_some() {
        return Ok(());
    }
    let mut errors = InvalidInput::new();
    errors.add("email", "Enter an email address or a webhook URL.");
    Err(errors.into())
}
