use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;

use crate::actions::accept_invitation;
use crate::http::handlers::invitations;
use crate::http::handlers::workspaces::devices;
use crate::models::User;

/// Where guests who have an account go: they log in first, and come back to the invitation.
pub async fn create(Params(token): Params<String>) -> laravel::Result<Redirect> {
    Ok(redirect!(invitations::show, token))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(token): Params<String>,
) -> laravel::Result<Response> {
    let Some(workspace) = accept_invitation(&user, &token).await? else {
        return Ok(invitations::expired().into_response());
    };
    inertia::flash("toast", format!("You joined {}.", workspace.name))?;

    Ok(redirect!(devices::index, workspace.id).into_response())
}
