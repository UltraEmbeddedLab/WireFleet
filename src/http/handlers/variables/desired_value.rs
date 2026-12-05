use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use laravel::task;
use laravel::validation::invalid;
use serde_json::Map;

use crate::models::{Device, DevicePolicy, User, Variable};
use crate::mqtt::Commands;

#[laravel::input]
#[validate(authenticated)]
pub struct DesiredValue {
    value: serde_json::Value,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    commands: Inject<Commands>,
    mut variable: Variable,
    Valid(input): Valid<DesiredValue>,
) -> laravel::Result<Redirect> {
    let device = Device::find_or_fail(variable.device_id).await?;
    user.authorize(DevicePolicy::update, &device).await?;

    if !variable.is_writable() {
        invalid!(value => "This variable is read only.");
    }
    if !variable.value_type.accepts(&input.value) {
        invalid!(value => format!("Expected a {} value.", variable.value_type.label()));
    }

    update!(variable {
        desired_value: Some(input.value.clone()),
        desired_value_at: Some(laravel::now().timestamp()),
    })
    .await?;

    let command = Map::from_iter([(variable.key.clone(), input.value)]);
    task::background(async move {
        commands.send(device.id, command).await;
        Ok(())
    })?;

    Ok(Redirect::back())
}
