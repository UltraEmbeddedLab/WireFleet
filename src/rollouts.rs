//! A rollout updates many devices without risking all of them at once. The first device goes
//! alone; once it runs the new firmware, the others follow, some at a time. When too many fail, the
//! rollout pauses until someone looks at it.
//!
//! It moves on when a device reports how its update went, and every minute for devices that
//! connected since or didn't finish.

use std::collections::{BTreeSet, HashMap, HashSet};

use laravel::db;
use laravel::model::{create, row, update};
use laravel::str::Uuid;
use laravel::validation::invalid;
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

/// PostgreSQL takes at most 65,535 values in a statement.
const DEVICES_PER_INSERT: usize = 5000;

/// The devices a rollout isn't done with.
const OPEN: [RolloutDeviceState; 2] = [RolloutDeviceState::Waiting, RolloutDeviceState::Updating];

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
    /// The updated devices that the rollout itself updated. Until there is one, nobody knows whether
    /// the update works.
    pub proven: i64,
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
                    count(*) FILTER (WHERE state = 'skipped') AS skipped,
                    count(*) FILTER (WHERE state = 'updated' AND started_at IS NOT NULL) AS proven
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

/// Starts a rollout to the devices that don't run the firmware yet, and returns how many they are.
pub async fn start(workspace: &Workspace, firmware: &Firmware, plan: Plan) -> laravel::Result<(Rollout, usize)> {
    let (rollout, count) = db::transaction(async |_| {
        // Rollouts that start at the same moment would take the same devices...
        Workspace::query()
            .filter(Workspace::id.eq(workspace.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let device_ids = candidates(workspace, firmware, plan.tag.as_deref()).await?;
        if device_ids.is_empty() {
            invalid!(tag => format!("No device is left to update to {}.", firmware.version));
        }
        let taken = taken_devices(workspace).await?;
        if device_ids.iter().any(|device_id| taken.contains(device_id)) {
            invalid!(tag => "Some of these devices are in a rollout that isn't over yet.");
        }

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
        for device_ids in device_ids.chunks(DEVICES_PER_INSERT) {
            RolloutDevice::insert(device_ids.iter().map(|device_id| {
                row!(RolloutDevice {
                    rollout_id: rollout.id,
                    device_id: *device_id,
                    state: RolloutDeviceState::Waiting,
                })
            }))
            .await?;
        }

        Ok((rollout, device_ids.len()))
    })
    .await?;
    advance(rollout.id).await?;
    live::workspace_changed(workspace.id).await;

    Ok((rollout, count))
}

/// The devices a rollout would update: those with the tag that don't run the firmware yet.
async fn candidates(workspace: &Workspace, firmware: &Firmware, tag: Option<&str>) -> laravel::Result<Vec<Uuid>> {
    let mut devices = Device::query().filter(Device::workspace_id.eq(workspace.id));
    if let Some(tag) = tag {
        devices = devices.filter(Device::tags.json_contains(tag));
    }
    let devices = devices
        .filter(Device::firmware_version.is_null() | Device::firmware_version.ne(Some(firmware.version.clone())))
        .order_by(Device::name.asc())
        .order_by(Device::id.asc())
        .get()
        .await?;

    Ok(devices.into_iter().map(|device| device.id).collect())
}

/// The devices of a workspace that a rollout still updates.
async fn taken_devices(workspace: &Workspace) -> laravel::Result<HashSet<Uuid>> {
    let entries = RolloutDevice::query()
        .filter(RolloutDevice::state.is_in(OPEN))
        .has_where(RolloutDevice::rollout, Rollout::workspace_id.eq(workspace.id))
        .get()
        .await?;

    Ok(entries.into_iter().map(|entry| entry.device_id).collect())
}

/// Moves every rollout on that isn't over, or that still has a device installing its firmware.
pub async fn tick() -> laravel::Result<()> {
    let open = Rollout::query()
        .filter(Rollout::state.is_in([RolloutState::Running, RolloutState::Paused]))
        .get()
        .await?;
    let updating = RolloutDevice::query()
        .filter(RolloutDevice::state.eq(RolloutDeviceState::Updating))
        .get()
        .await?;
    let rollout_ids: BTreeSet<u64> = open
        .into_iter()
        .map(|rollout| rollout.id)
        .chain(updating.into_iter().map(|entry| entry.rollout_id))
        .collect();
    for rollout_id in rollout_ids {
        // One rollout's problem must not hold up the others...
        if let Err(error) = advance(rollout_id).await {
            error!(rollout = rollout_id, %error, "failed to move a rollout on");
        }
    }

    Ok(())
}

/// Moves the rollout on in which a device just finished its update, or failed to.
pub async fn device_reported(device: &Device) {
    let moved = async {
        for entry in entries_of(device, [RolloutDeviceState::Updating]).await? {
            advance(entry.rollout_id).await?;
        }
        Ok::<_, laravel::Error>(())
    };
    if let Err(error) = moved.await {
        error!(device = %device.id, %error, "failed to move a device's rollout on");
    }
}

/// Takes a device out of its rollout, since someone picked another firmware for it, or canceled its
/// update without picking one. What it reports from now on says nothing about the rollout, and its
/// turn doesn't come anymore.
pub async fn take_out(device: &Device, picked: Option<&Firmware>) -> laravel::Result<()> {
    let canceled = device.firmware_id.filter(|_| picked.is_none());
    for entry in entries_of(device, OPEN).await? {
        let taken_out = db::transaction(async |_| {
            // The rollout may start the device at this moment...
            let rollout = lock(entry.rollout_id).await?;
            let mut entries = entries_of(device, OPEN).await?;
            entries.retain(|entry| {
                entry.rollout_id == rollout.id
                    && match picked {
                        Some(firmware) => rollout.firmware_id != Some(firmware.id),
                        // Its turn may still come in the rollout of another firmware...
                        None => {
                            entry.state == RolloutDeviceState::Updating
                                || canceled.is_some_and(|canceled| rollout.firmware_id == Some(canceled))
                        }
                    }
            });
            let found = !entries.is_empty();
            for entry in entries {
                close(entry, RolloutDeviceState::Skipped, None).await?;
            }

            Ok(found)
        })
        .await?;
        if taken_out {
            advance(entry.rollout_id).await?;
            live::workspace_changed(device.workspace_id).await;
        }
    }

    Ok(())
}

async fn entries_of<const N: usize>(
    device: &Device,
    states: [RolloutDeviceState; N],
) -> laravel::Result<Vec<RolloutDevice>> {
    RolloutDevice::query()
        .filter(RolloutDevice::device_id.eq(device.id) & RolloutDevice::state.is_in(states))
        .get()
        .await
}

/// Takes note of the devices that finished, then starts the next ones, pauses or finishes.
async fn advance(rollout_id: u64) -> laravel::Result<()> {
    let connected = laravel::resolve::<Server>().await?.connected_devices();
    let watching_since = laravel::resolve::<WatchingSince>().await?;

    let (rollout, changed, started) = db::transaction(async |_| {
        // Several devices may report at the same time...
        let mut rollout = lock(rollout_id).await?;
        let mut changed = settle(&rollout, &watching_since).await?;
        let mut started = Vec::new();
        if !rollout.state.is_open() {
            return Ok((rollout, changed, started));
        }

        let tally = Tally::of_one(&rollout).await?;
        if tally.waiting + tally.updating == 0 {
            end(&mut rollout, RolloutState::Finished).await?;
            changed = true;
        } else if rollout.state == RolloutState::Running {
            if tally.failed - i64::from(rollout.forgiven) >= i64::from(rollout.pause_after) {
                update!(rollout {
                    state: RolloutState::Paused
                })
                .await?;
                changed = true;
            } else {
                let at_a_time = match tally.proven {
                    0 => 1,
                    _ => i64::from(rollout.at_a_time),
                };
                started = start_next(&rollout, connected, at_a_time - tally.updating).await?;
            }
        }

        Ok((rollout, changed, started))
    })
    .await?;

    // Only now can a device that answers at once find its update in the database...
    for (device, firmware) in &started {
        firmware::announce(device, firmware).await?;
    }
    if changed || !started.is_empty() {
        live::workspace_changed(rollout.workspace_id).await;
    }

    Ok(())
}

async fn lock(rollout_id: u64) -> laravel::Result<Rollout> {
    Rollout::query()
        .filter(Rollout::id.eq(rollout_id))
        .lock_for_update()
        .first_or_fail()
        .await
}

async fn end(rollout: &mut Rollout, state: RolloutState) -> laravel::Result<()> {
    update!(rollout {
        state,
        ended_at: Some(laravel::now().timestamp()),
    })
    .await
}

/// Records how the updates went that are over, and returns whether there were any.
async fn settle(rollout: &Rollout, watching_since: &WatchingSince) -> laravel::Result<bool> {
    let updating = rollout
        .devices()
        .filter(RolloutDevice::state.eq(RolloutDeviceState::Updating))
        .with(RolloutDevice::device)
        .get()
        .await?;
    let mut settled = false;
    for entry in updating {
        let mut device = Device::clone(&entry.device);
        let (state, error) = match device.firmware_state {
            Some(FirmwareState::Pending | FirmwareState::Downloading | FirmwareState::Installing) => {
                let started_at = entry.started_at.unwrap_or(rollout.created_at);
                if !watching_since.saw_lasting(started_at, MINUTES_TO_FINISH) {
                    continue;
                }
                let error = "The device didn't finish within an hour.";
                firmware::give_up(&mut device, error).await?;
                (RolloutDeviceState::Failed, Some(error.to_owned()))
            }
            Some(FirmwareState::Updated) => (RolloutDeviceState::Updated, None),
            Some(FirmwareState::Failed) => (RolloutDeviceState::Failed, device.firmware_error.clone()),
            None => (RolloutDeviceState::Skipped, None),
        };
        close(entry, state, error).await?;
        settled = true;
    }

    // Someone may have updated a device by hand before its turn...
    let already_there = rollout
        .devices()
        .filter(RolloutDevice::state.eq(RolloutDeviceState::Waiting))
        .has_where(
            RolloutDevice::device,
            Device::firmware_version.eq(Some(rollout.version.clone())),
        )
        .get()
        .await?;
    for entry in already_there {
        close(entry, RolloutDeviceState::Updated, None).await?;
        settled = true;
    }

    Ok(settled)
}

async fn close(mut entry: RolloutDevice, state: RolloutDeviceState, error: Option<String>) -> laravel::Result<()> {
    update!(entry {
        state,
        error,
        ended_at: Some(laravel::now().timestamp()),
    })
    .await
}

/// Starts up to `count` devices that are connected, and returns them with their firmware.
async fn start_next(rollout: &Rollout, connected: Vec<Uuid>, count: i64) -> laravel::Result<Vec<(Device, Firmware)>> {
    let count = u64::try_from(count).unwrap_or_default();
    if count == 0 || connected.is_empty() {
        return Ok(Vec::new());
    }
    let Some(firmware) = Firmware::find(rollout.firmware_id.unwrap_or_default()).await? else {
        return Ok(Vec::new());
    };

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
        firmware::assign(&mut device, &firmware).await?;
        update!(entry {
            state: RolloutDeviceState::Updating,
            started_at: Some(now),
        })
        .await?;
        started.push((device, firmware.clone()));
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
    live::workspace_changed(rollout.workspace_id).await;

    Ok(paused == 1)
}

/// Lets a paused rollout go on. The failures so far don't pause it again.
pub async fn resume(rollout: &Rollout) -> laravel::Result<bool> {
    let resumed = db::transaction(async |_| {
        let mut rollout = lock(rollout.id).await?;
        if rollout.state != RolloutState::Paused {
            return Ok(false);
        }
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
    live::workspace_changed(rollout.workspace_id).await;

    Ok(resumed)
}

/// Ends a rollout. Devices that already install the firmware finish, and the rollout still notes how
/// it went; the others stay on their version.
pub async fn cancel(rollout: &Rollout) -> laravel::Result<bool> {
    let canceled = db::transaction(async |_| {
        let mut rollout = lock(rollout.id).await?;
        if !rollout.state.is_open() {
            return Ok(false);
        }
        let updating = rollout
            .devices()
            .filter(RolloutDevice::state.eq(RolloutDeviceState::Updating))
            .with(RolloutDevice::device)
            .get()
            .await?;
        for entry in updating {
            let mut device = Device::clone(&entry.device);
            if matches!(
                device.firmware_state,
                Some(FirmwareState::Pending | FirmwareState::Downloading)
            ) {
                firmware::clear(&mut device).await?;
                close(entry, RolloutDeviceState::Skipped, None).await?;
            }
        }
        rollout
            .devices()
            .filter(RolloutDevice::state.eq(RolloutDeviceState::Waiting))
            .update()
            .state(RolloutDeviceState::Skipped)
            .ended_at(Some(laravel::now().timestamp()))
            .await?;
        end(&mut rollout, RolloutState::Canceled).await?;

        Ok(true)
    })
    .await?;
    live::workspace_changed(rollout.workspace_id).await;

    Ok(canceled)
}

/// The rollouts of a firmware that aren't over.
pub async fn open_ones_of(firmware: &Firmware) -> laravel::Result<Vec<Rollout>> {
    Rollout::query()
        .filter(Rollout::firmware_id.eq(Some(firmware.id)))
        .filter(Rollout::state.is_in([RolloutState::Running, RolloutState::Paused]))
        .get()
        .await
}
