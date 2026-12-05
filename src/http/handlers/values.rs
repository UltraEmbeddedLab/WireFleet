use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use crate::actions::{pending_commands, record_values};
use crate::models::Device;

pub async fn index(Authenticated(mut device): Authenticated<Device>) -> laravel::Result<Json<Value>> {
    let pending = pending_commands(&device).await?;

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
