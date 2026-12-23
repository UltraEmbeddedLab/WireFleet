use std::collections::BTreeSet;

use laravel::auth::{Access, Authenticatable, policy};
use laravel::db::Json;
use laravel::hash::PasswordHash;
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::str::{self, Uuid};
use laravel::time::{Timestamp, ToSpan};
use sha2::{Digest, Sha256};

use crate::models::{FirmwareState, User, Variable, Workspace, WorkspaceRole};

#[model]
pub struct Device {
    pub id: Uuid,
    pub workspace_id: u64,
    /// The template the device was created from, which gives it the template's new variables.
    pub template_id: Option<u64>,
    pub name: String,
    /// Words to find the device by among others, such as `north` or `pump`: lowercase and sorted.
    #[default]
    pub tags: Json<Vec<String>>,
    #[serde(skip)]
    pub token_hash: String,
    /// The SHA-256 fingerprint of the device's certificate. A device with one connects over MQTT
    /// only with that certificate, not its token.
    pub certificate_fingerprint: Option<String>,
    pub certificate_expires_at: Option<Timestamp>,
    /// The firmware version the device last said it runs.
    pub firmware_version: Option<String>,
    /// The firmware the device is asked to update to.
    pub firmware_id: Option<u64>,
    pub firmware_state: Option<FirmwareState>,
    /// How much of the update the device downloaded, in percent.
    pub firmware_progress: Option<i32>,
    pub firmware_error: Option<String>,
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
    /// How long after its last message a device still counts as online.
    const ONLINE_MINUTES: i64 = 5;

    const MAX_TAGS: usize = 10;
    const MAX_TAG_LENGTH: usize = 32;

    pub fn is_online(&self, now: Timestamp) -> bool {
        self.last_seen_at.is_some_and(|seen| Self::online_since(now) < seen)
    }

    /// Devices whose last message came after this count as online.
    pub fn online_since(now: Timestamp) -> Timestamp {
        now - Self::ONLINE_MINUTES.minutes()
    }

    /// The tags in a text such as `North, pump`, or what is wrong with them.
    pub fn parse_tags(text: &str) -> Result<Vec<String>, &'static str> {
        let tags: BTreeSet<String> = text
            .split(',')
            .map(|tag| tag.trim().to_lowercase())
            .filter(|tag| !tag.is_empty())
            .collect();
        if tags.len() > Self::MAX_TAGS {
            return Err("A device has at most 10 tags.");
        }
        if tags.iter().any(|tag| tag.chars().count() > Self::MAX_TAG_LENGTH) {
            return Err("A tag has at most 32 characters.");
        }

        Ok(tags.into_iter().collect())
    }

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
        Ok(WorkspaceRole::member_access(user.role_in(device.workspace_id).await?))
    }

    pub async fn update(user: &User, device: &Device) -> laravel::Result<Access> {
        Ok(WorkspaceRole::manager_access(user.role_in(device.workspace_id).await?))
    }

    pub async fn delete(user: &User, device: &Device) -> laravel::Result<Access> {
        Ok(WorkspaceRole::manager_access(user.role_in(device.workspace_id).await?))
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
