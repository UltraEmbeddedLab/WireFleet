//! A rollout updates many devices without risking all of them at once. The first device goes
//! alone; once it runs the new firmware, the others follow, some at a time. When too many fail, the
//! rollout pauses until someone looks at it.
//!
//! It moves on when a device reports how its update went, and every minute for devices that
//! connected since or didn't finish.

use std::collections::HashMap;

use laravel::db;
use laravel::model::{create, row, update};
use laravel::str::Uuid;
use serde::Serialize;
use tracing::error;

use crate::models::{
    Device, Firmware, FirmwareState, Rollout, RolloutDevice, RolloutDeviceState, RolloutState, Workspace,
};
use crate::mqtt::Server;
use crate::triggers::WatchingSince;
use crate::{firmware, live};

/// How long a device may take. One that hangs would hold up the others forever.
const MINUTES_TO_FINISH: i32 = 60;

/// How many devices of a rollout are in each state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, db::FromRow)]
pub struct Tally {
    #[serde(skip)]
    rollout_id: i64,
    pub waiting: i64,
    pub updating: i64,
    pub updated: i64,
    pub failed: i64,
    pub skipped: i64,
}

impl Tally {
    /// The tallies of rollouts, by rollout.
    pub async fn of(rollout_ids: &[u64]) -> laravel::Result<HashMap<u64, Tally>> {
        if rollout_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rollout_ids: Vec<i64> = rollout_ids.iter().map(|id| id.cast_signed()).collect();
        let tallies: Vec<Tally> = db::query!(
            "SELECT rollout_id,
                    count(*) FILTER (WHERE state = 'waiting') AS waiting,
                    count(*) FILTER (WHERE state = 'updating') AS updating,
                    count(*) FILTER (WHERE state = 'updated') AS updated,
                    count(*) FILTER (WHERE state = 'failed') AS failed,
                    count(*) FILTER (WHERE state = 'skipped') AS skipped
             FROM rollout_devices
             WHERE rollout_id IN ({...rollout_ids})
             GROUP BY rollout_id"
        )
        .select_as()
        .await?;

        Ok(tallies
            .into_iter()
            .map(|tally| (tally.rollout_id.cast_unsigned(), tally))
            .collect())
    }

    async fn of_one(rollout: &Rollout) -> laravel::Result<Tally> {
        Ok(Self::of(&[rollout.id]).await?.remove(&rollout.id).unwrap_or_default())
    }
}

/// What a new rollout should do.
pub struct Plan {
    pub tag: Option<String>,
    pub at_a_time: i32,
    pub pause_after: i32,
}

/// The devices a rollout would update: those with the tag that don't run the firmware yet.
pub async fn candidates(workspace: &Workspace, firmware: &Firmware, tag: Option<&str>) -> laravel::Result<Vec<Device>> {
    let mut devices = Device::query().filter(Device::workspace_id.eq(workspace.id));
    if let Some(tag) = tag {
        devices = devices.filter(Device::tags.json_contains(tag));
    }

    devices
        .filter(Device::firmware_version.is_null() | Device::firmware_version.ne(Some(firmware.version.clone())))
        .order_by(Device::name.asc())
        .order_by(Device::id.asc())
        .get()
        .await
}

/// How many of the devices are in a rollout that isn't over.
pub async fn already_in_one(devices: &[Device]) -> laravel::Result<u64> {
    let device_ids: Vec<Uuid> = devices.iter().map(|device| device.id).collect();

    RolloutDevice::query()
        .filter(RolloutDevice::device_id.is_in(device_ids))
        .filter(RolloutDevice::state.is_in([RolloutDeviceState::Waiting, RolloutDeviceState::Updating]))
        .count()
        .await
}

pub async fn start(
    workspace: &Workspace,
    firmware: &Firmware,
    devices: &[Device],
    plan: Plan,
) -> laravel::Result<Rollout> {
    let rollout = db::transaction(async |_| {
        let rollout = create!(Rollout {
            workspace_id: workspace.id,
            firmware_id: Some(firmware.id),
            version: &firmware.version,
            tag: plan.tag.clone(),
            at_a_time: plan.at_a_time,
            pause_after: plan.pause_after,
            state: RolloutState::Running,
        })
        .await?;
        RolloutDevice::insert(devices.iter().map(|device| {
            row!(RolloutDevice {
                rollout_id: rollout.id,
                device_id: device.id,
                state: RolloutDeviceState::Waiting,
            })
        }))
        .await?;

        Ok(rollout)
    })
    .await?;
    advance(rollout.id).await?;

    Ok(rollout)
}

