//! Triggers watch a variable's value, or whether a device goes quiet. A trigger raises an alarm when
//! its condition starts to hold, or once it held for some minutes, and again only after the
//! condition stopped holding in between, so a device reporting every few seconds doesn't flood
//! anyone. `alarms` records and sends them.

use laravel::container::singleton;
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::Value;
use tracing::error;

use crate::actions::Reported;
use crate::alarms::{self, Alert, Change};
use crate::models::{Condition, Device, TemplateTrigger, TemplateVariable, Trigger, Variable, with_unit};

/// Since when this process watches. No device could report while WireFleet was down, so that time
/// tells nothing about them.
pub struct WatchingSince(Timestamp);

#[singleton]
async fn watching_since() -> laravel::Result<WatchingSince> {
    Ok(WatchingSince(laravel::now().timestamp()))
}

/// Checks the triggers of the variables a device just reported, in the transaction that stores the
/// values, and returns whether an alarm was raised or cleared.
pub async fn check_values(device: &Device, reported: &[Reported]) -> laravel::Result<bool> {
    let variable_ids: Vec<Option<u64>> = reported
        .iter()
        .filter(|reported| !reported.news().is_empty())
        .map(|reported| Some(reported.variable.id))
        .collect();
    let triggers = Trigger::query()
        .filter(Trigger::variable_id.is_in(variable_ids) & Trigger::enabled.eq(true))
        .order_by(Trigger::id.asc())
        .lock_for_update()
        .get()
        .await?;

    if triggers.is_empty() {
        return Ok(false);
    }

    let watching_since = laravel::resolve::<WatchingSince>().await?;
    let mut alarms_changed = false;
    for mut trigger in triggers {
        let trigger_id = trigger.id;
        let of_variable = reported
            .iter()
            .find(|reported| Some(reported.variable.id) == trigger.variable_id);
        let Some(reported) = of_variable else {
            continue;
        };
        // One trigger's problem must keep neither the values nor the other triggers from working...
        let checked = db::transaction(async |_| follow(&mut trigger, device, reported, &watching_since).await).await;
        match checked {
            Ok(changed) => alarms_changed |= changed,
            Err(error) => error!(trigger = trigger_id, %error, "failed to check a trigger"),
        }
    }

    Ok(alarms_changed)
}

/// When the condition of a trigger started or stopped holding, for long enough.
struct Turn<'a> {
    change: Change,
    at: Timestamp,
    /// The value that counted then, and when the device measured it.
    value: &'a Value,
    measured_at: Timestamp,
}

/// Stores what the new values of a variable mean for one of its triggers.
async fn follow(
    trigger: &mut Trigger,
    device: &Device,
    reported: &Reported,
    watching_since: &WatchingSince,
) -> laravel::Result<bool> {
    let (turns, holding_since) = turns(trigger, reported, watching_since);
    for (index, turn) in turns.iter().enumerate() {
        let alert = value_alert(
            trigger,
            device,
            &reported.variable,
            turn.change,
            turn.value,
            turn.measured_at,
        );
        let is_over = index + 1 < turns.len();
        alarms::store(trigger, device, turn.change, turn.at, &alert, is_over).await?;
    }
    // After a batch, `tick` waits anew: the device may still be catching up...
    if trigger.holding_since != holding_since || (holding_since.is_some() && reported.is_batch) {
        update!(trigger {
            holding_since,
            updated_at: laravel::now().timestamp(),
        })
        .await?;
    }

    Ok(!turns.is_empty())
}

/// Goes through the new values of a variable in the order the device measured them, so the ones it
/// sends late raise and clear the alarms they would have on time. Returns too since when the
/// condition holds, if the trigger still waits.
fn turns<'a>(
    trigger: &Trigger,
    reported: &'a Reported,
    watching_since: &WatchingSince,
) -> (Vec<Turn<'a>>, Option<Timestamp>) {
    let mut trigger = trigger.clone();
    // Values that a device doesn't keep are lost while WireFleet is down, and one of them may have
    // ended the condition...
    if !reported.is_batch && trigger.updated_at < watching_since.0 {
        trigger.holding_since = trigger.holding_since.map(|since| since.max(watching_since.0));
    }
    let mut turns = Vec::new();
    let variable = &reported.variable;
    let mut last = variable.last_value_at.zip(variable.last_value.as_ref());

    for (at, value) in reported.news() {
        // The last value counts until this one, which may come before `tick` saw that it was long
        // enough...
        if let Some((measured_at, value)) = last
            && let Some(held_long_enough_at) = trigger.fires_at()
            && held_long_enough_at <= *at
        {
            turns.push(Turn {
                change: Change::Started,
                at: held_long_enough_at,
                value,
                measured_at,
            });
            trigger.firing = true;
            trigger.holding_since = None;
        }

        let holds = trigger.holds_for(value);
        if trigger.hold_minutes.is_some() && !trigger.firing {
            trigger.holding_since = holds.then(|| trigger.holding_since.unwrap_or(*at));
        } else if holds != trigger.firing {
            turns.push(Turn {
                change: if holds { Change::Started } else { Change::Stopped },
                at: *at,
                value,
                measured_at: *at,
            });
            trigger.firing = holds;
        }
        last = Some((*at, value));
    }

    (turns, trigger.holding_since)
}

