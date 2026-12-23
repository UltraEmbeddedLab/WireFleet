use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{User, Widget, Workspace, WorkspaceRole};

#[model]
pub struct Dashboard {
    pub id: u64,
    pub workspace_id: u64,
    pub name: String,
    /// The secret in the link that shows the dashboard to anyone, while it's shared.
    #[serde(skip)]
    pub share_token: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
    #[has_many]
    pub widgets: HasMany<Widget>,
}

pub struct DashboardPolicy;

#[policy]
impl DashboardPolicy {
    pub async fn view(user: &User, dashboard: &Dashboard) -> laravel::Result<Access> {
        Ok(WorkspaceRole::member_access(
            user.role_in(dashboard.workspace_id).await?,
        ))
    }

    pub async fn update(user: &User, dashboard: &Dashboard) -> laravel::Result<Access> {
        Ok(WorkspaceRole::manager_access(
            user.role_in(dashboard.workspace_id).await?,
        ))
    }

    pub async fn delete(user: &User, dashboard: &Dashboard) -> laravel::Result<Access> {
        Ok(WorkspaceRole::manager_access(
            user.role_in(dashboard.workspace_id).await?,
        ))
    }
}

#[factory(Dashboard)]
pub struct DashboardFactory;

impl DashboardFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Dashboard> {
        create!(Dashboard {
            workspace: Workspace::factory(),
            name: fake.words(2),
        })
    }
}
