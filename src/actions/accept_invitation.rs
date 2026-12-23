use laravel::db;
use laravel::model::joined;

use crate::audit;
use crate::models::{Action, Invitation, Membership, User, Workspace};

/// Makes a user a member of the workspace an invitation is for, and returns the workspace. An
/// invitation works once, but one that a member opens stays for whom it was meant.
pub async fn accept_invitation(user: &User, token: &str) -> laravel::Result<Option<Workspace>> {
    db::transaction(async |_| {
        // Two people may open the link at the same moment...
        Invitation::query()
            .filter(Invitation::token_hash.eq(Invitation::hash(token)))
            .lock_for_update()
            .first()
            .await?;
        let Some(invitation) = Invitation::find_by_token(token).await? else {
            return Ok(None);
        };
        let workspace = Workspace::clone(&invitation.workspace);
        if user.role_in(workspace.id).await?.is_some() {
            return Ok(Some(workspace));
        }

        let role = invitation.role;
        workspace.members().attach((user, joined!(Membership { role }))).await?;
        let details = format!("{}, as {}", invitation.email, role.label());
        invitation.delete().await?;
        audit::record(user, workspace.id, Action::InvitationAccepted, &user.name, &details).await?;

        Ok(Some(workspace))
    })
    .await
}
