pub mod acceptance;

use laravel::auth::{Auth, Authenticated};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::audit;
use crate::http::handlers::workspaces::members;
use crate::models::{Action, Invitation, InvitationPolicy, User};

/// What someone sees who opens the link of an invitation. Guests create an account or log in first.
pub async fn show(auth: Auth<User>, Params(token): Params<String>) -> laravel::Result<Page> {
    let Some(invitation) = Invitation::find_by_token(&token).await? else {
        return Ok(expired());
    };
    let is_member = match auth.user().await? {
        Some(user) => user.role_in(invitation.workspace_id).await?.is_some(),
        None => false,
    };
    let workspace = invitation.workspace.name.clone();

    Ok(inertia::render(
        "invitations/Show",
        props! { invitation, workspace, token, "isMember" => is_member },
    ))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, invitation: Invitation) -> laravel::Result<Redirect> {
    user.authorize(InvitationPolicy::delete, &invitation).await?;

    let (workspace_id, email) = (invitation.workspace_id, invitation.email.clone());
    invitation.delete().await?;
    audit::record(&user, workspace_id, Action::InvitationWithdrawn, &email, "").await?;

    Ok(redirect!(members::index, workspace_id))
}

pub fn expired() -> Page {
    inertia::render("invitations/Expired", props! {})
}
