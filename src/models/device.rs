use laravel::auth::{Access, Authenticatable, policy};
use laravel::hash::PasswordHash;
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::str::{self, Uuid};
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::models::{User, Variable, Workspace};

#[model]
pub struct Device {
    pub id: Uuid,
    pub workspace_id: u64,
    pub name: String,
    #[serde(skip)]
    pub token_hash: String,
    pub last_seen_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
    #[has_many]
    pub variables: HasMany<Variable>,
}

impl Authenticatable for Device {
    type Id = Uuid;

    fn auth_id(&self) -> Uuid {
        self.id
    }

    fn auth_password(&self) -> Option<&PasswordHash> {
        None
    }

    fn remember_token(&self) -> Option<&str> {
        None
    }
}

impl Device {
    // Prefixed so leaked tokens are easy to spot in logs and secret scanners...
    pub fn generate_token() -> String {
        format!("wfd_{}", str::random(40))
    }

    pub fn hash_token(token: &str) -> String {
        hex::encode(Sha256::digest(token))
    }

    pub async fn find_by_token(token: &str) -> laravel::Result<Option<Device>> {
        Device::first_where(Device::token_hash.eq(Device::hash_token(token))).await
    }
}

pub struct DevicePolicy;

#[policy]
impl DevicePolicy {
    pub async fn view(user: &User, device: &Device) -> laravel::Result<Access> {
        let role = user.role_in(device.workspace_id).await?;

        Ok(match role {
            Some(_) => Access::allow(),
            None => Access::deny_as_not_found(),
        })
    }

    pub async fn update(user: &User, device: &Device) -> laravel::Result<Access> {
        Self::manage(user, device).await
    }

    pub async fn delete(user: &User, device: &Device) -> laravel::Result<Access> {
        Self::manage(user, device).await
    }
}

impl DevicePolicy {
    async fn manage(user: &User, device: &Device) -> laravel::Result<Access> {
        let role = user.role_in(device.workspace_id).await?;

        Ok(match role {
            Some(role) if role.can_manage_devices() => Access::allow(),
            Some(_) => Access::deny("Only workspace owners and admins can manage devices."),
            None => Access::deny_as_not_found(),
        })
    }
}

#[factory(Device)]
pub struct DeviceFactory;

impl DeviceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Device> {
        create!(Device {
            workspace: Workspace::factory(),
            name: fake.word(),
            token_hash: Device::hash_token(&Device::generate_token()),
        })
    }
}
