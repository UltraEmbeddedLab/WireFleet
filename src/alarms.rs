//! A trigger whose condition starts to hold raises an alarm, which clears once the condition stops
//! holding. Alarms stay in the workspace's history, where its owners and admins acknowledge them.
//!
//! The alerts an alarm sends are stored in the same transaction as the alarm and sent from there,
//! right away and again with growing pauses until the receiver took them. A receiver may get an
//! alert twice, when its answer got lost, but never misses one because WireFleet restarted.
//!
//! Webhook requests carry `X-WireFleet-Event`, `X-WireFleet-Delivery`, `X-WireFleet-Timestamp` and,
//! signed with the trigger's secret, `X-WireFleet-Signature: sha256=<hex HMAC-SHA256 of
//! "{timestamp}.{body}">`.

use std::time::Duration;

use hmac::{Hmac, KeyInit, Mac};
use laravel::db;
use laravel::http::client;
use laravel::mail::{self, Mailable};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::stream::{self, StreamExt};
use laravel::task;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use sha2::Sha256;
use tracing::{error, warn};

use crate::http::handlers::workspaces;
use crate::models::{Alarm, AlarmDelivery, Channel, DeliveryStatus, Device, Severity, Trigger, Variable, Workspace};
use crate::{live, webhooks};

/// About how many alarms of a trigger WireFleet alerts in an hour. A value that keeps crossing the
/// threshold, or a device made to send such values, would otherwise send an email or webhook each
/// time.
const ALERTED_ALARMS_PER_HOUR: u32 = 20;

/// How long to wait before the next attempt, after each failed one. The alert is given up after
/// the last, over eight hours after the first.
const RETRY_AFTER_MINUTES: [i64; 5] = [1, 5, 30, 120, 360];

/// How long an attempt may take. Another one starts only after twice as long, so an alert isn't
/// sent twice at the same time.
const ATTEMPT_SECONDS: u32 = 60;

/// How long a webhook may take to answer.
const WEBHOOK_TIMEOUT_SECONDS: i64 = 10;

const DELIVERIES_AT_ONCE: i64 = 8;

#[derive(Mailable)]
#[mail(subject = "{title}")]
pub struct TriggerFired {
    pub title: String,
    pub details: String,
    pub url: String,
}

/// How a trigger's condition changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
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

/// What an alert tells about a change.
pub struct Alert<'a> {
    pub title: String,
    pub details: String,
    /// The variable whose value changed the condition, with that value.
    pub reported: Option<(&'a Variable, &'a Value)>,
}

/// Records whether a trigger's condition holds now. When that changed, it raises or clears the
/// alarm and sends the trigger's alerts.
pub async fn record<'a>(
    trigger: &Trigger,
    device: &Device,
    holds: bool,
    alert: impl FnOnce(Change) -> Alert<'a>,
) -> laravel::Result<()> {
    if holds == trigger.firing {
        return Ok(());
    }

    let change = if holds { Change::Started } else { Change::Stopped };
    let alert = alert(change);
    let changed = db::transaction(async |_| {
        // Only one of several checks that race on the same trigger sees the change, and none does
        // once the trigger was edited or paused...
        let Some(mut current) = trigger.lock_unchanged().await? else {
            return Ok(false);
        };
        store(&mut current, device, change, laravel::now().timestamp(), &alert, false).await?;

        Ok(true)
    })
    .await?;

    if changed {
        live::device_changed(device).await;
        deliver_soon();
    }

    Ok(())
}

/// Stores that the condition of a trigger started or stopped holding at a time: raises or clears its
/// alarm, together with the alerts about it. `is_over` tells that an alarm cleared before WireFleet
/// learned of it. Run it in the transaction that locked the trigger, and `deliver_soon` after that.
pub async fn store(
    trigger: &mut Trigger,
    device: &Device,
    change: Change,
    at: Timestamp,
    alert: &Alert<'_>,
    is_over: bool,
) -> laravel::Result<()> {
    let fired_at = match change {
        Change::Started => Some(at),
        Change::Stopped => trigger.fired_at,
    };
    update!(trigger {
        firing: change == Change::Started,
        holding_since: None,
        fired_at,
    })
    .await?;

    let alarm = match change {
        Change::Started => Some(
            create!(Alarm {
                workspace_id: device.workspace_id,
                device_id: device.id,
                trigger_id: Some(trigger.id),
                severity: trigger.severity,
                title: &alert.title,
                value: alert.reported.map(|(_, value)| value.clone()),
                started_at: at,
            })
            .await?,
        ),
        Change::Stopped => clear(trigger, at).await?,
    };
    if let Some(alarm) = alarm
        && (change == Change::Started || trigger.alert_on_clear)
    {
        store_deliveries(&alarm, trigger, device, change, alert, is_over).await?;
    }

    Ok(())
}

