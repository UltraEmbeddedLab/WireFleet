use laravel::auth::{Access, Authenticatable, policy};
use laravel::hash::PasswordHash;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::str;
use laravel::time::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::models::{Device, User, Workspace, WorkspaceRole};

/// Lets a program use the API for one workspace. It belongs to the workspace, so it keeps working
/// when whoever created it leaves.
#[model]
pub struct ApiKey {
    pub id: u64,
    pub workspace_id: u64,
    pub created_by_id: Option<u64>,
    pub name: String,
    #[serde(skip)]
    pub key_hash: String,
    /// The key's last characters, to tell which one a program uses.
    pub ending: String,
    pub scope: Scope,
    pub expires_at: Option<Timestamp>,
    pub last_used_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    #[serde(skip)]
    pub workspace: BelongsTo<Workspace>,
    /// Not for pages, which show only the name: whoever it was may have left the workspace.
    #[belongs_to]
    #[serde(skip)]
    pub created_by: BelongsTo<Option<User>>,
}

/// What a key may do. Each scope includes the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// See devices, values, histories and alarms.
    Read,
    /// Also send commands.
    Control,
    /// Also add, change and remove devices.
    Manage,
}

impl Scope {
    pub fn label(self) -> &'static str {
        match self {
            Scope::Read => "read",
            Scope::Control => "read and control",
            Scope::Manage => "read, control and manage",
        }
    }
}

impl Authenticatable for ApiKey {
    type Id = u64;

    fn auth_id(&self) -> u64 {
        self.id
    }

    fn auth_password(&self) -> Option<&PasswordHash> {
        None
    }

    fn remember_token(&self) -> Option<&str> {
        None
    }
}

impl ApiKey {
    // Prefixed so leaked keys are easy to spot in logs and secret scanners...
    pub fn generate() -> String {
        format!("wfk_{}", str::random(40))
    }

    pub fn hash(key: &str) -> String {
        hex::encode(Sha256::digest(key))
    }

    pub fn ending_of(key: &str) -> &str {
        &key[key.len() - 4..]
    }

    /// The API key a program sent, unless it expired. Notes that it is in use.
    pub async fn authenticate(key: &str) -> laravel::Result<Option<ApiKey>> {
        let now = laravel::now().timestamp();
        let found = ApiKey::first_where(ApiKey::key_hash.eq(ApiKey::hash(key))).await?;
        let Some(key) = found.filter(|key| key.expires_at.is_none_or(|expires_at| now < expires_at)) else {
            return Ok(None);
        };

        // Once a minute tells well enough which keys are still in use...
        if key.last_used_at.is_none_or(|used| used <= now - 1.minutes()) {
            ApiKey::query()
                .filter(ApiKey::id.eq(key.id))
                .update()
                .last_used_at(Some(now))
                .await?;
        }

        Ok(Some(key))
    }

    fn access(&self, scope: Scope) -> Access {
        match self.scope >= scope {
            true => Access::allow(),
            false => Access::deny(match scope {
                Scope::Read => "This API key may not read.",
                Scope::Control => "This API key may not send commands.",
                Scope::Manage => "This API key may not manage devices.",
            }),
        }
    }

    fn access_to(&self, device: &Device, scope: Scope) -> Access {
        match device.workspace_id == self.workspace_id {
            true => self.access(scope),
            false => Access::deny_as_not_found(),
        }
    }
}

/// What people may do with a workspace's keys.
pub struct ApiKeyPolicy;

#[policy]
impl ApiKeyPolicy {
    pub async fn delete(user: &User, key: &ApiKey) -> laravel::Result<Access> {
        Ok(WorkspaceRole::manager_access(user.role_in(key.workspace_id).await?))
    }
}

/// What a program may do with its key.
pub struct ApiPolicy;

#[policy]
impl ApiPolicy {
    pub fn view(key: &ApiKey, device: &Device) -> Access {
        key.access_to(device, Scope::Read)
    }

    pub fn control(key: &ApiKey, device: &Device) -> Access {
        key.access_to(device, Scope::Control)
    }

    pub fn manage(key: &ApiKey, device: &Device) -> Access {
        key.access_to(device, Scope::Manage)
    }

    pub fn add_devices(key: &ApiKey) -> Access {
        key.access(Scope::Manage)
    }
}

#[factory(ApiKey)]
pub struct ApiKeyFactory;

impl ApiKeyFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<ApiKey> {
        let key = ApiKey::generate();

        create!(ApiKey {
            workspace: Workspace::factory(),
            name: fake.word(),
            key_hash: ApiKey::hash(&key),
            ending: ApiKey::ending_of(&key),
            scope: Scope::Read,
        })
    }
}
