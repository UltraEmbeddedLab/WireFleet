use laravel::auth::Authenticated;
use laravel::model::create;
use laravel::prelude::*;

use crate::http::handlers::workspaces;
use crate::models::{Device, DevicePolicy, Permission, User, ValueType, Variable};

#[laravel::input]
#[validate(authorize(DevicePolicy::update, route("device")))]
pub struct NewVariable {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(
        required,
        max_length(64),
        regex(r"\A[a-z][a-z0-9_]*\z"),
        unique(Variable::key, filter = Variable::device_id.eq(route::<Device>("device"))),
    )]
    key: String,
    value_type: ValueType,
    permission: Permission,
    #[validate(max_length(32))]
    unit: Option<String>,
}

pub async fn store(device: Device, Valid(input): Valid<NewVariable>) -> laravel::Result<Redirect> {
    create!(device.variables() {
        name: &input.name,
        key: &input.key,
        value_type: input.value_type,
        permission: input.permission,
        unit: input.unit,
    })
    .await?;

    Ok(redirect!(workspaces::devices::show, &device))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, variable: Variable) -> laravel::Result<Redirect> {
    let device = Device::find_or_fail(variable.device_id).await?;
    user.authorize(DevicePolicy::update, &device).await?;

    variable.delete().await?;

    Ok(redirect!(workspaces::devices::show, &device))
}
