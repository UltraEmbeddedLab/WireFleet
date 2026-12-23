use std::net::SocketAddr;
use std::time::Duration;

use laravel::http::client::Attachment;
use laravel::model::{create, joined, update};
use laravel::storage;
use laravel::testing::prelude::*;
use sha2::{Digest, Sha256};
use tokio::time::timeout;
use wirefleet_mqtt::client::{Client, Event, Events};
use wirefleet_mqtt::packet::{Connect, ProtocolVersion, Publish, QoS, Subscription};

use app::models::{Device, Firmware, FirmwareState, Membership, User, Workspace, WorkspaceRole};
use app::mqtt::{Server, firmware_chunks_topic, firmware_requests_topic, firmware_status_topic, firmware_topic};

const TOKEN: &str = "wfd_firmware-token";

struct Setup {
    user: User,
    workspace: Workspace,
    device: Device,
}

async fn setup(role: WorkspaceRole) -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(Workspace::members, (&user, joined!(Membership { role })))
        .create()
        .await?;
    let device = create!(Device::factory() {
        workspace: &workspace,
        token_hash: Device::hash_token(TOKEN),
    })
    .await?;

    Ok(Setup {
        user,
        workspace,
        device,
    })
}

/// An image the size of two and a half chunks, with the block marker RP2350 images start with.
fn image() -> Vec<u8> {
    let mut image: Vec<u8> = (0..10_240u32).map(|byte| (byte % 251) as u8).collect();
    image[0x100..0x104].copy_from_slice(&0xffff_ded3_u32.to_le_bytes());
    image
}

async fn firmware(workspace: &Workspace, version: &str, image: &[u8]) -> laravel::Result<Firmware> {
    let firmware = create!(workspace.firmwares() {
        version,
        size: image.len() as i64,
        sha256: hex::encode(Sha256::digest(image)),
    })
    .await?;
    storage::put(&firmware.path(), image.to_vec()).await?;
    Ok(firmware)
}

async fn connect(address: SocketAddr, device: &Device) -> laravel::Result<(Client, Events)> {
    let connect = Connect {
        username: Some(device.id.to_string()),
        password: Some(TOKEN.into()),
        ..Connect::new(ProtocolVersion::V5, device.id.to_string())
    };
    Ok(Client::connect_tcp(address, connect).await?)
}

async fn next_message(events: &mut Events) -> Publish {
    match timeout(Duration::from_secs(3), events.next()).await {
        Ok(Some(Event::Message(publish))) => publish,
        other => panic!("expected a message, got {other:?}"),
    }
}

async fn report(client: &Client, device: &Device, status: serde_json::Value) -> laravel::Result<()> {
    let publish = Publish {
        qos: QoS::AtLeastOnce,
        ..Publish::new(firmware_status_topic(device.id), status.to_string())
    };
    Ok(client.publish(publish).await?)
}

