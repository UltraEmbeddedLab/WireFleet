//! Firmware updates over the air, through the device's own MQTT connection, so they need no other
//! port, protocol or credential. WireFleet announces the image on `devices/{id}/firmware`; the
//! device asks for it one chunk at a time on `devices/{id}/firmware/requests`, gets each on
//! `devices/{id}/firmware/chunks` as a 4-byte big-endian offset followed by the bytes, checks the
//! whole image against the announced SHA-256, and reports how it goes on
//! `devices/{id}/firmware/status`.

use std::collections::VecDeque;
use std::sync::Arc;

use laravel::container::singleton;
use laravel::model::update;
use laravel::storage;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::Mutex;
use wirefleet_mqtt::packet::{Publish, QoS};

use crate::models::{Device, Firmware, FirmwareState};
use crate::mqtt::{Server, firmware_chunks_topic, firmware_topic};
use crate::{live, rollouts};

/// The bytes a device gets at once: one flash sector of an RP2350.
pub const CHUNK_SIZE: usize = 4096;

/// How many images stay in memory. An image has at most 2 MB.
const IMAGES_IN_MEMORY: usize = 4;

/// The images devices asked for last, the latest first. A device asks for an image in hundreds of
/// chunks, and many devices may update at once, so each chunk must not read the image again.
pub struct Images(Mutex<VecDeque<(String, Arc<[u8]>)>>);

#[singleton]
async fn images() -> laravel::Result<Images> {
    Ok(Images(Mutex::default()))
}

impl Images {
    /// Devices that ask for the same image at the same time wait for one read.
    async fn get(&self, firmware: &Firmware) -> laravel::Result<Arc<[u8]>> {
        let mut images = self.0.lock().await;
        let known = images.iter().position(|(sha256, _)| *sha256 == firmware.sha256);
        let entry = match known.and_then(|position| images.remove(position)) {
            Some(entry) => entry,
            None => {
                let image = storage::get(&firmware.path()).await?;
                (firmware.sha256.clone(), Arc::from(&image[..]))
            }
        };
        let image = Arc::clone(&entry.1);
        images.push_front(entry);
        images.truncate(IMAGES_IN_MEMORY);

        Ok(image)
    }
}

#[derive(Deserialize)]
struct ChunkRequest {
    offset: usize,
}

