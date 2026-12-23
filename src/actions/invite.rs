use laravel::mail::{self, Mailable};
use laravel::model::create;
use laravel::prelude::*;
use laravel::time::ToSpan;
use tracing::warn;

use crate::audit;
use crate::http::handlers::invitations;
use crate::models::{Action, Invitation, User, Workspace, WorkspaceRole};

#[derive(Mailable)]
#[mail(subject = "{inviter} invited you to {workspace} on WireFleet")]
pub struct Invited {
    pub inviter: String,
    pub workspace: String,
    pub role: &'static str,
    pub days: i64,
    pub url: String,
}

/// An invitation's link, which can't be read again later: WireFleet keeps only its token's hash.
pub struct Link {
    pub url: String,
    /// Whether the mail server took the email with the link. The `log` mailer only writes it down.
    pub emailed: bool,
}

/// Emails someone a link to join a workspace. It replaces an earlier one for the same address.
pub async fn invite(inviter: &User, workspace: &Workspace, email: &str, role: WorkspaceRole) -> laravel::Result<Link> {
    let token = Invitation::generate_token();
    Invitation::update_or_create(
        Invitation::workspace_id.eq(workspace.id) & Invitation::email.eq(email),
        create!(Invitation {
            invited_by_id: inviter.id,
            role,
            token_hash: Invitation::hash(&token),
            expires_at: laravel::now().timestamp() + (24 * Invitation::VALID_DAYS).hours(),
            ..
        }),
    )
    .await?;
    let details = format!("As {}", role.label());
    audit::record(inviter, workspace.id, Action::InvitationSent, email, &details).await?;

    let url = route!(invitations::show, &token)?;
    let sent = mail::to(email)
        .send(Invited {
            inviter: inviter.name.clone(),
            workspace: workspace.name.clone(),
            role: match role {
                WorkspaceRole::Owner => "an owner",
                WorkspaceRole::Admin => "an admin",
                WorkspaceRole::Member => "a member",
            },
            days: Invitation::VALID_DAYS,
            url: url.clone(),
        })
        .await;
    if let Err(error) = &sent {
        warn!(workspace = workspace.id, %error, "could not send an invitation");
    }

    Ok(Link {
        url,
        emailed: sent.is_ok() && laravel::config().mail.default != "log",
    })
}
