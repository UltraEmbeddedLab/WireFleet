use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::send_command;
use crate::audit;
use crate::models::{Action, Device, DevicePolicy, User, Variable};

#[laravel::input]
#[validate(authenticated)]
pub struct DesiredValue {
    value: serde_json::Value,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    variable: Variable,
    Valid(input): Valid<DesiredValue>,
) -> laravel::Result<Redirect> {
    let device = Device::find_or_fail(variable.device_id).await?;
    user.authorize(DevicePolicy::update, &device).await?;

    if let Some(problem) = variable.refusal_of(&input.value) {
        invalid!(value => problem);
    }

    let (subject, details) = (variable.name_on(&device), variable.with_unit(&input.value));
    send_command(variable, &device, input.value).await?;
    audit::record(&user, device.workspace_id, Action::CommandSent, &subject, &details).await?;

    Ok(Redirect::back())
}
