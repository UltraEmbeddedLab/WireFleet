//! Readings older than a workspace keeps them are deleted every hour by the web server, so a
//! device reporting every few seconds doesn't fill the database. A workspace without a limit keeps
//! its readings forever.

use laravel::ai;
use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use tracing::info;

use crate::models::{AuditEntry, DeliveryStatus, Device, Invitation, Reading, Variable, Workspace};

/// The limits a workspace may choose, in days.
pub const RETENTION_DAYS: [i32; 5] = [7, 30, 90, 365, 730];

/// How long the assistant's conversations are kept after their last message.
const CONVERSATION_DAYS: i64 = 90;

/// How long alarms are kept after they cleared, and how many of a device. A value that keeps crossing
/// a trigger's threshold raises one each time.
const ALARM_DAYS: i64 = 365;
const ALARMS_PER_DEVICE: i64 = 1000;

/// How long the audit log goes back.
const AUDIT_DAYS: i64 = 365;

/// How long managers still see invitations that expired, to send them again.
const EXPIRED_INVITATION_DAYS: i64 = 30;

/// Deletes the readings each workspace no longer keeps, old alarms, audit entries and invitations,
/// and old conversations with the assistant.
pub async fn tick() -> laravel::Result<()> {
    ai::prune_conversations((24 * CONVERSATION_DAYS).hours()).await?;
    prune_alarms().await?;
    AuditEntry::query()
        .filter(AuditEntry::created_at.lt(laravel::now().timestamp() - (24 * AUDIT_DAYS).hours()))
        .delete()
        .await?;

    Invitation::query()
        .filter(Invitation::expires_at.lt(laravel::now().timestamp() - (24 * EXPIRED_INVITATION_DAYS).hours()))
        .delete()
        .await?;

    let workspaces = Workspace::query()
        .filter(Workspace::retention_days.is_not_null())
        .get()
        .await?;
    let now = laravel::now().timestamp();

    for workspace in &workspaces {
        let Some(days) = workspace.retention_days else {
            continue;
        };
        let device_ids: Vec<Uuid> = workspace
            .devices()
            .get()
            .await?
            .iter()
            .map(|device: &Device| device.id)
            .collect();
        if device_ids.is_empty() {
            continue;
        }

        let cutoff = now - (24 * i64::from(days)).hours();
        let deleted = Reading::query()
            .filter(Reading::recorded_at.lt(cutoff))
            .has_where(Reading::variable, Variable::device_id.is_in(device_ids))
            .delete()
            .await?;
        if deleted > 0 {
            info!(workspace = workspace.id, deleted, days, "deleted old readings");
        }
    }

    Ok(())
}

/// Deletes the oldest alarms, except those whose alerts are still on their way.
async fn prune_alarms() -> laravel::Result<()> {
    let cutoff = laravel::now().timestamp() - (24 * ALARM_DAYS).hours();
    let pending = DeliveryStatus::Pending;
    db::query!(
        "DELETE FROM alarms
         WHERE (
                cleared_at < {cutoff}
                OR id IN (
                    SELECT id FROM (
                        SELECT id, row_number() OVER (PARTITION BY device_id ORDER BY id DESC) AS position
                        FROM alarms
                        WHERE cleared_at IS NOT NULL
                    ) AS cleared
                    WHERE position > {ALARMS_PER_DEVICE}
                )
            )
            AND NOT EXISTS (
                SELECT 1 FROM alarm_deliveries AS delivery
                WHERE delivery.alarm_id = alarms.id AND delivery.status = {pending}
            )"
    )
    .delete()
    .await?;

    Ok(())
}
