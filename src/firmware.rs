//! Firmware updates over the air, through the device's own MQTT connection, so they need no other
//! port, protocol or credential. WireFleet announces the image on `devices/{id}/firmware`; the
//! device asks for it one chunk at a time on `devices/{id}/firmware/requests`, gets each on
//! `devices/{id}/firmware/chunks` as a 4-byte big-endian offset followed by the bytes, checks the
//! whole image against the announced SHA-256, and reports how it goes on
//! `devices/{id}/firmware/status`.

use laravel::model::update;
use laravel::storage;
use serde::Deserialize;
use serde_json::json;
use wirefleet_mqtt::packet::{Publish, QoS};

use crate::live;
use crate::models::{Device, Firmware, FirmwareState};
use crate::mqtt::{Server, firmware_chunks_topic, firmware_topic};

/// The bytes a device gets at once: one flash sector of an RP2350.
pub const CHUNK_SIZE: usize = 4096;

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

/// Asks a device to update to a firmware: it gets the announcement now when it's connected, or
/// when it subscribes next.
pub async fn start(mut device: Device, firmware: &Firmware) -> laravel::Result<()> {
    update!(device {
        firmware_id: Some(firmware.id),
        firmware_state: Some(FirmwareState::Pending),
        firmware_progress: None::<i32>,
        firmware_error: None::<String>,
    })
    .await?;
    laravel::resolve::<Server>()
        .await?
        .publish(announcement(&device, firmware));
    live::device_changed(&device).await;

    Ok(())
}

/// Stops asking a device to update.
pub async fn cancel(mut device: Device) -> laravel::Result<()> {
    update!(device {
        firmware_id: None::<u64>,
        firmware_state: None::<FirmwareState>,
        firmware_progress: None::<i32>,
        firmware_error: None::<String>,
    })
    .await?;
    live::device_changed(&device).await;

    Ok(())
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
    let image = storage::get(&firmware.path()).await?;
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
