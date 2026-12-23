//! Readings older than a workspace keeps them are deleted every hour by the web server, so a
//! device reporting every few seconds doesn't fill the database. A workspace without a limit keeps
//! its readings forever.

use laravel::ai;
use laravel::prelude::*;
use laravel::str::Uuid;
use tracing::info;

use crate::models::{Device, Reading, Variable, Workspace};

/// The limits a workspace may choose, in days.
pub const RETENTION_DAYS: [i32; 5] = [7, 30, 90, 365, 730];

/// How long the assistant's conversations are kept after their last message.
const CONVERSATION_DAYS: i64 = 90;

/// Deletes the readings each workspace no longer keeps, and old conversations with the assistant.
pub async fn tick() -> laravel::Result<()> {
    ai::prune_conversations((24 * CONVERSATION_DAYS).hours()).await?;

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