/// Moves every rollout on that isn't over.
pub async fn tick() -> laravel::Result<()> {
    let rollouts = Rollout::query()
        .filter(Rollout::state.is_in([RolloutState::Running, RolloutState::Paused]))
        .get()
        .await?;
    for rollout in rollouts {
        // One rollout's problem must not hold up the others...
        if let Err(error) = advance(rollout.id).await {
            error!(rollout = rollout.id, %error, "failed to move a rollout on");
        }
    }

    Ok(())
}

/// Moves the rollout on in which a device just finished its update, or failed to.
pub async fn device_reported(device: &Device) {
    let moved = async {
        let updating = RolloutDevice::query()
            .filter(RolloutDevice::device_id.eq(device.id) & RolloutDevice::state.eq(RolloutDeviceState::Updating))
            .get()
            .await?;
        for entry in updating {
            advance(entry.rollout_id).await?;
        }
        Ok::<_, laravel::Error>(())
    };
    if let Err(error) = moved.await {
        error!(device = %device.id, %error, "failed to move a device's rollout on");
    }
}

/// Takes note of the devices that finished, then starts the next ones, pauses or finishes.
async fn advance(rollout_id: u64) -> laravel::Result<()> {
    let connected = laravel::resolve::<Server>().await?.connected_devices();
    let watching_since = laravel::resolve::<WatchingSince>().await?;

    let advanced = db::transaction(async |_| {
        // Several devices may report at the same time...
        let Some(mut rollout) = lock(rollout_id).await?.filter(|rollout| rollout.state.is_open()) else {
            return Ok(None);
        };
        let Some(firmware) = Firmware::find(rollout.firmware_id.unwrap_or_default()).await? else {
            return Ok(None);
        };
        let ended = settle(&rollout, &firmware, &watching_since).await?;
        let tally = Tally::of_one(&rollout).await?;

        let mut started = Vec::new();
        if tally.waiting + tally.updating == 0 {
            end(&mut rollout, RolloutState::Finished).await?;
        } else if rollout.state == RolloutState::Running {
            if tally.failed - i64::from(rollout.forgiven) >= i64::from(rollout.pause_after) {
                update!(rollout {
                    state: RolloutState::Paused
                })
                .await?;
            } else {
                let at_a_time = match tally.updated {
                    0 => 1,
                    _ => i64::from(rollout.at_a_time),
                };
                started = start_next(&rollout, &firmware, connected, at_a_time - tally.updating).await?;
            }
        }

        Ok(Some((rollout, firmware, ended, started)))
    })
    .await?;
    let Some((rollout, firmware, ended, started)) = advanced else {
        return Ok(());
    };

    // Only now can a device that answers at once find its update in the database...
    for device in &started {
        firmware::announce(device, &firmware).await?;
    }
    for device_id in ended.into_iter().chain(started.iter().map(|device| device.id)) {
        live::announce(rollout.workspace_id, device_id).await;
    }

    Ok(())
}

async fn lock(rollout_id: u64) -> laravel::Result<Option<Rollout>> {
    Rollout::query()
        .filter(Rollout::id.eq(rollout_id))
        .lock_for_update()
        .first()
        .await
}

async fn end(rollout: &mut Rollout, state: RolloutState) -> laravel::Result<()> {
    update!(rollout {
        state,
        ended_at: Some(laravel::now().timestamp()),
    })
    .await
}

/// Records how the updates went that are over, and returns their devices.
async fn settle(rollout: &Rollout, firmware: &Firmware, watching_since: &WatchingSince) -> laravel::Result<Vec<Uuid>> {
    let mut ended = Vec::new();

    let updating = rollout
        .devices()
        .filter(RolloutDevice::state.eq(RolloutDeviceState::Updating))
        .with(RolloutDevice::device)
        .get()
        .await?;
    for entry in updating {
        let mut device = Device::clone(&entry.device);
        let (state, error) = if device.firmware_id == Some(firmware.id) {
            let started_at = entry.started_at.unwrap_or(rollout.created_at);
            if !watching_since.saw_lasting(started_at, MINUTES_TO_FINISH) {
                continue;
            }
            let error = "The device didn't finish within an hour.";
            firmware::give_up(&mut device, error).await?;
            (RolloutDeviceState::Failed, Some(error.to_owned()))
        } else {
            match device.firmware_state {
                Some(FirmwareState::Updated) if device.firmware_version.as_ref() == Some(&firmware.version) => {
                    (RolloutDeviceState::Updated, None)
                }
                Some(FirmwareState::Failed) => (RolloutDeviceState::Failed, device.firmware_error.clone()),
                _ => (RolloutDeviceState::Skipped, None),
            }
        };
        ended.push(device.id);
        close(entry, state, error).await?;
    }

    // Someone may have updated a device by hand before its turn...
    let already_there = rollout
        .devices()
        .filter(RolloutDevice::state.eq(RolloutDeviceState::Waiting))
        .has_where(
            RolloutDevice::device,
            Device::firmware_version.eq(Some(firmware.version.clone())),
        )
        .get()
        .await?;
    for entry in already_there {
        ended.push(entry.device_id);
        close(entry, RolloutDeviceState::Updated, None).await?;
    }

    Ok(ended)
}

