use laravel::auth::Authenticated;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::{Deserialize, Serialize};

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

    let mut alarms = Alarm::query().filter(Alarm::workspace_id.eq(workspace.id));
    if filters.show == Show::Active {
        alarms = alarms.filter(Alarm::cleared_at.is_null());
    }
    if let Some(device) = filters.device {
        alarms = alarms.filter(Alarm::device_id.eq(device));
    }
    let alarms = alarms
        .with((Alarm::device, Alarm::acknowledged_by, Alarm::deliveries))
        .order_by(Alarm::started_at.desc())
        .order_by(Alarm::id.desc())
        .paginate(ALARMS_PER_PAGE)
        .await?
        .appends(&filters)
        .map(Row::from);
    // Alarms clear while someone looks at the last page...
    if alarms.current_page() > alarms.last_page() {
        return Ok(Redirect::to(alarms.url(alarms.last_page())).into_response());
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
