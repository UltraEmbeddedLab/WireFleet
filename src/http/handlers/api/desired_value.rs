use laravel::auth::Authenticated;
use laravel::http::StatusCode;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::send_command;
use crate::audit;
use crate::http::handlers::api::devices::VariableResource;
use crate::models::{Action, ApiKey, ApiPolicy, Device, Variable};

#[laravel::input]
#[validate(authorize(ApiPolicy::control, route("device")))]
pub struct DesiredValue {
    value: serde_json::Value,
}

/// Sends a command. It is accepted, not applied: a device that is offline gets it when it connects.
pub async fn update(
    Authenticated(key): Authenticated<ApiKey>,
    device: Device,
    variable: Variable,
    Valid(input): Valid<DesiredValue>,
) -> laravel::Result<(StatusCode, Json<VariableResource>)> {
    if let Some(problem) = variable.refusal_of(&input.value) {
        invalid!(value => problem);
    }

    let variable_id = variable.id;
    let (subject, details) = (variable.name_on(&device), variable.with_unit(&input.value));
    send_command(variable, &device, input.value).await?;
    audit::record(&key, device.workspace_id, Action::CommandSent, &subject, &details).await?;
    let variable = Variable::find_or_fail(variable_id).await?;

    Ok((StatusCode::ACCEPTED, Json(variable.into())))
}
