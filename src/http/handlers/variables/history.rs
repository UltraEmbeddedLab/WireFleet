use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::history::{History, Period, Summary};
use crate::models::{Device, DevicePolicy, Reading, User, Variable, Workspace};

/// How many of the newest readings the page lists.
const LATEST_READINGS: u64 = 50;

#[laravel::query]
pub struct Filters {
    #[default]
    period: Period,
}

/// What a variable reported over a period: a chart for numbers, and the newest readings.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    variable: Variable,
    Query(filters): Query<Filters>,
) -> laravel::Result<Page> {
    let device = Device::find_or_fail(variable.device_id).await?;
    user.authorize(DevicePolicy::view, &device).await?;

    let workspace = Workspace::find_or_fail(device.workspace_id).await?;
    let period = filters.period;
    let mut history = History::of(&[variable.id], period).await?;
    let steps = history.series.remove(&variable.id).unwrap_or_default();
    let summary = Summary::of(&steps);
    history.series.insert(variable.id, steps);
    let readings = Reading::query()
        .filter(Reading::variable_id.eq(variable.id) & Reading::recorded_at.ge(period.start()))
        .order_by(Reading::recorded_at.desc())
        .limit(LATEST_READINGS)
        .get()
        .await?;

    Ok(inertia::render(
        "variables/History",
        props! { workspace, device, variable, history, summary, readings },
    ))
}
