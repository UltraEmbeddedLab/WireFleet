use laravel::auth::Authenticated;
use laravel::http::UploadedFile;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::storage;
use laravel::validation::invalid;
use sha2::{Digest, Sha256};

use crate::models::{
    Action, Device, Firmware, FirmwarePolicy, FirmwareState, Rollout, User, Workspace, WorkspacePolicy,
};
use crate::rollouts::{self, Tally};
use crate::{audit, firmware};

/// How many of the newest rollouts the page lists.
const LATEST_ROLLOUTS: u64 = 10;

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewFirmware {
    #[validate(
        required,
        max_length(64),
        regex(r"\A[0-9A-Za-z][0-9A-Za-z.+_-]*\z"),
        unique(Firmware::version, filter = Firmware::workspace_id.eq(route::<Workspace>("workspace"))),
    )]
    version: String,
    /// The `.bin` image the firmware build writes. It must fit an update partition of the
    /// device: 1984 KB, as in the firmware's partition table.
    #[validate(required, file, max_kilobytes(1984))]
    image: UploadedFile,
}

pub async fn index(Authenticated(user): Authenticated<User>, workspace: Workspace) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    let firmwares = workspace
        .firmwares()
        .order_by(Firmware::created_at.desc())
        .get()
        .await?;
    let devices = workspace.devices().order_by(Device::name.asc()).get().await?;
    let rollouts = Rollout::query()
        .filter(Rollout::workspace_id.eq(workspace.id))
        .order_by(Rollout::id.desc())
        .limit(LATEST_ROLLOUTS)
        .get()
        .await?;
    let rollout_ids: Vec<u64> = rollouts.iter().map(|rollout| rollout.id).collect();
    let tallies = Tally::of(&rollout_ids).await?;
    let tags = workspace.device_tags().await?;
    let can_manage = user.can(WorkspacePolicy::manage, &workspace).await?;

    Ok(inertia::render(
        "firmware/Index",
        props! { workspace, firmwares, devices, rollouts, tallies, tags, "canManage" => can_manage },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Valid(input): Valid<NewFirmware>,
) -> laravel::Result<Redirect> {
    let image = input.image.bytes().await?;
    if !Firmware::is_image(&image) {
        invalid!(image => "This isn't an RP2350 firmware image: upload the .bin file of a firmware build.");
    }

    let firmware = create!(workspace.firmwares() {
        version: &input.version,
        size: i64::try_from(image.len())?,
        sha256: hex::encode(Sha256::digest(&image)),
    })
    .await?;
    storage::put(&firmware.path(), image).await?;
    let details = format!("SHA-256 {}", firmware.sha256);
    audit::record(&user, workspace.id, Action::FirmwareAdded, &firmware.version, &details).await?;

    Ok(redirect!(index, workspace.id))
}

/// Deletes a firmware, and its image once no firmware uses it. Devices that run it or already
/// install it keep it, and those that should update to it don't anymore.
pub async fn destroy(Authenticated(user): Authenticated<User>, firmware: Firmware) -> laravel::Result<Redirect> {
    user.authorize(FirmwarePolicy::delete, &firmware).await?;

    let (workspace_id, path, sha256) = (firmware.workspace_id, firmware.path(), firmware.sha256.clone());
    let version = firmware.version.clone();
    for rollout in rollouts::open_ones_of(&firmware).await? {
        rollouts::cancel(&rollout).await?;
        audit::record(&user, workspace_id, Action::RolloutCanceled, &version, "").await?;
    }
    for device in Device::query()
        .filter(Device::firmware_id.eq(firmware.id) & Device::firmware_state.ne(Some(FirmwareState::Installing)))
        .get()
        .await?
    {
        firmware::cancel(device).await?;
    }
    firmware.delete().await?;
    audit::record(&user, workspace_id, Action::FirmwareRemoved, &version, "").await?;
    if Firmware::query().filter(Firmware::sha256.eq(sha256)).count().await? == 0 {
        storage::delete(&path).await?;
    }

    Ok(redirect!(index, workspace_id))
}