/// Checks every minute whether devices went offline or came back, and which conditions held for
/// long enough.
pub async fn tick(watching_since: Inject<WatchingSince>) -> laravel::Result<()> {
    let triggers = Trigger::query()
        .filter(
            Trigger::enabled.eq(true)
                & (Trigger::condition.eq(Condition::Offline) | Trigger::holding_since.is_not_null()),
        )
        .get()
        .await?;
    if triggers.is_empty() {
        return Ok(());
    }

    let device_ids: Vec<Uuid> = triggers.iter().map(|trigger| trigger.device_id).collect();
    let devices = Device::query().filter(Device::id.is_in(device_ids)).get().await?;

    for trigger in &triggers {
        let Some(device) = devices.iter().find(|device| device.id == trigger.device_id) else {
            continue;
        };
        let checked = match trigger.condition {
            Condition::Offline => check_presence(trigger, device, &watching_since).await,
            _ => check_held(trigger, device, &watching_since).await,
        };
        if let Err(error) = checked {
            error!(trigger = trigger.id, %error, "failed to check a trigger");
        }
    }

    Ok(())
}

impl WatchingSince {
    /// Whether something that began at `start` went on for `minutes`, all while WireFleet watched.
    pub fn saw_lasting(&self, start: Timestamp, minutes: i32) -> bool {
        start.max(self.0) <= laravel::now().timestamp() - i64::from(minutes).minutes()
    }
}

async fn check_presence(trigger: &Trigger, device: &Device, watching_since: &WatchingSince) -> laravel::Result<()> {
    // A device that never connected has nothing to alert about yet...
    let (Some(last_seen_at), Some(minutes)) = (device.last_seen_at, trigger.offline_minutes) else {
        return Ok(());
    };
    let is_quiet = last_seen_at < laravel::now().timestamp() - i64::from(minutes).minutes();
    if is_quiet && !watching_since.saw_lasting(last_seen_at, minutes) {
        return Ok(());
    }

    alarms::record(trigger, device, is_quiet, |change| match change {
        Change::Started => Alert {
            title: format!("{} is offline", device.name),
            details: format!("{} sent nothing for {}.", device.name, in_minutes(minutes)),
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

/// Raises the alarm of a trigger that waits, once its condition held for long enough. The last
/// value a device reported counts until it reports another.
async fn check_held(trigger: &Trigger, device: &Device, watching_since: &WatchingSince) -> laravel::Result<()> {
    let (Some(holding_since), Some(minutes), Some(variable_id)) =
        (trigger.holding_since, trigger.hold_minutes, trigger.variable_id)
    else {
        return Ok(());
    };
    // A device that catches up may be about to send the value that ended it long ago, so only the time
    // since WireFleet knows counts...
    let known_since = holding_since.max(trigger.updated_at);
    if !watching_since.saw_lasting(known_since, minutes) {
        return Ok(());
    }
    let variable = Variable::find_or_fail(variable_id).await?;
    let last = variable.last_value.as_ref().zip(variable.last_value_at);
    let Some((value, measured_at)) = last.filter(|(value, _)| trigger.holds_for(value)) else {
        return Ok(());
    };

    alarms::record(trigger, device, true, |change| {
        value_alert(trigger, device, &variable, change, value, measured_at)
    })
    .await
}

/// What the alert about a value says.
fn value_alert<'a>(
    trigger: &Trigger,
    device: &Device,
    variable: &'a Variable,
    change: Change,
    value: &'a Value,
    measured_at: Timestamp,
) -> Alert<'a> {
    // Whoever reads the alert would take a value that isn't recent for the current one...
    let time = match measured_at < laravel::now().timestamp() - 1.minutes() {
        true => measured_at.strftime(" at %Y-%m-%d %H:%M UTC").to_string(),
        false => String::new(),
    };

    Alert {
        title: title(trigger, device, variable, change),
        details: format!("{} reported {}{time}.", variable.name, variable.with_unit(value)),
        reported: Some((variable, value)),
    }
}

/// What a trigger watches for, such as `Greenhouse: Temperature above 30 °C for 5 minutes`.
pub async fn summary(trigger: &Trigger) -> laravel::Result<String> {
    let device = Device::find_or_fail(trigger.device_id).await?;
    if let Some(minutes) = trigger.offline_minutes {
        return Ok(format!("{} offline for {}", device.name, in_minutes(minutes)));
    }
    let variable = Variable::find_or_fail(trigger.variable_id.unwrap_or_default()).await?;

    Ok(title(trigger, &device, &variable, Change::Started))
}

/// What a template's trigger watches for, such as `Temperature above 30 °C for 5 minutes`.
pub async fn summary_for_template(trigger: &TemplateTrigger) -> laravel::Result<String> {
    if let Some(minutes) = trigger.offline_minutes {
        return Ok(format!("offline for {}", in_minutes(minutes)));
    }
    let variable = TemplateVariable::find_or_fail(trigger.template_variable_id.unwrap_or_default()).await?;
    let limit = with_unit(
        trigger.threshold.as_ref().unwrap_or(&Value::Null),
        variable.unit.as_deref(),
    );
    let condition = describe(trigger.condition, Change::Started);

    Ok(format!(
        "{} {condition} {limit}{}",
        variable.name,
        held(trigger.hold_minutes)
    ))
}

fn title(trigger: &Trigger, device: &Device, variable: &Variable, change: Change) -> String {
    let condition = describe(trigger.condition, change);
    let limit = variable.with_unit(trigger.threshold.as_ref().unwrap_or(&Value::Null));
    let held = match change {
        Change::Started => held(trigger.hold_minutes),
        Change::Stopped => String::new(),
    };

    format!("{} {condition} {limit}{held}", variable.name_on(device))
}

fn held(minutes: Option<i32>) -> String {
    minutes.map_or_else(String::new, |minutes| format!(" for {}", in_minutes(minutes)))
}

fn in_minutes(minutes: i32) -> String {
    match minutes {
        1 => "1 minute".to_owned(),
        minutes => format!("{minutes} minutes"),
    }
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
