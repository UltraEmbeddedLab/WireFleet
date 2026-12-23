use laravel::auth::{Access, policy};
use laravel::db;
use laravel::model::{BelongsToMany, Faker, HasMany, IntoCreate, Joined, create, factory, join_row, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Alarm, Dashboard, Device, Firmware, Template, User, Variable};

#[model]
pub struct Workspace {
    pub id: u64,
    pub name: String,
    /// How long the workspace keeps readings, in days; forever without a limit.
    pub retention_days: Option<i32>,
    /// Whether members may use the assistant, which sends what it looks up to an AI provider.
    #[default]
    pub assistant_enabled: bool,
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
    #[has_many]
    pub alarms: HasMany<Alarm>,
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

    /// The tags of the workspace's devices, each once.
    pub async fn device_tags(&self) -> laravel::Result<Vec<String>> {
        #[derive(db::FromRow)]
        struct Row {
            tag: String,
        }
        let id = i64::try_from(self.id)?;
        let rows: Vec<Row> = db::query!(
            "SELECT DISTINCT jsonb_array_elements_text(tags) AS tag FROM devices WHERE workspace_id = {id} ORDER BY tag"
        )
        .select_as()
        .await?;

        Ok(rows.into_iter().map(|row| row.tag).collect())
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

    /// Whether one of the workspace's members has this email address.
    pub async fn has_member_with_email(&self, email: &str) -> laravel::Result<bool> {
        let members = self.members().get().await?;

        Ok(members.iter().any(|member| member.email.eq_ignore_ascii_case(email)))
    }

    /// Whether the member is the workspace's only owner, whom it can't lose.
    pub async fn is_last_owner(&self, member: &Member) -> laravel::Result<bool> {
        if member.join.role != WorkspaceRole::Owner {
            return Ok(false);
        }
        let owners = self
            .members()
            .query()
            .filter(Membership::role.eq(WorkspaceRole::Owner))
            .count()
            .await?;

        Ok(owners == 1)
    }
}

/// A user of a workspace, with their role in it.
pub type Member = Joined<User, Membership>;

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
    pub fn label(self) -> &'static str {
        match self {
            WorkspaceRole::Owner => "owner",
            WorkspaceRole::Admin => "admin",
            WorkspaceRole::Member => "member",
        }
    }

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

    /// Whether someone with this role may give a member `role`, or change or remove a member who
    /// has it: owners may for every role, admins for every role but owner.
    pub fn can_assign(self, role: WorkspaceRole) -> bool {
        match self {
            WorkspaceRole::Owner => true,
            WorkspaceRole::Admin => role != WorkspaceRole::Owner,
            WorkspaceRole::Member => false,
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

/// Owners manage every member and admins every member but owners; anyone may leave. A workspace
/// always keeps at least one owner.
pub struct MemberPolicy;

#[policy]
impl MemberPolicy {
    /// Giving someone a role, when adding them or changing theirs.
    pub async fn assign(user: &User, workspace: &Workspace, role: &WorkspaceRole) -> laravel::Result<Access> {
        Ok(Self::assigning(user.role_in(workspace.id).await?, *role))
    }

    pub async fn update(user: &User, workspace: &Workspace, member: &Member) -> laravel::Result<Access> {
        Self::changing(user, workspace, member).await
    }

    pub async fn delete(user: &User, workspace: &Workspace, member: &Member) -> laravel::Result<Access> {
        if member.id == user.id {
            return Self::keeping_an_owner(workspace, member).await;
        }
        Self::changing(user, workspace, member).await
    }
}

impl MemberPolicy {
    pub(super) fn assigning(own: Option<WorkspaceRole>, role: WorkspaceRole) -> Access {
        match own {
            None => Access::deny_as_not_found(),
            Some(own) if !own.can_manage() => Access::deny("Only workspace owners and admins can do this."),
            Some(own) if !own.can_assign(role) => Access::deny("Only workspace owners can manage owners."),
            Some(_) => Access::allow(),
        }
    }

    async fn changing(user: &User, workspace: &Workspace, member: &Member) -> laravel::Result<Access> {
        let access = Self::assigning(user.role_in(workspace.id).await?, member.join.role);
        if !access.allowed() {
            return Ok(access);
        }
        Self::keeping_an_owner(workspace, member).await
    }

    async fn keeping_an_owner(workspace: &Workspace, member: &Member) -> laravel::Result<Access> {
        if workspace.is_last_owner(member).await? {
            return Ok(Access::deny(
                "A workspace needs an owner: make someone else an owner first.",
            ));
        }
        Ok(Access::allow())
    }
}

#[factory(Workspace)]
pub struct WorkspaceFactory;

impl WorkspaceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Workspace> {
        create!(Workspace { name: fake.company() })
    }
}
