use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{Device, Permission, User, ValueType, Variable, Workspace, WorkspaceRole};

/// The variables of a kind of device, such as a greenhouse sensor, so a fleet of identical boards
/// gets them without setting each one up.
#[model]
pub struct Template {
    pub id: u64,
    pub workspace_id: u64,
    pub name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
    #[has_many]
    pub variables: HasMany<TemplateVariable>,
}

#[model]
pub struct TemplateVariable {
    pub id: u64,
    pub template_id: u64,
    pub name: String,
    pub key: String,
    pub value_type: ValueType,
    pub permission: Permission,
    pub unit: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub template: BelongsTo<Template>,
}

impl TemplateVariable {
    /// Gives a device this variable, unless it already has one with the same key. Returns whether it
    /// did.
    pub async fn add_to(&self, device: &Device) -> laravel::Result<bool> {
        let exists = device.variables().filter(Variable::key.eq(&self.key)).count().await? > 0;
        if !exists {
            create!(device.variables() {
                name: &self.name,
                key: &self.key,
                value_type: self.value_type,
                permission: self.permission,
                unit: self.unit.clone(),
            })
            .await?;
        }

        Ok(!exists)
    }
}

pub struct TemplatePolicy;

#[policy]
impl TemplatePolicy {
    pub async fn update(user: &User, template: &Template) -> laravel::Result<Access> {
        Ok(WorkspaceRole::manager_access(
            user.role_in(template.workspace_id).await?,
        ))
    }
}

#[factory(Template)]
pub struct TemplateFactory;

impl TemplateFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Template> {
        create!(Template {
            workspace: Workspace::factory(),
            name: fake.word(),
        })
    }
}
