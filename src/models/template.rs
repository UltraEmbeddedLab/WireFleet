use laravel::auth::{Access, policy};
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde_json::Value;

use super::trigger::serialize_host;
use crate::models::{Condition, Device, Permission, Severity, User, ValueType, Variable, Workspace, WorkspaceRole};

/// The variables and triggers of a kind of device, such as a greenhouse sensor, so a fleet of
/// identical boards gets them without setting each one up.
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
    #[has_many]
    pub triggers: HasMany<TemplateTrigger>,
}

impl Template {
    /// Locks the template for the current transaction, so a device that is just added gets each of
    /// its triggers once.
    pub async fn lock(&self) -> laravel::Result<()> {
        Self::query()
            .filter(Self::id.eq(self.id))
            .lock_for_update()
            .first()
            .await?;

        Ok(())
    }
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

/// A trigger that every device made from the template gets a copy of. See `template_triggers`.
#[model]
pub struct TemplateTrigger {
    pub id: u64,
    pub template_id: u64,
    pub template_variable_id: Option<u64>,
    pub condition: Condition,
    #[default]
    pub severity: Severity,
    pub threshold: Option<Value>,
    pub clear_threshold: Option<Value>,
    pub hold_minutes: Option<i32>,
    pub offline_minutes: Option<i32>,
    pub email: Option<String>,
    #[serde(rename(serialize = "webhook_host"), serialize_with = "serialize_host")]
    pub webhook_url: Option<String>,
    /// Signs the webhook requests of all copies, so one receiver can check a whole fleet's.
    #[serde(skip)]
    pub webhook_secret: Option<Encrypted<String>>,
    pub alert_on_clear: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub template: BelongsTo<Template>,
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