/// What a device reports about its firmware.
#[derive(Deserialize)]
struct Status {
    state: Reported,
    version: Option<String>,
    progress: Option<i32>,
    error: Option<String>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Reported {
    Running,
    Downloading,
    Installing,
    Failed,
}

/// Asks a device to update to a firmware someone picked for it.
pub async fn start(mut device: Device, firmware: &Firmware) -> laravel::Result<()> {
    rollouts::take_out(&device, Some(firmware)).await?;
    assign(&mut device, firmware).await?;
    announce(&device, firmware).await?;
    live::device_changed(&device).await;

    Ok(())
}

/// Stores what a device should update to.
pub async fn assign(device: &mut Device, firmware: &Firmware) -> laravel::Result<()> {
    update!(device {
        firmware_id: Some(firmware.id),
        firmware_state: Some(FirmwareState::Pending),
        firmware_progress: None::<i32>,
        firmware_error: None::<String>,
    })
    .await
}

/// Tells a device about its update now if it's connected; otherwise it learns when it subscribes.
pub async fn announce(device: &Device, firmware: &Firmware) -> laravel::Result<()> {
    laravel::resolve::<Server>()
        .await?
        .publish(announcement(device, firmware));

    Ok(())
}

/// Stops asking a device to update.
pub async fn cancel(mut device: Device) -> laravel::Result<()> {
    rollouts::take_out(&device, None).await?;
    clear(&mut device).await?;
    live::device_changed(&device).await;

    Ok(())
}

pub async fn clear(device: &mut Device) -> laravel::Result<()> {
    update!(device {
        firmware_id: None::<u64>,
        firmware_state: None::<FirmwareState>,
        firmware_progress: None::<i32>,
        firmware_error: None::<String>,
    })
    .await
}

/// Stops asking a device that failed to update.
pub async fn give_up(device: &mut Device, error: &str) -> laravel::Result<()> {
    update!(device {
        firmware_id: None::<u64>,
        firmware_state: Some(FirmwareState::Failed),
        firmware_progress: None::<i32>,
        firmware_error: Some(error.to_owned()),
    })
    .await
}

/// The announcement a device gets when it subscribes while an update waits for it.
pub async fn pending_announcement(device: &Device) -> laravel::Result<Option<Publish>> {
    Ok(target(device).await?.map(|firmware| announcement(device, &firmware)))
}

/// The chunk of the image a device asks for.
pub async fn chunk(device: &Device, request: &[u8]) -> laravel::Result<Option<Publish>> {
    let request: ChunkRequest = serde_json::from_slice(request)?;
    let Some(firmware) = target(device).await? else {
        return Ok(None);
    };
    let image = laravel::resolve::<Images>().await?.get(&firmware).await?;
    let start = request.offset.min(image.len());
    let end = (start + CHUNK_SIZE).min(image.len());

    let mut payload = Vec::with_capacity(4 + end - start);
    payload.extend_from_slice(&u32::try_from(start)?.to_be_bytes());
    payload.extend_from_slice(&image[start..end]);

    Ok(Some(Publish {
        qos: QoS::AtLeastOnce,
        ..Publish::new(firmware_chunks_topic(device.id), payload)
    }))
}

/// Records what a device says about its firmware. A device that comes back running another version
/// than the one it installed went back to its previous firmware, so the update failed.
pub async fn record_status(mut device: Device, status: &[u8]) -> laravel::Result<()> {
    let status: Status = serde_json::from_slice(status)?;
    let target = target(&device).await?;

    match status.state {
        Reported::Running => {
            // The column holds 64 characters, and the device chose this text...
            let version: String = status.version.unwrap_or_default().chars().take(64).collect();
            let installing = device.firmware_state == Some(FirmwareState::Installing);
            match target {
                Some(target) if target.version == version => {
                    update!(device {
                        firmware_version: Some(version),
                        firmware_id: None::<u64>,
                        firmware_state: Some(FirmwareState::Updated),
                        firmware_progress: None::<i32>,
                        firmware_error: None::<String>,
                    })
                    .await?
                }
                Some(target) if installing => {
                    let error = format!("{} didn't start, so the device went back to {version}.", target.version);
                    update!(device {
                        firmware_version: Some(version),
                        firmware_id: None::<u64>,
                        firmware_state: Some(FirmwareState::Failed),
                        firmware_progress: None::<i32>,
                        firmware_error: Some(error),
                    })
                    .await?
                }
                // The firmware was removed while the device installed it...
                None if installing => {
                    let failed = device.firmware_version.as_ref() == Some(&version);
                    let error = format!("The new firmware didn't start, so the device went back to {version}.");
                    update!(device {
                        firmware_version: Some(version),
                        firmware_state: Some(if failed {
                            FirmwareState::Failed
                        } else {
                            FirmwareState::Updated
                        }),
                        firmware_progress: None::<i32>,
                        firmware_error: failed.then_some(error),
                    })
                    .await?
                }
                _ => {
                    update!(device {
                        firmware_version: Some(version)
                    })
                    .await?
                }
            }
        }
        Reported::Downloading => {
            update!(device {
                firmware_state: Some(FirmwareState::Downloading),
                firmware_progress: status.progress.map(|progress| progress.clamp(0, 100)),
            })
            .await?
        }
        Reported::Installing => {
            update!(device {
                firmware_state: Some(FirmwareState::Installing),
                firmware_progress: Some(100),
            })
            .await?
        }
        Reported::Failed => {
            update!(device {
                firmware_id: None::<u64>,
                firmware_state: Some(FirmwareState::Failed),
                firmware_progress: None::<i32>,
                firmware_error: status.error.map(|error| error.chars().take(255).collect::<String>()),
            })
            .await?
        }
    }
    if device.firmware_id.is_none() {
        rollouts::device_reported(&device).await;
    }
    live::device_changed(&device).await;

    Ok(())
}

async fn target(device: &Device) -> laravel::Result<Option<Firmware>> {
    match device.firmware_id {
        Some(firmware_id) => Firmware::find(firmware_id).await,
        None => Ok(None),
    }
}

fn announcement(device: &Device, firmware: &Firmware) -> Publish {
    let payload = json!({
        "version": firmware.version,
        "size": firmware.size,
        "sha256": firmware.sha256,
        "chunk": CHUNK_SIZE,
    });
    Publish {
        qos: QoS::AtLeastOnce,
        ..Publish::new(firmware_topic(device.id), payload.to_string())
    }
}
