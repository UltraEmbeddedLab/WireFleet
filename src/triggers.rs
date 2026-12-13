//! Triggers alert by email or webhook when a variable's value meets a condition, or when a device
//! stays offline. A trigger alerts once when its condition starts to hold, and again only after the
//! condition stopped holding in between, so a device reporting every few seconds doesn't flood
//! anyone. It may also alert when the condition stops holding, such as when a device is back online.
//!
//! Webhook requests carry `X-WireFleet-Event`, `X-WireFleet-Timestamp` and, signed with the
//! trigger's secret, `X-WireFleet-Signature: sha256=<hex HMAC-SHA256 of "{timestamp}.{body}">`.

use hmac::{Hmac, KeyInit, Mac};
use laravel::mail::{self, Mailable};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::str::Uuid;
use laravel::task;
use serde_json::{Value, json};
use sha2::Sha256;
use tracing::{error, warn};

use crate::http::handlers::workspaces;
use crate::models::{Condition, Device, Trigger, Variable, Workspace};
use crate::webhooks;

/// How long a webhook may take to answer.
const WEBHOOK_TIMEOUT_SECONDS: i64 = 10;

/// How many alerts a trigger may send in an hour. A value that keeps crossing the threshold, or a
/// device made to send such values, would otherwise send an email or webhook each time.
const ALERTS_PER_HOUR: u32 = 20;

#[derive(Mailable)]
#[mail(subject = "{title}")]
pub struct TriggerFired {
    pub title: String,
    pub details: String,
    pub url: String,
}

/// How a trigger's condition changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Started,
    Stopped,
}

impl Change {
    fn event(self) -> &'static str {
        match self {
            Change::Started => "trigger.fired",
            Change::Stopped => "trigger.cleared",
        }
    }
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
        .filter(Trigger::condition.eq(Condition::Offline) & Trigger::enabled.eq(true))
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

        let Some(change) = record(trigger, offline).await? else {
            continue;
        };
        let alert = match change {
            Change::Started => Alert {
                title: format!("{} is offline", device.name),
                details: format!("{} sent nothing for {minutes} minutes.", device.name),
                variable: None,
                value: None,
            },
            Change::Stopped => Alert {
                title: format!("{} is back online", device.name),
                details: format!("{} reports again.", device.name),
                variable: None,
                value: None,
            },
        };
        alert.send(trigger, device, change).await?;
    }

    Ok(())
}

async fn check_reported(device: &Device, readings: &[(Variable, Value)]) -> laravel::Result<()> {
    let variable_ids: Vec<Option<u64>> = readings.iter().map(|(variable, _)| Some(variable.id)).collect();
    let triggers = Trigger::query()
        .filter(Trigger::variable_id.is_in(variable_ids) & Trigger::enabled.eq(true))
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
        let Some(change) = record(trigger, trigger.condition.is_met(value, threshold)).await? else {
            continue;
        };

        let limit = with_unit(threshold, variable);
        let condition = describe(trigger.condition, change);
        let alert = Alert {
            title: format!("{}: {} {condition} {limit}", device.name, variable.name),
            details: format!("{} reported {}.", variable.name, with_unit(value, variable)),
            variable: Some(variable),
            value: Some(value),
        };
        alert.send(trigger, device, change).await?;
    }

    Ok(())
}

/// Records whether a trigger's condition holds now, and returns how it changed when the trigger
/// alerts for that. Only one of several checks that race on the same trigger sees the change.
async fn record(trigger: &Trigger, holds: bool) -> laravel::Result<Option<Change>> {
    if holds == trigger.firing {
        return Ok(None);
    }

    let unchanged = Trigger::query().filter(Trigger::id.eq(trigger.id) & Trigger::firing.eq(trigger.firing));
    let (updated, change) = match holds {
        true => (
            unchanged
                .update()
                .firing(true)
                .fired_at(Some(laravel::now().timestamp()))
                .await?,
            Change::Started,
        ),
        false => (unchanged.update().firing(false).await?, Change::Stopped),
    };

    let alerts = change == Change::Started || trigger.alert_on_clear;
    Ok((updated == 1 && alerts).then_some(change))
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
    async fn send(self, trigger: &Trigger, device: &Device, change: Change) -> laravel::Result<()> {
        let key = format!("trigger-alerts:{}", trigger.id);
        if rate_limit::attempt(&key, Limit::per_hour(ALERTS_PER_HOUR))
            .await?
            .is_err()
        {
            warn!(
                trigger = trigger.id,
                "a trigger sent too many alerts this hour, skipping one"
            );
            return Ok(());
        }
        let url = route!(workspaces::devices::show, device.id)?;

        if let Some(webhook) = trigger.webhook_url.clone() {
            let body = serde_json::to_vec(&json!({
                "event": change.event(),
                "trigger": { "id": trigger.id, "condition": trigger.condition, "threshold": trigger.threshold },
                "device": { "id": device.id, "name": device.name },
                "variable": self.variable.map(|variable| json!({ "key": variable.key, "name": variable.name })),
                "value": self.value,
                "title": self.title,
                "url": url,
            }))?;
            let timestamp = laravel::now().timestamp().as_second();
            let signature = trigger
                .webhook_secret
                .as_ref()
                .map(|secret| sign(secret, timestamp, &body));

            task::background(async move {
                let mut request = webhooks::post(&webhook)?
                    .body(body, "application/json")
                    .header("x-wirefleet-event", change.event())
                    .header("x-wirefleet-timestamp", timestamp.to_string())
                    .timeout(WEBHOOK_TIMEOUT_SECONDS.seconds());
                if let Some(signature) = signature {
                    request = request.header("x-wirefleet-signature", signature);
                }
                request.ensure_successful().await?;
                Ok(())
            })?;
        }

        // Checked again on every alert, since whoever the trigger mails may have left the workspace...
        if let Some(email) = &trigger.email
            && Workspace::find_or_fail(device.workspace_id)
                .await?
                .has_member_with_email(email)
                .await?
        {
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

/// The signature receivers recompute to check a webhook came from WireFleet. Signing the timestamp
/// too lets them refuse old requests replayed later.
fn sign(secret: &str, timestamp: i64, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC accepts keys of any length");
    mac.update(format!("{timestamp}.").as_bytes());
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

fn describe(condition: Condition, change: Change) -> &'static str {
    match (condition, change) {
        (Condition::Above, Change::Started) => "above",
        (Condition::Above, Change::Stopped) => "no longer above",
        (Condition::Below, Change::Started) => "below",
        (Condition::Below, Change::Stopped) => "no longer below",
        (Condition::Equals, Change::Started) => "is",
        (Condition::Equals, Change::Stopped) => "is no longer",
        (Condition::Offline, _) => "offline",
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

#[cfg(test)]
mod tests {
    use super::sign;

    #[test]
    fn signatures_match_the_recipe_receivers_follow() {
        // Computed with the Python receiver from docs/automations.md...
        assert_eq!(
            sign("wfw_test", 1_700_000_000, br#"{"event":"trigger.fired"}"#),
            "sha256=16e73b2958373e0f61d54d0d729e417fb6b7f57b3607e727c6865af040a53d17"
        );
    }
}
