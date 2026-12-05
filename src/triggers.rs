//! Triggers alert by email or webhook when a variable's value meets a condition, or when a device
//! stays offline. A trigger alerts once when its condition starts to hold, and again only after the
//! condition stopped holding in between, so a device reporting every few seconds doesn't flood
//! anyone.

use laravel::http::client;
use laravel::mail::{self, Mailable};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::task;
use serde_json::{Value, json};
use tracing::{error, warn};

use crate::http::handlers::workspaces;
use crate::models::{Condition, Device, Trigger, Variable};

/// How long a webhook may take to answer.
const WEBHOOK_TIMEOUT_SECONDS: i64 = 10;

#[derive(Mailable)]
#[mail(subject = "{title}")]
pub struct TriggerFired {
    pub title: String,
    pub details: String,
    pub url: String,
}

/// Checks the triggers of the variables a device just reported.
pub async fn check_values(device: &Device, readings: &[(Variable, Value)]) {
    if let Err(error) = check_reported(device, readings).await {
        error!(device = %device.id, %error, "failed to check triggers");
    }
}

/// Checks whether devices with offline triggers went offline or came back.
pub async fn tick() -> laravel::Result<()> {
    let triggers = Trigger::query()
        .filter(Trigger::condition.eq(Condition::Offline))
        .get()
        .await?;
    if triggers.is_empty() {
        return Ok(());
    }

    let device_ids: Vec<Uuid> = triggers.iter().map(|trigger| trigger.device_id).collect();
    let devices = Device::query().filter(Device::id.is_in(device_ids)).get().await?;
    let now = laravel::now().timestamp();

    for trigger in &triggers {
        let Some(device) = devices.iter().find(|device| device.id == trigger.device_id) else {
            continue;
        };
        let minutes = trigger.offline_minutes.unwrap_or(1);
        // A device that never connected has nothing to alert about yet...
        let offline = device
            .last_seen_at
            .is_some_and(|seen| seen < now - i64::from(minutes).minutes());

        if started_firing(trigger, offline).await? {
            let alert = Alert {
                title: format!("{} is offline", device.name),
                details: format!("{} sent nothing for {minutes} minutes.", device.name),
                variable: None,
                value: None,
            };
            alert.send(trigger, device)?;
        }
    }

    Ok(())
}

async fn check_reported(device: &Device, readings: &[(Variable, Value)]) -> laravel::Result<()> {
    let variable_ids: Vec<Option<u64>> = readings.iter().map(|(variable, _)| Some(variable.id)).collect();
    let triggers = Trigger::query()
        .filter(Trigger::variable_id.is_in(variable_ids))
        .get()
        .await?;

    for trigger in &triggers {
        let Some((variable, value)) = readings
            .iter()
            .find(|(variable, _)| Some(variable.id) == trigger.variable_id)
        else {
            continue;
        };
        let Some(threshold) = &trigger.threshold else {
            continue;
        };

        if started_firing(trigger, trigger.condition.is_met(value, threshold)).await? {
            let alert = Alert {
                title: format!(
                    "{}: {} {} {}",
                    device.name,
                    variable.name,
                    describe(trigger.condition),
                    with_unit(threshold, variable)
                ),
                details: format!("{} reported {}.", variable.name, with_unit(value, variable)),
                variable: Some(variable),
                value: Some(value),
            };
            alert.send(trigger, device)?;
        }
    }

    Ok(())
}

/// Records whether a trigger's condition holds now, and returns whether it just started to. Only
/// one of several checks that race on the same trigger sees it start.
async fn started_firing(trigger: &Trigger, holds: bool) -> laravel::Result<bool> {
    if holds == trigger.firing {
        return Ok(false);
    }

    let unchanged = Trigger::query().filter(Trigger::id.eq(trigger.id) & Trigger::firing.eq(trigger.firing));
    let updated = match holds {
        true => {
            unchanged
                .update()
                .firing(true)
                .fired_at(Some(laravel::now().timestamp()))
                .await?
        }
        false => unchanged.update().firing(false).await?,
    };

    Ok(holds && updated == 1)
}

struct Alert<'a> {
    title: String,
    details: String,
    variable: Option<&'a Variable>,
    value: Option<&'a Value>,
}

impl Alert<'_> {
    /// Sends the alert in the background, so a device's report doesn't wait for mail servers or
    /// webhooks.
    fn send(self, trigger: &Trigger, device: &Device) -> laravel::Result<()> {
        let url = route!(workspaces::devices::show, device.id)?;

        if let Some(webhook) = trigger.webhook_url.clone() {
            let payload = json!({
                "trigger": { "id": trigger.id, "condition": trigger.condition, "threshold": trigger.threshold },
                "device": { "id": device.id, "name": device.name },
                "variable": self.variable.map(|variable| json!({ "key": variable.key, "name": variable.name })),
                "value": self.value,
                "title": self.title,
                "url": url,
                "fired_at": laravel::now().timestamp(),
            });
            task::background(async move {
                client::post(&webhook)
                    .json(payload)
                    .timeout(WEBHOOK_TIMEOUT_SECONDS.seconds())
                    .ensure_successful()
                    .await?;
                Ok(())
            })?;
        }

        if let Some(email) = &trigger.email {
            let sent = mail::to(email.as_str()).send_background(TriggerFired {
                title: self.title,
                details: self.details,
                url,
            });
            if let Err(error) = sent {
                warn!(trigger = trigger.id, %error, "could not send a trigger's email");
            }
        }

        Ok(())
    }
}

fn describe(condition: Condition) -> &'static str {
    match condition {
        Condition::Above => "above",
        Condition::Below => "below",
        Condition::Equals => "is",
        Condition::Offline => "offline",
    }
}

fn with_unit(value: &Value, variable: &Variable) -> String {
    let value = match value {
        Value::String(text) => text.clone(),
        // Rust writes `30.0` as `30`, the way people write thresholds...
        Value::Number(number) if number.is_f64() => number.as_f64().unwrap_or_default().to_string(),
        other => other.to_string(),
    };
    match &variable.unit {
        Some(unit) => format!("{value} {unit}"),
        None => value,
    }
}
