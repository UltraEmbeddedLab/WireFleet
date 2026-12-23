use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::{ValidatesRequest, invalid};
use serde_json::Value;

use crate::audit::{self, or_none};
use crate::models::{
    Action, Condition, Device, Severity, Template, TemplateTrigger, Trigger, User, ValueType, Workspace,
    WorkspacePolicy,
};
use crate::{alarms, live, triggers};

/// A new trigger of a device or a template, or the changes to one. On a change, a blank webhook URL keeps the current
/// webhook, and `remove_webhook` drops it.
#[laravel::input]
pub struct TriggerInput {
    pub condition: Condition,
    pub severity: Option<Severity>,
    #[validate(required_unless(condition, "offline"))]
    pub variable_id: Option<u64>,
    #[validate(required_unless(condition, "offline"), max_length(1024))]
    threshold: Option<String>,
    /// From where a value above or below the threshold is back to normal.
    #[validate(max_length(1024))]
    clear_threshold: Option<String>,
    #[validate(min_value(1), max_value(1440))]
    hold_minutes: Option<i32>,
    /// The device an offline trigger watches. A template's triggers watch every device made from it.
    device_id: Option<Uuid>,
    /// Devices that stay connected over MQTT without publishing are marked as seen every minute, so
    /// they'd seem offline in between with less than two.
    #[validate(required_if(condition, "offline"), min_value(2), max_value(1440))]
    offline_minutes: Option<i32>,
    #[validate(email, max_length(255))]
    pub email: Option<String>,
    #[validate(url, max_length(2048))]
    webhook_url: Option<String>,
    remove_webhook: Option<bool>,
    pub alert_on_clear: Option<bool>,
}

impl ValidatesRequest for TriggerInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        manages_trigger(request).await
    }
}

impl TriggerInput {
    pub fn offline_minutes(&self) -> Option<i32> {
        self.offline_minutes.filter(|_| self.condition == Condition::Offline)
    }

    /// The webhook's URL with the secret that signs its requests. A new URL gets a new secret, and
    /// a blank one keeps the `current` webhook.
    pub fn webhook(&self, current: (Option<String>, Option<String>)) -> (Option<String>, Option<String>) {
        match self.webhook_url.as_ref().filter(|url| !url.is_empty()) {
            Some(url) => (Some(url.clone()), Some(Trigger::generate_webhook_secret())),
            None if self.remove_webhook == Some(true) => (None, None),
            None => current,
        }
    }

    /// The limits for a variable, read as values of its type.
    pub fn limits(&self, value_type: ValueType) -> laravel::Result<Limits> {
        if !self.condition.supports(value_type) {
            invalid!(condition => "This condition needs a number variable.");
        }
        let Some(threshold) = self.threshold.as_deref().and_then(|value| value_type.parse(value)) else {
            invalid!(threshold => format!("Enter a {} value.", value_type.label()));
        };
        let clear_threshold = match (self.condition, &self.clear_threshold) {
            (Condition::Above | Condition::Below, Some(value)) => {
                let value = value_type.parse(value);
                // A value that is back to normal can't meet the condition...
                let Some(value) = value.filter(|value| !self.condition.is_met(value, &threshold)) else {
                    let side = match self.condition {
                        Condition::Above => "at most",
                        _ => "at least",
                    };
                    invalid!(clear_threshold => format!("Enter a number that is {side} the limit."));
                };
                Some(value)
            }
            _ => None,
        };

        Ok(Limits {
            threshold: Some(threshold),
            clear_threshold,
            hold_minutes: self.hold_minutes,
        })
    }
}

/// When a trigger that watches a variable fires and clears. An offline trigger has none.
#[derive(Default)]
pub struct Limits {
    pub threshold: Option<Value>,
    pub clear_threshold: Option<Value>,
    pub hold_minutes: Option<i32>,
}

