use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::live;
use crate::models::{Alarm, AlarmPolicy, Device, User};

/// Records who takes care of an alarm. The first one stays, when two people acknowledge at once.
pub async fn update(Authenticated(user): Authenticated<User>, alarm: Alarm) -> laravel::Result<Redirect> {
    user.authorize(AlarmPolicy::acknowledge, &alarm).await?;

    Alarm::query()
        .filter(Alarm::id.eq(alarm.id) & Alarm::acknowledged_at.is_null())
        .update()
        .acknowledged_at(Some(laravel::now().timestamp()))
        .acknowledged_by_id(Some(user.id))
        .await?;
    live::device_changed(&Device::find_or_fail(alarm.device_id).await?).await;

    Ok(Redirect::back())
}
