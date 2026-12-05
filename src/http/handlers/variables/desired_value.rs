use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::Map;

use crate::live;
use crate::models::{Device, DevicePolicy, User, Variable};
use crate::mqtt::Server;

#[laravel::input]
#[validate(authenticated)]
pub struct DesiredValue {
    value: serde_json::Value,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mqtt: Inject<Server>,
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

    mqtt.send(device.id, Map::from_iter([(variable.key.clone(), input.value)]));
    live::device_changed(&device).await;

    Ok(Redirect::back())
}