#[laravel::test]
async fn managers_upload_firmware_images(app: Application) -> laravel::Result<()> {
    let Setup { user, workspace, .. } = setup(WorkspaceRole::Admin).await?;
    let disk = storage::fake("local")?;
    let upload = |version: &str, bytes: Vec<u8>| {
        app.post(format!("/workspaces/{}/firmware", workspace.id))
            .acting_as(&user)
            .attach("image", Attachment::from_data(bytes, "pico2w_wirefleet.bin"))
            .form([("version", version)])
    };

    upload("1.1.0", image())
        .await
        .assert_redirect_to(format!("/workspaces/{}/firmware", workspace.id));
    upload("1.1.0", image()).await.assert_invalid(&["version"]);
    upload("1.2.0", vec![0; 8192]).await.assert_invalid(&["image"]);

    let firmware = Firmware::first_where(Firmware::version.eq("1.1.0"))
        .await?
        .expect("the firmware was uploaded");
    assert_eq!(firmware.size, 10_240);
    assert_eq!(firmware.sha256, hex::encode(Sha256::digest(image())));
    disk.assert_exists(&firmware.path()).await;

    app.delete(format!("/firmware/{}", firmware.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    disk.assert_missing(&firmware.path()).await;

    Ok(())
}

#[laravel::test]
async fn members_cannot_manage_firmware(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        device,
    } = setup(WorkspaceRole::Member).await?;
    storage::fake("local")?;
    let firmware = firmware(&workspace, "1.1.0", &image()).await?;

    app.post(format!("/workspaces/{}/firmware", workspace.id))
        .acting_as(&user)
        .attach("image", Attachment::from_data(image(), "image.bin"))
        .form([("version", "1.2.0")])
        .await
        .assert_forbidden();
    app.put(format!("/devices/{}/firmware", device.id))
        .acting_as(&user)
        .form([("firmware_id", firmware.id.to_string())])
        .await
        .assert_forbidden();
    app.delete(format!("/firmware/{}", firmware.id))
        .acting_as(&user)
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn devices_update_through_their_mqtt_connection(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        device,
    } = setup(WorkspaceRole::Admin).await?;
    storage::fake("local")?;
    let image = image();
    let firmware = firmware(&workspace, "1.1.0", &image).await?;
    let address = app.resolve::<Server>().await.start().await?;
    let (client, mut events) = connect(address, &device).await?;
    client
        .subscribe([
            Subscription::new(firmware_topic(device.id), QoS::AtLeastOnce),
            Subscription::new(firmware_chunks_topic(device.id), QoS::AtLeastOnce),
        ])
        .await?;

    app.put(format!("/devices/{}/firmware", device.id))
        .acting_as(&user)
        .form([("firmware_id", firmware.id.to_string())])
        .await
        .assert_redirect_to(format!("/devices/{}", device.id));
    let announcement: serde_json::Value = serde_json::from_slice(&next_message(&mut events).await.payload)?;
    assert_eq!(
        announcement,
        json!({ "version": "1.1.0", "size": 10_240, "sha256": firmware.sha256, "chunk": 4096 })
    );

    let mut received = Vec::new();
    for offset in [0usize, 4096, 8192] {
        let request = Publish {
            qos: QoS::AtLeastOnce,
            ..Publish::new(
                firmware_requests_topic(device.id),
                json!({ "offset": offset }).to_string(),
            )
        };
        client.publish(request).await?;
        let chunk = next_message(&mut events).await.payload;
        assert_eq!(chunk[..4], u32::try_from(offset)?.to_be_bytes());
        received.extend_from_slice(&chunk[4..]);
    }
    assert_eq!(received, image);

    report(&client, &device, json!({ "state": "downloading", "progress": 50 })).await?;
    let downloading = Device::find_or_fail(device.id).await?;
    assert_eq!(downloading.firmware_state, Some(FirmwareState::Downloading));
    assert_eq!(downloading.firmware_progress, Some(50));

    report(&client, &device, json!({ "state": "installing" })).await?;
    report(&client, &device, json!({ "state": "running", "version": "1.1.0" })).await?;
    let updated = Device::find_or_fail(device.id).await?;
    assert_eq!(updated.firmware_state, Some(FirmwareState::Updated));
    assert_eq!(updated.firmware_version.as_deref(), Some("1.1.0"));
    assert_eq!(updated.firmware_id, None);

    Ok(())
}

#[laravel::test]
async fn an_image_is_read_from_the_disk_once(_app: Application) -> laravel::Result<()> {
    let Setup { workspace, .. } = setup(WorkspaceRole::Admin).await?;
    storage::fake("local")?;
    let mut newest = Vec::new();
    for number in 0..5u8 {
        let image = [image(), vec![number]].concat();
        let firmware = firmware(&workspace, &format!("1.{number}.0"), &image).await?;
        let device = create!(Device::factory() {
            workspace: &workspace,
            firmware_id: Some(firmware.id),
        })
        .await?;
        let first = app::firmware::chunk(&device, br#"{"offset":0}"#).await?;
        assert_eq!(first.map(|chunk| chunk.payload.len()), Some(4100));
        storage::delete(&firmware.path()).await?;
        newest.push(device);
    }

    let last = app::firmware::chunk(&newest[4], br#"{"offset":8192}"#).await?;
    assert_eq!(
        last.map(|chunk| chunk.payload[4..].to_vec()),
        Some([&image()[8192..], &[4]].concat())
    );
    // Only the last four stay in memory...
    assert!(app::firmware::chunk(&newest[1], br#"{"offset":0}"#).await?.is_some());
    assert!(app::firmware::chunk(&newest[0], br#"{"offset":0}"#).await.is_err());

    Ok(())
}

#[laravel::test]
async fn devices_that_come_back_on_their_old_firmware_failed_to_update(app: Application) -> laravel::Result<()> {
    let Setup { workspace, device, .. } = setup(WorkspaceRole::Admin).await?;
    storage::fake("local")?;
    let firmware = firmware(&workspace, "1.1.0", &image()).await?;
    let mut waiting = Device::find_or_fail(device.id).await?;
    update!(waiting {
        firmware_id: Some(firmware.id),
        firmware_state: Some(FirmwareState::Installing),
    })
    .await?;
    let address = app.resolve::<Server>().await.start().await?;

    let (client, mut events) = connect(address, &device).await?;
    client
        .subscribe([
            Subscription::new(firmware_topic(device.id), QoS::AtLeastOnce),
            Subscription::new(firmware_chunks_topic(device.id), QoS::AtLeastOnce),
        ])
        .await?;
    let announcement: serde_json::Value = serde_json::from_slice(&next_message(&mut events).await.payload)?;
    assert_eq!(
        announcement["version"], "1.1.0",
        "a device that subscribes learns about its update"
    );

    report(&client, &device, json!({ "state": "running", "version": "1.0.0" })).await?;
    let failed = Device::find_or_fail(device.id).await?;
    assert_eq!(failed.firmware_state, Some(FirmwareState::Failed));
    assert_eq!(failed.firmware_version.as_deref(), Some("1.0.0"));
    assert_eq!(failed.firmware_id, None);
    assert!(
        failed
            .firmware_error
            .is_some_and(|error| error.contains("went back to 1.0.0"))
    );

    Ok(())
}

#[laravel::test]
async fn devices_report_versions_of_at_most_64_characters(_app: Application) -> laravel::Result<()> {
    let device = Device::factory().create().await?;
    let version = format!("1.0.0-{}", "x".repeat(300));
    let status = json!({ "state": "running", "version": version }).to_string();

    app::firmware::record_status(device.clone(), status.as_bytes()).await?;

    let reported = Device::find_or_fail(device.id).await?.firmware_version;
    assert_eq!(reported.map(|version| version.chars().count()), Some(64));

    Ok(())
}
