use laravel::auth::{Access, policy};
use laravel::model::{BelongsToMany, Faker, HasMany, IntoCreate, create, factory, join_row, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Device, User};

#[model]
pub struct Workspace {
    pub id: u64,
    pub name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to_many]
    pub members: BelongsToMany<User, Membership>,
    #[has_many]
    pub devices: HasMany<Device>,
}

#[join_row(table = "user_workspace")]
pub struct Membership {
    pub role: WorkspaceRole,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceRole {
    Owner,
    Admin,
    Member,
}

impl WorkspaceRole {
    pub fn can_manage_devices(self) -> bool {
        matches!(self, WorkspaceRole::Owner | WorkspaceRole::Admin)
    }
}

pub struct WorkspacePolicy;

#[policy]
impl WorkspacePolicy {
    pub async fn view(user: &User, workspace: &Workspace) -> laravel::Result<Access> {
        let role = user.role_in(workspace.id).await?;

        Ok(match role {
            Some(_) => Access::allow(),
            None => Access::deny_as_not_found(),
        })
    }

    pub async fn manage_devices(user: &User, workspace: &Workspace) -> laravel::Result<Access> {
        let role = user.role_in(workspace.id).await?;

        Ok(match role {
            Some(role) if role.can_manage_devices() => Access::allow(),
            Some(_) => Access::deny("Only workspace owners and admins can manage devices."),
            None => Access::deny_as_not_found(),
        })
    }
}

#[factory(Workspace)]
pub struct WorkspaceFactory;

impl WorkspaceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Workspace> {
        create!(Workspace { name: fake.company() })
    }
}
