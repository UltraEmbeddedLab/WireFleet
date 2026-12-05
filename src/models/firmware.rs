use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{User, Workspace, WorkspaceRole};

/// A firmware image devices of a workspace can update to over the air.
#[model]
pub struct Firmware {
    pub id: u64,
    pub workspace_id: u64,
    pub version: String,
    pub size: i64,
    pub sha256: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
}

impl Firmware {
    /// Whether bytes look like an RP2350 image: the bootrom only starts an image with a block that
    /// defines it in its first 4 KB, which begins with this marker.
    pub fn is_image(bytes: &[u8]) -> bool {
        const BLOCK_MARKER: [u8; 4] = 0xffff_ded3_u32.to_le_bytes();
        bytes[..bytes.len().min(4096)]
            .windows(BLOCK_MARKER.len())
            .any(|window| window == BLOCK_MARKER)
    }

    /// Where the image is kept, on the default storage disk. Named by its contents, so the same
    /// image uploaded twice is stored once.
    pub fn path(&self) -> String {
        format!("firmware/{}.bin", self.sha256)
    }
}

/// Where a device's firmware update stands.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum FirmwareState {
    /// Waiting for the device to connect.
    Pending,
    Downloading,
    /// Downloaded and verified; the device restarts into it.
    Installing,
    Updated,
    Failed,
}

pub struct FirmwarePolicy;

#[policy]
impl FirmwarePolicy {
    pub async fn delete(user: &User, firmware: &Firmware) -> laravel::Result<Access> {
        Ok(WorkspaceRole::manager_access(
            user.role_in(firmware.workspace_id).await?,
        ))
    }
}
