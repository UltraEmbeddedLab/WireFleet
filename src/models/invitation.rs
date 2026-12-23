use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, model};
use laravel::str;
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::models::{MemberPolicy, User, Workspace, WorkspaceRole};

/// Lets whoever has its link join a workspace, once.
#[model]
pub struct Invitation {
    pub id: u64,
    pub workspace_id: u64,
    #[serde(skip)]
    pub invited_by_id: u64,
    pub email: String,
    pub role: WorkspaceRole,
    #[serde(skip)]
    pub token_hash: String,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    #[serde(skip)]
    pub workspace: BelongsTo<Workspace>,
    #[belongs_to]
    #[serde(skip)]
    pub invited_by: BelongsTo<User>,
}

impl Invitation {
    pub const VALID_DAYS: i64 = 7;

    pub fn generate_token() -> String {
        str::random(40)
    }

    pub fn hash(token: &str) -> String {
        hex::encode(Sha256::digest(token))
    }

    /// The invitation a link is for, with its workspace, while it works.
    pub async fn find_by_token(token: &str) -> laravel::Result<Option<Invitation>> {
        let found = Invitation::query()
            .filter(Invitation::token_hash.eq(Invitation::hash(token)))
            .with((Invitation::workspace, Invitation::invited_by))
            .first()
            .await?;

        match found {
            Some(invitation) if invitation.works().await? => Ok(Some(invitation)),
            _ => Ok(None),
        }
    }

    /// Whether the link still lets someone in. It stops when whoever sent it may no longer give the
    /// role, so nobody comes back with an invitation they sent themselves.
    pub async fn works(&self) -> laravel::Result<bool> {
        if self.expires_at <= laravel::now().timestamp() {
            return Ok(false);
        }
        let role = self.invited_by.role_in(self.workspace_id).await?;

        Ok(role.is_some_and(|role| role.can_assign(self.role)))
    }
}

pub struct InvitationPolicy;

#[policy]
impl InvitationPolicy {
    /// Whoever may give the role may also withdraw it.
    pub async fn delete(user: &User, invitation: &Invitation) -> laravel::Result<Access> {
        let role = user.role_in(invitation.workspace_id).await?;

        Ok(MemberPolicy::assigning(role, invitation.role))
    }
}
