use laravel::auth::Authenticated;
use laravel::db::Builder;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::{Deserialize, Serialize};

use crate::http::pagination;
use crate::models::{Alarm, Device, User, Workspace, WorkspacePolicy};

const ALARMS_PER_PAGE: u64 = 25;

/// How many alarms a device's page shows.
const LATEST_ALARMS: u64 = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Show {
    /// Alarms whose condition still holds.
    #[default]
    Active,
    All,
}

#[laravel::query]
#[derive(Serialize)]
pub struct Filters {
    #[default]
    show: Show,
    device: Option<Uuid>,
}

impl Filters {
    /// A workspace's alarms that match every filter, the latest first.
    pub fn shown(&self, workspace_id: u64) -> Builder<Alarm> {
        let mut alarms = Alarm::query().filter(Alarm::workspace_id.eq(workspace_id));
        if self.show == Show::Active {
            alarms = alarms.filter(Alarm::cleared_at.is_null());
        }
        if let Some(device) = self.device {
            alarms = alarms.filter(Alarm::device_id.eq(device));
        }

        alarms.order_by(Alarm::started_at.desc()).order_by(Alarm::id.desc())
    }
}

/// An alarm as pages list it.
#[derive(Serialize)]
pub struct Row {
    #[serde(flatten)]
    alarm: Alarm,
    acknowledged_by_name: Option<String>,
}

impl From<Alarm> for Row {
    fn from(alarm: Alarm) -> Self {
        Self {
            acknowledged_by_name: alarm.acknowledged_by.as_ref().map(|user| user.name.clone()),
            alarm,
        }
    }
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Query(filters): Query<Filters>,
) -> laravel::Result<Response> {
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    let alarms = filters
        .shown(workspace.id)
        .with((Alarm::device, Alarm::acknowledged_by, Alarm::deliveries))
        .paginate(ALARMS_PER_PAGE)
        .await?
        .appends(&filters)
        .map(Row::from);
    if let Some(redirect) = pagination::back_to_last(&alarms) {
        return Ok(redirect.into_response());
    }
    let devices = workspace.devices().order_by(Device::name.asc()).get().await?;
    let can_manage = user.can(WorkspacePolicy::manage, &workspace).await?;

    Ok(inertia::render(
        "alarms/Index",
        props! { workspace, alarms, devices, filters, "canManage" => can_manage },
    )
    .into_response())
}

/// The latest alarms of a device, for its page.
pub async fn latest_of(device: &Device) -> laravel::Result<Vec<Row>> {
    let alarms = Alarm::query()
        .filter(Alarm::device_id.eq(device.id))
        .with((Alarm::device, Alarm::acknowledged_by, Alarm::deliveries))
        .order_by(Alarm::started_at.desc())
        .order_by(Alarm::id.desc())
        .limit(LATEST_ALARMS)
        .get()
        .await?;

    Ok(alarms.into_iter().map(Row::from).collect())
}