/// Sends the stored alerts in the background, so a device's report doesn't wait for mail servers and
/// webhooks.
pub fn deliver_soon() {
    if let Err(error) = task::background(deliver()) {
        warn!(%error, "alerts go out once the server started again");
    }
}

/// Ends the alarms of triggers that are edited, paused or removed, since nobody checks the condition
/// they were raised for anymore. Run it first in the transaction that changes the triggers: it
/// locks them, so no check raises another alarm in between.
pub async fn end(trigger_ids: Vec<u64>) -> laravel::Result<()> {
    Trigger::query()
        .filter(Trigger::id.is_in(trigger_ids.clone()))
        .update()
        .firing(false)
        .holding_since(None::<Timestamp>)
        .await?;
    let raised_by: Vec<Option<u64>> = trigger_ids.into_iter().map(Some).collect();
    let active = Alarm::query()
        .filter(Alarm::trigger_id.is_in(raised_by) & Alarm::cleared_at.is_null())
        .get()
        .await?;
    if active.is_empty() {
        return Ok(());
    }

    let ended: Vec<u64> = active.iter().map(|alarm| alarm.id).collect();
    Alarm::query()
        .filter(Alarm::id.is_in(ended.clone()))
        .update()
        .cleared_at(Some(laravel::now().timestamp()))
        .await?;
    // An alert that comes later would tell about an alarm that never clears for its receiver...
    AlarmDelivery::query()
        .filter(AlarmDelivery::alarm_id.is_in(ended) & AlarmDelivery::status.eq(DeliveryStatus::Pending))
        .update()
        .status(DeliveryStatus::Failed)
        .last_error(Some("The trigger was changed, paused or removed.".to_owned()))
        .await?;

    Ok(())
}

/// Clears the alarm a trigger raised, once its condition stopped holding.
async fn clear(trigger: &Trigger, at: Timestamp) -> laravel::Result<Option<Alarm>> {
    let active = Alarm::query()
        .filter(Alarm::trigger_id.eq(trigger.id) & Alarm::cleared_at.is_null())
        .first()
        .await?;
    let Some(mut alarm) = active else {
        return Ok(None);
    };
    // A trigger that waits raises its alarm after the last value it knew, and one that arrives late
    // may be from in between...
    let cleared_at = at.max(alarm.started_at);
    update!(alarm {
        cleared_at: Some(cleared_at)
    })
    .await?;

    Ok(Some(alarm))
}

async fn store_deliveries(
    alarm: &Alarm,
    trigger: &Trigger,
    device: &Device,
    change: Change,
    alert: &Alert<'_>,
    is_over: bool,
) -> laravel::Result<()> {
    let channels = match change {
        Change::Started => channels_to_alert(trigger, is_over).await?,
        // Whoever was told about the alarm learns that it cleared, and nobody else...
        Change::Stopped => {
            let told = AlarmDelivery::query()
                .filter(AlarmDelivery::alarm_id.eq(alarm.id))
                .get();
            told.await?.iter().map(|delivery| delivery.channel).collect()
        }
    };

    let message = json!({
        "event": change.event(),
        "alarm": {
            "id": alarm.id,
            "severity": alarm.severity,
            "started_at": alarm.started_at,
            "cleared_at": alarm.cleared_at,
        },
        "trigger": { "id": trigger.id, "condition": trigger.condition, "threshold": trigger.threshold },
        "device": { "id": device.id, "name": device.name },
        "variable": alert.reported.map(|(variable, _)| json!({ "key": variable.key, "name": variable.name })),
        "value": alert.reported.map(|(_, value)| value),
        "title": alert.title,
        "details": alert.details,
        "url": route!(workspaces::devices::show, device.id)?,
    });
    for channel in channels {
        create!(AlarmDelivery {
            alarm_id: alarm.id,
            channel,
            message: message.clone(),
            status: DeliveryStatus::Pending,
            attempts: 0,
            next_attempt_at: laravel::now().timestamp(),
        })
        .await?;
    }

    Ok(())
}

