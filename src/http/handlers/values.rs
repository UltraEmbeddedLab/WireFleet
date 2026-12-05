use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use crate::actions::record_values;
use crate::models::{Device, Permission, Variable};

pub async fn index(Authenticated(mut device): Authenticated<Device>) -> laravel::Result<Json<Value>> {
    let variables = device
        .variables()
        .filter(Variable::permission.eq(Permission::ReadWrite))
        .get()
        .await?;

    let pending: Map<String, Value> = variables
        .iter()
        .filter_map(|variable| {
            variable
                .pending_value()
                .map(|value| (variable.key.clone(), value.clone()))
        })
        .collect();

    update!(device {
        last_seen_at: Some(laravel::now().timestamp())
    })
    .await?;

    Ok(Json(Value::Object(pending)))
}

pub async fn store(Authenticated(device): Authenticated<Device>, request: Request) -> laravel::Result<Json<Value>> {
    let values: Map<String, Value> = request.json()?;

    let accepted = record_values(device, values).await?;

    Ok(Json(json!({ "accepted": accepted })))
}
