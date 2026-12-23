use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::ValidatesRequest;

use crate::http::handlers::workspaces;
use crate::models::Trigger;
use crate::{alarms, live};

#[laravel::input]
pub struct Activation {
    enabled: bool,
}

impl ValidatesRequest for Activation {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        workspaces::triggers::manages_trigger(request).await
    }
}

/// Pauses a trigger, or starts it again. A started trigger checks its condition anew, so it
/// alerts if the condition holds by then.
pub async fn update(mut trigger: Trigger, Valid(input): Valid<Activation>) -> laravel::Result<Redirect> {
    let workspace = workspaces::triggers::workspace_of(&trigger).await?;
    db::transaction(async |_| {
        alarms::end(vec![trigger.id]).await?;
        update!(trigger {
            enabled: input.enabled,
            firing: false,
        })
        .await?;
        Ok(())
    })
    .await?;
    live::announce(workspace.id, trigger.device_id).await;

    Ok(redirect!(workspaces::triggers::index, workspace.id))
}
