use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::{InvalidInput, ValidatesRequest};
use serde_json::Value;

use crate::audit::{self, or_none};
use crate::models::{Action, Condition, Device, Severity, Trigger, User, Workspace, WorkspacePolicy};
use crate::{alarms, live, triggers};

/// A new trigger, or the changes to one. On a change, a blank webhook URL keeps the current
/// webhook, and `remove_webhook` drops it.
#[laravel::input]
pub struct TriggerInput {
    condition: Condition,
    severity: Option<Severity>,
    #[validate(required_unless(condition, "offline"))]
    variable_id: Option<u64>,
    #[validate(required_unless(condition, "offline"), max_length(1024))]
    threshold: Option<String>,
    /// From where a value above or below the threshold is back to normal.
    #[validate(max_length(1024))]
    clear_threshold: Option<String>,
    #[validate(min_value(1), max_value(1440))]
    hold_minutes: Option<i32>,
    #[validate(required_if(condition, "offline"))]
    device_id: Option<Uuid>,
    /// Devices that stay connected over MQTT without publishing are marked as seen every minute, so
    /// they'd seem offline in between with less than two.
    #[validate(required_if(condition, "offline"), min_value(2), max_value(1440))]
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
    clear_threshold: Option<Value>,
    hold_minutes: Option<i32>,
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

pub async fn store(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Valid(input): Valid<TriggerInput>,
) -> laravel::Result<Redirect> {
    let watched = watched(&workspace, &input).await?;
    let webhook_url = input.webhook_url.filter(|url| !url.is_empty());
    member_email(&workspace, input.email.as_deref()).await?;

    let trigger = create!(Trigger {
        device_id: watched.device_id,
        variable_id: watched.variable_id,
        condition: input.condition,
        severity: input.severity.unwrap_or_default(),
        threshold: watched.threshold,
        clear_threshold: watched.clear_threshold,
        hold_minutes: watched.hold_minutes,
        offline_minutes: input.offline_minutes.filter(|_| input.condition == Condition::Offline),
        email: input.email,
        webhook_secret: webhook_url.as_ref().map(|_| Trigger::generate_webhook_secret()),
        webhook_url,
        enabled: true,
        alert_on_clear: input.alert_on_clear.unwrap_or(false),
        firing: false,
    })
    .await?;
    let subject = triggers::summary(&trigger).await?;
    audit::record(&user, workspace.id, Action::TriggerAdded, &subject, "").await?;

    Ok(redirect!(index, workspace.id))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut trigger: Trigger,
    Valid(input): Valid<TriggerInput>,
) -> laravel::Result<Redirect> {
    let workspace = workspace_of(&trigger).await?;
    let watched = watched(&workspace, &input).await?;
    let (webhook_url, webhook_secret) = match input.webhook_url.filter(|url| !url.is_empty()) {
        Some(url) => (Some(url), Some(Trigger::generate_webhook_secret())),
        None if input.remove_webhook == Some(true) => (None, None),
        None => (trigger.webhook_url.clone(), trigger.webhook_secret.as_deref().cloned()),
    };
    member_email(&workspace, input.email.as_deref()).await?;

    let (before, summary_before) = (trigger.clone(), triggers::summary(&trigger).await?);
    // The condition may hold already; the next report or check tells, and alerts if it does...
    db::transaction(async |_| {
        alarms::end(vec![trigger.id]).await?;
        update!(trigger {
            device_id: watched.device_id,
            variable_id: watched.variable_id,
            condition: input.condition,
            severity: input.severity.unwrap_or_default(),
            threshold: watched.threshold,
            clear_threshold: watched.clear_threshold,
            hold_minutes: watched.hold_minutes,
            offline_minutes: input.offline_minutes.filter(|_| input.condition == Condition::Offline),
            email: input.email,
            webhook_url,
            webhook_secret,
            alert_on_clear: input.alert_on_clear.unwrap_or(false),
            firing: false,
        })
        .await?;
        Ok(())
    })
    .await?;
    live::announce(workspace.id, before.device_id).await;

    let summary = triggers::summary(&trigger).await?;
    let changes = changes(&before, &trigger, [summary_before, summary.clone()]);
    audit::record(&user, workspace.id, Action::TriggerChanged, &summary, &changes).await?;

    Ok(redirect!(index, workspace.id))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, trigger: Trigger) -> laravel::Result<Redirect> {
    let workspace = workspace_of(&trigger).await?;
    user.authorize(WorkspacePolicy::manage, &workspace).await?;

    let (device_id, summary) = (trigger.device_id, triggers::summary(&trigger).await?);
    db::transaction(async |_| {
        alarms::end(vec![trigger.id]).await?;
        trigger.delete().await?;
        Ok(())
    })
    .await?;
    live::announce(workspace.id, device_id).await;
    audit::record(&user, workspace.id, Action::TriggerRemoved, &summary, "").await?;

    Ok(redirect!(index, workspace.id))
}

/// What an edit changed about a trigger. A webhook's URL often holds a secret, so it tells only
/// that there is another one.
fn changes(old: &Trigger, new: &Trigger, [old_summary, new_summary]: [String; 2]) -> String {
    let yes_or_no = |yes: bool| if yes { "yes" } else { "no" }.to_owned();
    let new_webhook = match (&old.webhook_url, &new.webhook_url) {
        (Some(old), Some(new)) if old != new => "another",
        (_, Some(_)) => "set",
        (_, None) => "none",
    };

    audit::changes([
        ("Condition", old_summary, new_summary),
        (
            "Back to normal at",
            or_none(old.clear_threshold.as_ref()),
            or_none(new.clear_threshold.as_ref()),
        ),
        (
            "Severity",
            old.severity.label().to_owned(),
            new.severity.label().to_owned(),
        ),
        ("Email", or_none(old.email.as_ref()), or_none(new.email.as_ref())),
        (
            "Webhook",
            or_none(old.webhook_url.as_ref().map(|_| "set")),
            new_webhook.to_owned(),
        ),
        (
            "Alerts when cleared",
            yes_or_no(old.alert_on_clear),
            yes_or_no(new.alert_on_clear),
        ),
    ])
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
            clear_threshold: None,
            hold_minutes: None,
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
    let clear_threshold = match (input.condition, &input.clear_threshold) {
        (Condition::Above | Condition::Below, Some(value)) => {
            let value = variable.value_type.parse(value);
            // A value that is back to normal can't meet the condition...
            let Some(value) = value.filter(|value| !input.condition.is_met(value, &threshold)) else {
                let side = match input.condition {
                    Condition::Above => "at most",
                    _ => "at least",
                };
                errors.add("clear_threshold", format!("Enter a number that is {side} the limit."));
                return Err(errors.into());
            };
            Some(value)
        }
        _ => None,
    };

    Ok(Watched {
        device_id: device.id,
        variable_id: Some(variable.id),
        threshold: Some(threshold),
        clear_threshold,
        hold_minutes: input.hold_minutes,
    })
}

/// Alerts go only to the workspace's own members, so nobody can make WireFleet mail strangers.
async fn member_email(workspace: &Workspace, email: Option<&str>) -> laravel::Result<()> {
    let Some(email) = email.filter(|email| !email.is_empty()) else {
        return Ok(());
    };
    if workspace.has_member_with_email(email).await? {
        return Ok(());
    }
    let mut errors = InvalidInput::new();
    errors.add("email", "Enter the email address of a member of this workspace.");
    Err(errors.into())
}
