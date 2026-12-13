use laravel::auth::{Access, policy};
use laravel::model::{BelongsToMany, Faker, HasMany, IntoCreate, create, factory, join_row, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Dashboard, Device, Firmware, Template, User, Variable};

#[model]
pub struct Workspace {
    pub id: u64,
    pub name: String,
    /// How long the workspace keeps readings, in days; forever without a limit.
    pub retention_days: Option<i32>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to_many]
    pub members: BelongsToMany<User, Membership>,
    #[has_many]
    pub devices: HasMany<Device>,
    #[has_many]
    pub dashboards: HasMany<Dashboard>,
    #[has_many]
    pub templates: HasMany<Template>,
    #[has_many]
    pub firmwares: HasMany<Firmware>,
}

impl Workspace {
    /// The variables of every device in the workspace, each with its device.
    pub async fn variables(&self) -> laravel::Result<Vec<Variable>> {
        Variable::query()
            .has_where(Variable::device, Device::workspace_id.eq(self.id))
            .with(Variable::device)
            .order_by(Variable::name.asc())
            .get()
            .await
    }

    /// A variable of one of the workspace's devices, with its device.
    pub async fn variable(&self, variable_id: u64) -> laravel::Result<Option<(Variable, Device)>> {
        let Some(variable) = Variable::find(variable_id).await? else {
            return Ok(None);
        };
        let device = Device::find(variable.device_id)
            .await?
            .filter(|device| device.workspace_id == self.id);

        Ok(device.map(|device| (variable, device)))
    }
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
    pub fn can_manage(self) -> bool {
        matches!(self, WorkspaceRole::Owner | WorkspaceRole::Admin)
    }

    pub fn member_access(role: Option<WorkspaceRole>) -> Access {
        match role {
            Some(_) => Access::allow(),
            None => Access::deny_as_not_found(),
        }
    }

    pub fn manager_access(role: Option<WorkspaceRole>) -> Access {
        match role {
            Some(role) if role.can_manage() => Access::allow(),
            Some(_) => Access::deny("Only workspace owners and admins can do this."),
            None => Access::deny_as_not_found(),
        }
    }

    pub fn owner_access(role: Option<WorkspaceRole>) -> Access {
        match role {
            Some(WorkspaceRole::Owner) => Access::allow(),
            Some(_) => Access::deny("Only workspace owners can do this."),
            None => Access::deny_as_not_found(),
        }
    }
}

pub struct WorkspacePolicy;

#[policy]
impl WorkspacePolicy {
    pub async fn view(user: &User, workspace: &Workspace) -> laravel::Result<Access> {
        Ok(WorkspaceRole::member_access(user.role_in(workspace.id).await?))
    }

    pub async fn manage(user: &User, workspace: &Workspace) -> laravel::Result<Access> {
        Ok(WorkspaceRole::manager_access(user.role_in(workspace.id).await?))
    }

    pub async fn delete(user: &User, workspace: &Workspace) -> laravel::Result<Access> {
        Ok(WorkspaceRole::owner_access(user.role_in(workspace.id).await?))
    }
}

#[factory(Workspace)]
pub struct WorkspaceFactory;

impl WorkspaceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Workspace> {
        create!(Workspace { name: fake.company() })
    }
}
