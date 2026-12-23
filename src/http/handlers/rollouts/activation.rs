use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::handlers::workspaces;
use crate::models::{Action, Rollout, RolloutPolicy, User};
use crate::{audit, rollouts};

#[laravel::input]
#[validate(authorize(RolloutPolicy::update, route("rollout")))]
pub struct Activation {
    enabled: bool,
}

/// Pauses a rollout, or lets it go on.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    rollout: Rollout,
    Valid(input): Valid<Activation>,
) -> laravel::Result<Redirect> {
    let (changed, action) = match input.enabled {
        true => (rollouts::resume(&rollout).await?, Action::RolloutResumed),
        false => (rollouts::pause(&rollout).await?, Action::RolloutPaused),
    };
    if changed {
        audit::record(&user, rollout.workspace_id, action, &rollout.version, "").await?;
    }

    Ok(redirect!(workspaces::rollouts::show, &rollout))
}
