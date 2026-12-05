use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use crate::actions::record_values;
use crate::models::Device;

pub async fn store(Authenticated(device): Authenticated<Device>, request: Request) -> laravel::Result<Json<Value>> {
    let values: Map<String, Value> = request.json()?;

    let accepted = record_values(device, values).await?;

    Ok(Json(json!({ "accepted": accepted })))
}