/// Where a trigger alerts about a new alarm: nowhere, once it did so too often within the hour.
async fn channels_to_alert(trigger: &Trigger, is_over: bool) -> laravel::Result<Vec<Channel>> {
    let channels: Vec<Channel> = [
        (Channel::Email, trigger.email.is_some()),
        (Channel::Webhook, trigger.webhook_url.is_some()),
    ]
    .into_iter()
    .filter_map(|(channel, used)| used.then_some(channel))
    .collect();
    if channels.is_empty() {
        return Ok(channels);
    }

    // What a device tells afterwards must not use up the alerts about what goes on now...
    let key = match is_over {
        true => format!("trigger-alerts-afterwards:{}", trigger.id),
        false => format!("trigger-alerts:{}", trigger.id),
    };
    let limit = Limit::per_hour(ALERTED_ALARMS_PER_HOUR);
    if rate_limit::attempt(&key, limit).await?.is_err() {
        warn!(
            trigger = trigger.id,
            "a trigger alerted too often this hour, skipping an alarm"
        );
        return Ok(Vec::new());
    }

    Ok(channels)
}

/// Sends the alerts that are due, until none is.
pub async fn deliver() -> laravel::Result<()> {
    loop {
        let due = due().await?;
        if due.is_empty() {
            return Ok(());
        }

        let at_once = due.len();
        let attempts: Vec<laravel::Result<()>> =
            stream::iter(due).map(attempt).buffer_unordered(at_once).collect().await;
        // An attempt that couldn't be stored would be due again right away...
        attempts.into_iter().collect::<laravel::Result<()>>()?;
    }
}

/// The next alerts to send, taking turns between workspaces and first attempts first, so receivers
/// that don't answer hold up nobody else's alerts for long.
async fn due() -> laravel::Result<Vec<AlarmDelivery>> {
    #[derive(db::FromRow)]
    struct Due {
        id: i64,
    }
    let (pending, now) = (DeliveryStatus::Pending, laravel::now().timestamp());
    // A receiver learns that an alarm cleared only after it learned about the alarm...
    let due: Vec<Due> = db::query!(
        "SELECT delivery.id
         FROM alarm_deliveries AS delivery
         JOIN alarms AS alarm ON alarm.id = delivery.alarm_id
         WHERE delivery.status = {pending} AND delivery.next_attempt_at <= {now}
           AND NOT EXISTS (
               SELECT 1 FROM alarm_deliveries AS earlier
               WHERE earlier.alarm_id = delivery.alarm_id
                 AND earlier.channel = delivery.channel
                 AND earlier.id < delivery.id
                 AND earlier.status = {pending}
           )
         ORDER BY
             row_number() OVER (PARTITION BY alarm.workspace_id ORDER BY delivery.attempts, delivery.id),
             delivery.id
         LIMIT {DELIVERIES_AT_ONCE}"
    )
    .select_as()
    .await?;
    if due.is_empty() {
        return Ok(Vec::new());
    }

    let ids: Vec<u64> = due.into_iter().map(|due| due.id.cast_unsigned()).collect();
    AlarmDelivery::query().filter(AlarmDelivery::id.is_in(ids)).get().await
}

/// Why an alert didn't reach its receiver, in words its workspace may read: errors of the HTTP
/// client name the webhook's URL, which often holds a secret.
struct Failure {
    reason: &'static str,
    /// Whether another attempt can't help.
    lasting: bool,
}

impl Failure {
    fn lasting(reason: &'static str) -> Self {
        Self { reason, lasting: true }
    }

    fn passing(reason: &'static str) -> Self {
        Self { reason, lasting: false }
    }
}

impl From<laravel::Error> for Failure {
    fn from(error: laravel::Error) -> Self {
        error!(%error, "could not prepare an alert");
        Self::passing("WireFleet had an internal error.")
    }
}

