//! Schedules send commands to devices at a time of day, such as switching a relay on at 08:00 on
//! weekdays. The web server checks them every minute. A command the server missed while it was
//! down goes out when it's back, unless it's more than an hour late.

use laravel::prelude::*;
use laravel::time::Timestamp;
use tracing::error;

use crate::actions::send_command;
use crate::models::{Device, Schedule, Variable};

/// How late a missed command may still go out.
const GRACE_MINUTES: i64 = 60;

/// Sends the commands of the schedules that are due.
pub async fn tick() -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let schedules = Schedule::query().filter(Schedule::enabled.eq(true)).get().await?;

    for schedule in &schedules {
        let Some(due) = schedule.last_due(now)? else {
            continue;
        };
        // A new schedule waits for its next time rather than catching up on one before it existed...
        let pending = schedule.last_run_at.is_none_or(|ran| ran < due) && schedule.created_at <= due;
        if !pending || due < now - GRACE_MINUTES.minutes() || !claim(schedule, now).await? {
            continue;
        }
        if let Err(error) = run(schedule).await {
            error!(schedule = schedule.id, %error, "failed to send a scheduled command");
        }
    }

    Ok(())
}

/// Records that the schedule ran, unless another check did first.
async fn claim(schedule: &Schedule, now: Timestamp) -> laravel::Result<bool> {
    let claimed = Schedule::query()
        .filter(Schedule::id.eq(schedule.id) & Schedule::last_run_at.eq(schedule.last_run_at))
        .update()
        .last_run_at(Some(now))
        .await?;

    Ok(claimed == 1)
}

async fn run(schedule: &Schedule) -> laravel::Result<()> {
    let variable = Variable::find_or_fail(schedule.variable_id).await?;
    // A variable made read only since takes no commands...
    if !variable.is_writable() {
        return Ok(());
    }
    let device = Device::find_or_fail(variable.device_id).await?;

    send_command(variable, &device, schedule.value.clone()).await
}
