//! Triggers watch a variable's value, or whether a device goes quiet. A trigger raises an alarm when
//! its condition starts to hold, and again only after the condition stopped holding in between, so
//! a device reporting every few seconds doesn't flood anyone. `alarms` records and sends them.

use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::Value;
use tracing::error;

use crate::alarms::{self, Alert, Change};
use crate::models::{Condition, Device, Trigger, Variable};

/// Checks the triggers of the variables a device just reported.
pub async fn check_values(device: &Device, readings: &[(Variable, Value)]) {
    let variable_ids: Vec<Option<u64>> = readings.iter().map(|(variable, _)| Some(variable.id)).collect();
    let triggers = Trigger::query()
        .filter(Trigger::variable_id.is_in(variable_ids) & Trigger::enabled.eq(true))
        .get()
        .await;
    let triggers = match triggers {
        Ok(triggers) => triggers,
        Err(error) => return error!(device = %device.id, %error, "failed to read a device's triggers"),
    };

    for trigger in &triggers {
        let reported = readings
            .iter()
            .find(|(variable, _)| Some(variable.id) == trigger.variable_id);
        let (Some((variable, value)), Some(threshold)) = (reported, &trigger.threshold) else {
            continue;
        };
        // One trigger's problem must not keep the others from alerting...
        if let Err(error) = check_value(trigger, device, variable, value, threshold).await {
            error!(trigger = trigger.id, %error, "failed to check a trigger");
        }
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
        if let Err(error) = check_presence(trigger, device, now).await {
            error!(trigger = trigger.id, %error, "failed to check a trigger");
        }
    }

    Ok(())
}

async fn check_presence(trigger: &Trigger, device: &Device, now: Timestamp) -> laravel::Result<()> {
    let minutes = trigger.offline_minutes.unwrap_or(1);
    // A device that never connected has nothing to alert about yet...
    let offline = device
        .last_seen_at
        .is_some_and(|seen| seen < now - i64::from(minutes).minutes());

    alarms::record(trigger, device, offline, |change| match change {
        Change::Started => Alert {
            title: format!("{} is offline", device.name),
            details: format!("{} sent nothing for {minutes} minutes.", device.name),
            reported: None,
        },
        Change::Stopped => Alert {
            title: format!("{} is back online", device.name),
            details: format!("{} reports again.", device.name),
            reported: None,
        },
    })
    .await
}

async fn check_value(
    trigger: &Trigger,
    device: &Device,
    variable: &Variable,
    value: &Value,
    threshold: &Value,
) -> laravel::Result<()> {
    alarms::record(trigger, device, trigger.condition.is_met(value, threshold), |change| {
        let condition = describe(trigger.condition, change);
        Alert {
            title: format!(
                "{}: {} {condition} {}",
                device.name,
                variable.name,
                with_unit(threshold, variable)
            ),
            details: format!("{} reported {}.", variable.name, with_unit(value, variable)),
            reported: Some((variable, value)),
        }
    })
    .await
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