/// Whether the user manages the workspace in the URL, or the one that the trigger or template in the
/// URL belongs to. Checked before the input, so others learn nothing from it.
pub async fn manages_trigger(request: &Request) -> laravel::Result<bool> {
    let Some(user) = request.user::<User>().await? else {
        return Ok(false);
    };
    let workspace = if request.route("workspace").is_some() {
        request.model::<Workspace>("workspace").await?
    } else if request.route("trigger").is_some() {
        workspace_of(&request.model::<Trigger>("trigger").await?).await?
    } else {
        let template = if request.route("template").is_some() {
            request.model::<Template>("template").await?
        } else {
            let trigger = request.model::<TemplateTrigger>("template_trigger").await?;
            Template::find_or_fail(trigger.template_id).await?
        };
        Workspace::find_or_fail(template.workspace_id).await?
    };
    user.authorize(WorkspacePolicy::manage, &workspace).await?;

    Ok(true)
}

/// What a trigger watches.
struct Watched {
    device_id: Uuid,
    variable_id: Option<u64>,
    limits: Limits,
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
    let templates = workspace.templates().order_by(Template::name.asc()).get().await?;
    let can_manage = user.can(WorkspacePolicy::manage, &workspace).await?;
    // Managers set up the receivers, so only they see the secrets that sign webhooks...
    let secrets: HashMap<u64, String> = triggers
        .iter()
        .filter(|_| can_manage)
        .filter_map(|trigger| Some((trigger.id, trigger.webhook_secret.as_deref()?.to_owned())))
        .collect();

