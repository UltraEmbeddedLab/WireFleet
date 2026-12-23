use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, HasMany, model};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Device, User, WorkspaceRole};

/// Brings many devices of a workspace to a firmware, a few at a time.
#[model]
pub struct Rollout {
    pub id: u64,
    pub workspace_id: u64,
    /// The firmware, unless it was removed since.
    pub firmware_id: Option<u64>,
    pub version: String,
    /// The tag of the devices it is for, or every device without one.
    pub tag: Option<String>,
    /// How many devices update at the same time, once the first one succeeded.
    pub at_a_time: i32,
    /// After how many failures it pauses.
    pub pause_after: i32,
    /// The failures from before someone resumed it, which don't count anymore.
    #[default]
    pub forgiven: i32,
    pub state: RolloutState,
    pub ended_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub devices: HasMany<RolloutDevice>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RolloutState {
    Running,
    /// Devices that already started go on, but no other one starts.
    Paused,
    Finished,
    Canceled,
}

impl RolloutState {
    pub fn is_open(self) -> bool {
        matches!(self, RolloutState::Running | RolloutState::Paused)
    }
}

/// How a device fares in a rollout.
#[model]
pub struct RolloutDevice {
    pub id: u64,
    pub rollout_id: u64,
    pub device_id: Uuid,
    pub state: RolloutDeviceState,
    pub error: Option<String>,
    pub started_at: Option<Timestamp>,
    pub ended_at: Option<Timestamp>,

    #[belongs_to]
    pub rollout: BelongsTo<Rollout>,
    #[belongs_to]
    pub device: BelongsTo<Device>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RolloutDeviceState {
    /// For its turn, or for the device to connect.
    Waiting,
    Updating,
    Updated,
    Failed,
    /// Someone canceled the update, or picked another firmware for the device.
    Skipped,
}

pub struct RolloutPolicy;

#[policy]
impl RolloutPolicy {
    pub async fn view(user: &User, rollout: &Rollout) -> laravel::Result<Access> {
        Ok(WorkspaceRole::member_access(user.role_in(rollout.workspace_id).await?))
    }

    pub async fn update(user: &User, rollout: &Rollout) -> laravel::Result<Access> {
        Ok(WorkspaceRole::manager_access(user.role_in(rollout.workspace_id).await?))
    }
}
