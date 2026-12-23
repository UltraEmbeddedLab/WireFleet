use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::http::handlers::workspaces;
use crate::models::{Device, DevicePolicy, Permission, Trigger, User, ValueType, Variable};
use crate::{alarms, live};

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

/// What can change about a variable. Its key and type stay: the firmware sends the key, and the
/// readings already stored have the type.
#[laravel::input]
#[validate(authenticated)]
pub struct VariableChanges {
    #[validate(required, max_length(255))]
    name: String,
    permission: Permission,
    #[validate(max_length(32))]
    unit: Option<String>,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut variable: Variable,
    Valid(input): Valid<VariableChanges>,
) -> laravel::Result<Redirect> {
    let device = Device::find_or_fail(variable.device_id).await?;
    user.authorize(DevicePolicy::update, &device).await?;

    // A read only variable takes no commands, so one still waiting would never be applied...
    let writable = input.permission == Permission::ReadWrite;
    update!(variable {
        name: input.name,
        permission: input.permission,
        unit: input.unit,
        desired_value: variable.desired_value.clone().filter(|_| writable),
        desired_value_at: variable.desired_value_at.filter(|_| writable),
    })
    .await?;
    live::device_changed(&device).await;

    Ok(redirect!(workspaces::devices::show, &device))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, variable: Variable) -> laravel::Result<Redirect> {
    let device = Device::find_or_fail(variable.device_id).await?;
    user.authorize(DevicePolicy::update, &device).await?;

    // The variable's triggers go with it, and so must the alarms they raised...
    let triggers = Trigger::query()
        .filter(Trigger::variable_id.eq(variable.id))
        .get()
        .await?;
    db::transaction(async |_| {
        alarms::end(triggers.iter().map(|trigger| trigger.id).collect()).await?;
        variable.delete().await?;
        Ok(())
    })
    .await?;
    live::device_changed(&device).await;

    Ok(redirect!(workspaces::devices::show, &device))
}
