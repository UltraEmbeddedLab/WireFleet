use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{ApiKey, Template};

/// The workspace's templates, for the `template_id` of a new device.
pub async fn index(Authenticated(key): Authenticated<ApiKey>) -> laravel::Result<Json<Value>> {
    let templates = Template::query()
        .filter(Template::workspace_id.eq(key.workspace_id))
        .order_by(Template::name.asc())
        .get()
        .await?;
    let templates: Vec<Value> = templates
        .into_iter()
        .map(|template| json!({ "id": template.id, "name": template.name }))
        .collect();

    Ok(Json(json!({ "data": templates })))
}
