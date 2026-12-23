use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::ValidatesRequest;

use crate::http::handlers::workspaces;
use crate::models::{Action, DevicePolicy, Schedule, User};

#[laravel::input]
pub struct Activation {
    enabled: bool,
}

impl ValidatesRequest for Activation {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        let Some(user) = request.user::<User>().await? else {
            return Ok(false);
        };
        let schedule: Schedule = request.model("schedule").await?;
        let device = workspaces::schedules::device_of(&schedule).await?;
        user.authorize(DevicePolicy::update, &device).await?;

        Ok(true)
    }
}

/// Pauses a schedule, or starts it again. A started schedule waits for its next time, rather than
/// sending what it missed while paused.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut schedule: Schedule,
    Valid(input): Valid<Activation>,
) -> laravel::Result<Redirect> {
    let device = workspaces::schedules::device_of(&schedule).await?;
    update!(schedule {
        enabled: input.enabled,
        last_run_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let action = match schedule.enabled {
        true => Action::ScheduleResumed,
        false => Action::SchedulePaused,
    };
    workspaces::schedules::record(&user, action, &schedule).await?;

    Ok(redirect!(workspaces::schedules::index, device.workspace_id))
}