    Ok(inertia::render(
        "triggers/Index",
        props! { workspace, triggers, devices, variables, templates, secrets, "canManage" => can_manage },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Valid(input): Valid<TriggerInput>,
) -> laravel::Result<Redirect> {
    let watched = watched(&workspace, &input).await?;
    let (webhook_url, webhook_secret) = input.webhook((None, None));
    member_email(&workspace, input.email.as_deref()).await?;

    let trigger = create!(Trigger {
        device_id: watched.device_id,
        variable_id: watched.variable_id,
        condition: input.condition,
        severity: input.severity.unwrap_or_default(),
        threshold: watched.limits.threshold,
        clear_threshold: watched.limits.clear_threshold,
        hold_minutes: watched.limits.hold_minutes,
        offline_minutes: input.offline_minutes(),
        email: input.email,
        webhook_url,
        webhook_secret,
        enabled: true,
        alert_on_clear: input.alert_on_clear.unwrap_or(false),
        firing: false,
    })
    .await?;
    let subject = triggers::summary(&trigger).await?;
    audit::record(&user, workspace.id, Action::TriggerAdded, &subject, "").await?;

    Ok(redirect!(index, workspace.id))
}

/// Changes a trigger. One that came from a template no longer follows it.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut trigger: Trigger,
    Valid(input): Valid<TriggerInput>,
) -> laravel::Result<Redirect> {
    let workspace = workspace_of(&trigger).await?;
    let watched = watched(&workspace, &input).await?;
    let (webhook_url, webhook_secret) =
        input.webhook((trigger.webhook_url.clone(), trigger.webhook_secret.as_deref().cloned()));
    member_email(&workspace, input.email.as_deref()).await?;

    let (device_id, before) = (trigger.device_id, Settings::of(&trigger).await?);
    // The condition may hold already; the next report or check tells, and alerts if it does...
    db::transaction(async |_| {
        alarms::end(vec![trigger.id]).await?;
        update!(trigger {
            device_id: watched.device_id,
            variable_id: watched.variable_id,
            template_trigger_id: None::<u64>,
            condition: input.condition,
            severity: input.severity.unwrap_or_default(),
            threshold: watched.limits.threshold,
            clear_threshold: watched.limits.clear_threshold,
            hold_minutes: watched.limits.hold_minutes,
            offline_minutes: input.offline_minutes(),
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
    live::announce(workspace.id, device_id).await;

    let after = Settings::of(&trigger).await?;
    let changes = before.changes_to(&after);
    audit::record(&user, workspace.id, Action::TriggerChanged, &after.summary, &changes).await?;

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

/// What people set about a trigger of a device or a template, to tell what an edit changed.
pub struct Settings {
    pub summary: String,
    clear_threshold: Option<Value>,
    severity: Severity,
    email: Option<String>,
    webhook_url: Option<String>,
    alert_on_clear: bool,
}

impl Settings {
    async fn of(trigger: &Trigger) -> laravel::Result<Self> {
        Ok(Self {
            summary: triggers::summary(trigger).await?,
            clear_threshold: trigger.clear_threshold.clone(),
            severity: trigger.severity,
            email: trigger.email.clone(),
            webhook_url: trigger.webhook_url.clone(),
            alert_on_clear: trigger.alert_on_clear,
        })
    }

    pub async fn of_template(trigger: &TemplateTrigger) -> laravel::Result<Self> {
        Ok(Self {
            summary: triggers::summary_for_template(trigger).await?,
            clear_threshold: trigger.clear_threshold.clone(),
            severity: trigger.severity,
            email: trigger.email.clone(),
            webhook_url: trigger.webhook_url.clone(),
            alert_on_clear: trigger.alert_on_clear,
        })
    }

    /// What an edit changed. A webhook's URL often holds a secret, so it tells only that there is
    /// another one.
    pub fn changes_to(&self, new: &Self) -> String {
        let yes_or_no = |yes: bool| if yes { "yes" } else { "no" }.to_owned();
        let new_webhook = match (&self.webhook_url, &new.webhook_url) {
            (Some(old), Some(new)) if old != new => "another",
            (_, Some(_)) => "set",
            (_, None) => "none",
        };

        audit::changes([
            ("Condition", self.summary.clone(), new.summary.clone()),
            (
                "Back to normal at",
                or_none(self.clear_threshold.as_ref()),
                or_none(new.clear_threshold.as_ref()),
            ),
            (
                "Severity",
                self.severity.label().to_owned(),
                new.severity.label().to_owned(),
            ),
            ("Email", or_none(self.email.as_ref()), or_none(new.email.as_ref())),
            (
                "Webhook",
                or_none(self.webhook_url.as_ref().map(|_| "set")),
                new_webhook.to_owned(),
            ),
            (
                "Alerts when cleared",
                yes_or_no(self.alert_on_clear),
                yes_or_no(new.alert_on_clear),
            ),
        ])
    }
}

pub async fn workspace_of(trigger: &Trigger) -> laravel::Result<Workspace> {
    let device = Device::find_or_fail(trigger.device_id).await?;
    Workspace::find_or_fail(device.workspace_id).await
}

/// The device of the workspace an offline trigger watches, or the variable a value trigger
/// watches, with its limits.
async fn watched(workspace: &Workspace, input: &TriggerInput) -> laravel::Result<Watched> {
    if input.condition == Condition::Offline {
        let device = Device::find(input.device_id.unwrap_or_default())
            .await?
            .filter(|device| device.workspace_id == workspace.id);
        let Some(device) = device else {
            invalid!(device_id => "The selected device is invalid.");
        };
        return Ok(Watched {
            device_id: device.id,
            variable_id: None,
            limits: Limits::default(),
        });
    }

    let Some((variable, device)) = workspace.variable(input.variable_id.unwrap_or_default()).await? else {
        invalid!(variable_id => "The selected variable is invalid.");
    };

    Ok(Watched {
        device_id: device.id,
        variable_id: Some(variable.id),
        limits: input.limits(variable.value_type)?,
    })
}

/// Alerts go only to the workspace's own members, so nobody can make WireFleet mail strangers.
pub async fn member_email(workspace: &Workspace, email: Option<&str>) -> laravel::Result<()> {
    let Some(email) = email.filter(|email| !email.is_empty()) else {
        return Ok(());
    };
    if workspace.has_member_with_email(email).await? {
        return Ok(());
    }
    invalid!(email => "Enter the email address of a member of this workspace.")
}
