use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, HasMany, model};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::{Device, Severity, User, WorkspaceRole};

/// One time a trigger's condition held: from when it started until it cleared.
#[model]
pub struct Alarm {
    pub id: u64,
    pub workspace_id: u64,
    pub device_id: Uuid,
    /// The trigger that raised the alarm, unless it was removed since.
    pub trigger_id: Option<u64>,
    #[default]
    pub severity: Severity,
    pub title: String,
    /// The value that raised the alarm; a device that went offline has none.
    pub value: Option<Value>,
    pub started_at: Timestamp,
    pub cleared_at: Option<Timestamp>,
    pub acknowledged_at: Option<Timestamp>,
    pub acknowledged_by_id: Option<u64>,

    #[belongs_to]
    pub device: BelongsTo<Device>,
    /// Not for pages, which show only the name: whoever it was may have left the workspace.
    #[belongs_to]
    #[serde(skip)]
    pub acknowledged_by: BelongsTo<Option<User>>,
    #[has_many]
    pub deliveries: HasMany<AlarmDelivery>,
}

/// An alert about an alarm, for one receiver. It is stored together with the alarm and sent until
/// the receiver took it, so neither a restart nor a receiver that is down loses it.
#[model]
pub struct AlarmDelivery {
    pub id: u64,
    pub alarm_id: u64,
    pub channel: Channel,
    /// What the alert says: the body of a webhook, which emails are written from too.
    #[serde(skip)]
    pub message: Value,
    pub status: DeliveryStatus,
    pub attempts: i32,
    pub next_attempt_at: Timestamp,
    /// Why the last attempt failed.
    pub last_error: Option<String>,
    pub sent_at: Option<Timestamp>,

    #[belongs_to]
    pub alarm: BelongsTo<Alarm>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Email,
    Webhook,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryStatus {
    Pending,
    Sent,
    Failed,
}

pub struct AlarmPolicy;

#[policy]
impl AlarmPolicy {
    /// Acknowledging tells the others that someone takes care of the alarm.
    pub async fn acknowledge(user: &User, alarm: &Alarm) -> laravel::Result<Access> {
        Ok(WorkspaceRole::manager_access(user.role_in(alarm.workspace_id).await?))
    }
}