async fn close(mut entry: RolloutDevice, state: RolloutDeviceState, error: Option<String>) -> laravel::Result<()> {
    update!(entry {
        state,
        error,
        ended_at: Some(laravel::now().timestamp()),
    })
    .await
}

/// Starts up to `count` devices that are connected, and returns them.
async fn start_next(
    rollout: &Rollout,
    firmware: &Firmware,
    connected: Vec<Uuid>,
    count: i64,
) -> laravel::Result<Vec<Device>> {
    let Ok(count) = u64::try_from(count) else {
        return Ok(Vec::new());
    };
    if count == 0 || connected.is_empty() {
        return Ok(Vec::new());
    }

    let next = rollout
        .devices()
        .filter(RolloutDevice::state.eq(RolloutDeviceState::Waiting) & RolloutDevice::device_id.is_in(connected))
        // A device that updates to another firmware right now finishes that first...
        .has_where(RolloutDevice::device, Device::firmware_id.is_null())
        .with(RolloutDevice::device)
        .order_by(RolloutDevice::id.asc())
        .limit(count)
        .get()
        .await?;
    let now = laravel::now().timestamp();
    let mut started = Vec::new();
    for mut entry in next {
        let mut device = Device::clone(&entry.device);
        firmware::assign(&mut device, firmware).await?;
        update!(entry {
            state: RolloutDeviceState::Updating,
            started_at: Some(now),
        })
        .await?;
        started.push(device);
    }

    Ok(started)
}

/// Keeps other devices from starting. Those that already did go on.
pub async fn pause(rollout: &Rollout) -> laravel::Result<bool> {
    let paused = Rollout::query()
        .filter(Rollout::id.eq(rollout.id) & Rollout::state.eq(RolloutState::Running))
        .update()
        .state(RolloutState::Paused)
        .await?;

    Ok(paused == 1)
}

/// Lets a paused rollout go on. The failures so far don't pause it again.
pub async fn resume(rollout: &Rollout) -> laravel::Result<bool> {
    let resumed = db::transaction(async |_| {
        let locked = lock(rollout.id).await?;
        let Some(mut rollout) = locked.filter(|rollout| rollout.state == RolloutState::Paused) else {
            return Ok(false);
        };
        let failed = Tally::of_one(&rollout).await?.failed;
        update!(rollout {
            state: RolloutState::Running,
            forgiven: i32::try_from(failed)?,
        })
        .await?;

        Ok(true)
    })
    .await?;
    advance(rollout.id).await?;

    Ok(resumed)
}

/// Ends a rollout. Devices that already install the firmware finish; the others stay on theirs.
pub async fn cancel(rollout: &Rollout) -> laravel::Result<bool> {
    let stopped = db::transaction(async |_| {
        let locked = lock(rollout.id).await?;
        let Some(mut rollout) = locked.filter(|rollout| rollout.state.is_open()) else {
            return Ok(None);
        };
        let updating = rollout
            .devices()
            .filter(RolloutDevice::state.eq(RolloutDeviceState::Updating))
            .with(RolloutDevice::device)
            .get()
            .await?;
        let mut stopped = Vec::new();
        for entry in updating {
            let mut device = Device::clone(&entry.device);
            let is_installing = device.firmware_state == Some(FirmwareState::Installing);
            if device.firmware_id == rollout.firmware_id && !is_installing {
                firmware::clear(&mut device).await?;
            }
            stopped.push(device.id);
        }
        rollout
            .devices()
            .filter(RolloutDevice::state.is_in([RolloutDeviceState::Waiting, RolloutDeviceState::Updating]))
            .update()
            .state(RolloutDeviceState::Skipped)
            .ended_at(Some(laravel::now().timestamp()))
            .await?;
        end(&mut rollout, RolloutState::Canceled).await?;

        Ok(Some(stopped))
    })
    .await?;
    for device_id in stopped.iter().flatten() {
        live::announce(rollout.workspace_id, *device_id).await;
    }

    Ok(stopped.is_some())
}

/// The rollouts of a firmware that aren't over.
pub async fn open_ones_of(firmware: &Firmware) -> laravel::Result<Vec<Rollout>> {
    Rollout::query()
        .filter(Rollout::firmware_id.eq(Some(firmware.id)))
        .filter(Rollout::state.is_in([RolloutState::Running, RolloutState::Paused]))
        .get()
        .await
}