/// Tries to send an alert once, unless someone else does already.
async fn attempt(mut delivery: AlarmDelivery) -> laravel::Result<()> {
    let attempts = delivery.attempts + 1;
    let now = laravel::now().timestamp();
    // Someone else may have claimed it since it was found to be due, before or after it was read...
    let claimed = AlarmDelivery::query()
        .filter(
            AlarmDelivery::id.eq(delivery.id)
                & AlarmDelivery::status.eq(DeliveryStatus::Pending)
                & AlarmDelivery::attempts.eq(delivery.attempts)
                & AlarmDelivery::next_attempt_at.le(now),
        )
        .update()
        .attempts(attempts)
        .next_attempt_at(now + (2 * i64::from(ATTEMPT_SECONDS)).seconds())
        .await?;
    if claimed == 0 {
        return Ok(());
    }

    // The alarm goes with its device, and its alerts go with it...
    let Some(alarm) = Alarm::find(delivery.alarm_id).await? else {
        return Ok(());
    };
    let limit = Duration::from_secs(ATTEMPT_SECONDS.into());
    let failure = match tokio::time::timeout(limit, send(&delivery, &alarm)).await {
        Ok(Ok(())) => {
            update!(delivery {
                attempts,
                status: DeliveryStatus::Sent,
                last_error: None,
                sent_at: Some(laravel::now().timestamp()),
            })
            .await?;
            live::announce(alarm.workspace_id, alarm.device_id).await;
            return Ok(());
        }
        Ok(Err(failure)) => failure,
        Err(_) => Failure::passing("Sending took too long."),
    };

    let retry_after = usize::try_from(attempts - 1)
        .ok()
        .and_then(|failed| RETRY_AFTER_MINUTES.get(failed))
        .filter(|_| !failure.lasting);
    warn!(
        delivery = delivery.id,
        attempts,
        reason = failure.reason,
        "could not send an alert"
    );
    // The alarm may have ended with its trigger in the meantime, and then there is no next attempt...
    AlarmDelivery::query()
        .filter(AlarmDelivery::id.eq(delivery.id) & AlarmDelivery::status.eq(DeliveryStatus::Pending))
        .update()
        .status(match retry_after {
            Some(_) => DeliveryStatus::Pending,
            None => DeliveryStatus::Failed,
        })
        .last_error(Some(failure.reason.to_owned()))
        .next_attempt_at(now + retry_after.copied().unwrap_or_default().minutes())
        .await?;
    live::announce(alarm.workspace_id, alarm.device_id).await;

    Ok(())
}

async fn send(delivery: &AlarmDelivery, alarm: &Alarm) -> Result<(), Failure> {
    let trigger = match alarm.trigger_id {
        Some(id) => Trigger::find(id).await?,
        None => None,
    };
    // The trigger tells where to, as it is now: an address someone removed gets nothing more...
    let Some(trigger) = trigger else {
        return Err(Failure::lasting("The trigger was removed."));
    };
    if !trigger.enabled {
        return Err(Failure::lasting("The trigger was paused."));
    }

    match delivery.channel {
        Channel::Email => send_email(delivery, alarm, &trigger).await,
        Channel::Webhook => send_webhook(delivery, &trigger).await,
    }
}

async fn send_email(delivery: &AlarmDelivery, alarm: &Alarm, trigger: &Trigger) -> Result<(), Failure> {
    let Some(email) = &trigger.email else {
        return Err(Failure::lasting("The trigger no longer sends emails."));
    };
    let workspace = Workspace::find_or_fail(alarm.workspace_id).await?;
    if !workspace.has_member_with_email(email).await? {
        return Err(Failure::lasting("The receiver is no longer a member of the workspace."));
    }

    let text = |field: &str| delivery.message[field].as_str().unwrap_or_default().to_owned();
    let is_critical = alarm.severity == Severity::Critical && text("event") == Change::Started.event();
    let email = mail::to(email.as_str()).send(TriggerFired {
        title: match is_critical {
            true => format!("Critical: {}", text("title")),
            false => text("title"),
        },
        details: text("details"),
        url: text("url"),
    });

    email.await.map(drop).map_err(|error| {
        warn!(trigger = trigger.id, %error, "could not send a trigger's email");
        Failure::passing("The mail server didn't take the email.")
    })
}

async fn send_webhook(delivery: &AlarmDelivery, trigger: &Trigger) -> Result<(), Failure> {
    let Some(url) = &trigger.webhook_url else {
        return Err(Failure::lasting("The trigger no longer calls a webhook."));
    };
    let Ok(request) = webhooks::post(url) else {
        return Err(Failure::lasting("Webhooks may only reach public addresses."));
    };

    let body = delivery.message.to_string().into_bytes();
    let timestamp = laravel::now().timestamp().as_second();
    let mut request = request
        .header(
            "x-wirefleet-event",
            delivery.message["event"].as_str().unwrap_or_default(),
        )
        .header("x-wirefleet-delivery", delivery.id.to_string())
        .header("x-wirefleet-timestamp", timestamp.to_string())
        .timeout(WEBHOOK_TIMEOUT_SECONDS.seconds());
    if let Some(secret) = trigger.webhook_secret.as_ref() {
        request = request.header("x-wirefleet-signature", sign(secret, timestamp, &body));
    }

    match request.body(body, "application/json").ensure_successful().await {
        Ok(_) => Ok(()),
        Err(client::Error::Connection(error)) if error.is_timeout() => {
            Err(Failure::passing("The webhook didn't answer in time."))
        }
        Err(client::Error::Status(_)) => Err(Failure::passing("The webhook answered with an error.")),
        Err(_) => Err(Failure::passing("The webhook couldn't be reached.")),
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
