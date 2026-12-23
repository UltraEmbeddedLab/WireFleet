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
}

impl Invitation {
    pub const VALID_DAYS: i64 = 7;

    pub fn generate_token() -> String {
        str::random(40)
    }

    pub fn hash(token: &str) -> String {
        hex::encode(Sha256::digest(token))
    }

    /// The invitation a link is for, with its workspace, unless it expired.
    pub async fn find_by_token(token: &str) -> laravel::Result<Option<Invitation>> {
        Invitation::query()
            .filter(Invitation::token_hash.eq(Invitation::hash(token)))
            .filter(Invitation::expires_at.gt(laravel::now().timestamp()))
            .with(Invitation::workspace)
            .first()
            .await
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
