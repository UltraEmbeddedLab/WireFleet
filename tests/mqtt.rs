use std::net::SocketAddr;
use std::time::Duration;

use laravel::db;
use laravel::model::{create, joined, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;
use tokio::time::timeout;
use wirefleet_mqtt::Error;
use wirefleet_mqtt::client::{Client, Event, Events};
use wirefleet_mqtt::packet::{Connect, ProtocolVersion, Publish, QoS, ReasonCode, Subscription};

use app::models::{Device, Membership, Permission, User, ValueType, Variable, Workspace, WorkspaceRole};
use app::mqtt::{Server, commands_topic, values_topic};

const TOKEN: &str = "wfd_mqtt-token";
const OTHER_TOKEN: &str = "wfd_other-token";
const V311: ProtocolVersion = ProtocolVersion::V311;
const V5: ProtocolVersion = ProtocolVersion::V5;

struct Setup {
    device: Device,
    temperature: Variable,
    relay: Variable,
    other: Device,
}

async fn setup() -> laravel::Result<Setup> {
    let device = create!(Device::factory() { token_hash: Device::hash_token(TOKEN) }).await?;
    let temperature = create!(Variable::factory() {
        device: &device,
        key: "temperature",
        value_type: ValueType::Float,
    })
    .await?;
    let relay = create!(Variable::factory() {
        device: &device,
        key: "relay",
        value_type: ValueType::Boolean,
        permission: Permission::ReadWrite,
    })
    .await?;
    let other = create!(Device::factory() { token_hash: Device::hash_token(OTHER_TOKEN) }).await?;

    Ok(Setup {
        device,
        temperature,
        relay,
        other,
    })
}

async fn start_broker(app: &Application) -> laravel::Result<SocketAddr> {
    app.resolve::<Server>().await.start().await
}

fn as_device(protocol: ProtocolVersion, device: &Device, token: &str) -> Connect {
    Connect {
        username: Some(device.id.to_string()),
        password: Some(token.to_owned().into()),
        ..Connect::new(protocol, device.id.to_string())
    }
}

async fn connect_device(address: SocketAddr, protocol: ProtocolVersion, device: &Device) -> (Client, Events) {
    Client::connect_tcp(address, as_device(protocol, device, TOKEN))
        .await
        .unwrap()
}

fn values(json: Value) -> Publish {
    Publish {
        qos: QoS::AtLeastOnce,
        ..Publish::new("", json.to_string())
    }
}

async fn next_message(events: &mut Events) -> Publish {
    match timeout(Duration::from_secs(3), events.next()).await {
        Ok(Some(Event::Message(publish))) => publish,
        other => panic!("expected a message, got {other:?}"),
    }
}

#[laravel::test]
async fn devices_publish_values_over_mqtt(app: Application) -> laravel::Result<()> {
    let Setup {
        device,
        temperature,
        relay,
        ..
    } = setup().await?;
    let address = start_broker(&app).await?;

    for protocol in [V311, V5] {
        let (client, _) = connect_device(address, protocol, &device).await;
        let publish = Publish {
            topic: values_topic(device.id),
            ..values(json!({ "temperature": 21.5, "relay": true }))
        };
        client.publish(publish).await?;
        client.disconnect().await?;
    }

    let temperature = Variable::find_or_fail(temperature.id).await?;
    let relay = Variable::find_or_fail(relay.id).await?;
    assert_eq!(temperature.last_value, Some(json!(21.5)));
    assert_eq!(relay.last_value, Some(json!(true)));
    assert_eq!(temperature.readings().count().await?, 2);
    assert!(Device::find_or_fail(device.id).await?.last_seen_at.is_some());

    Ok(())
}

#[laravel::test]
async fn mqtt_5_devices_learn_why_their_values_were_rejected(app: Application) -> laravel::Result<()> {
    let Setup {
        device, temperature, ..
    } = setup().await?;
    let address = start_broker(&app).await?;
    let (client, _) = connect_device(address, V5, &device).await;

    for payload in [json!({ "unknown": 1 }), json!({ "temperature": "warm" }), json!([21.5])] {
        let publish = Publish {
            topic: values_topic(device.id),
            ..values(payload)
        };
        assert!(matches!(
            client.publish(publish).await,
            Err(Error::Rejected(ReasonCode::PayloadFormatInvalid))
        ));
    }

    assert_eq!(temperature.readings().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn values_that_cant_be_stored_are_not_acknowledged(app: Application) -> laravel::Result<()> {
    let Setup {
        device, temperature, ..
    } = setup().await?;
    let address = start_broker(&app).await?;
    let publish = || Publish {
        topic: values_topic(device.id),
        ..values(json!({ "temperature": 21.5 }))
    };

    db::query!("ALTER TABLE readings RENAME TO unavailable_readings")
        .statement()
        .await?;
    for protocol in [V311, V5] {
        let (client, _) = connect_device(address, protocol, &device).await;
        assert!(
            !matches!(client.publish(publish()).await, Ok(_) | Err(Error::Rejected(_))),
            "an acknowledgement makes the device forget its values"
        );
    }
    db::query!("ALTER TABLE unavailable_readings RENAME TO readings")
        .statement()
        .await?;

    let (client, _) = connect_device(address, V311, &device).await;
    client.publish(publish()).await?;
    assert_eq!(temperature.readings().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn devices_receive_pending_commands_when_they_subscribe(app: Application) -> laravel::Result<()> {
    let Setup { device, relay, .. } = setup().await?;
    let mut relay = relay;
    update!(relay {
        desired_value: Some(json!(true)),
        desired_value_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let address = start_broker(&app).await?;
    let (client, mut events) = connect_device(address, V311, &device).await;

    let suback = client
        .subscribe([Subscription::new(commands_topic(device.id), QoS::AtLeastOnce)])
        .await?;

    assert_eq!(suback.reasons, [ReasonCode::GrantedQoS1]);
    let command = next_message(&mut events).await;
    assert_eq!(command.qos, QoS::AtLeastOnce);
    assert_eq!(
        serde_json::from_slice::<Value>(&command.payload)?,
        json!({ "relay": true })
    );

    Ok(())
}

#[laravel::test]
async fn connected_devices_receive_desired_values_right_away(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(
            Workspace::members,
            (
                &user,
                joined!(Membership {
                    role: WorkspaceRole::Admin
                }),
            ),
        )
        .create()
        .await?;
    let device = create!(Device::factory() {
        workspace: &workspace,
        token_hash: Device::hash_token(TOKEN),
    })
    .await?;
    let relay = create!(Variable::factory() {
        device: &device,
        key: "relay",
        value_type: ValueType::Boolean,
        permission: Permission::ReadWrite,
    })
    .await?;
    let address = start_broker(&app).await?;
    let (client, mut events) = connect_device(address, V5, &device).await;
    client
        .subscribe([Subscription::new(commands_topic(device.id), QoS::AtLeastOnce)])
        .await?;

    app.put(format!("/variables/{}/desired-value", relay.id))
        .acting_as(&user)
        .json(json!({ "value": false }))
        .await
        .assert_valid(&["value"]);

    let command = next_message(&mut events).await;
    assert_eq!(
        serde_json::from_slice::<Value>(&command.payload)?,
        json!({ "relay": false })
    );

    Ok(())
}

#[laravel::test]
async fn devices_only_use_their_own_topics(app: Application) -> laravel::Result<()> {
    let Setup { device, other, .. } = setup().await?;
    let address = start_broker(&app).await?;
    let (client, _) = connect_device(address, V5, &device).await;

    for filter in [
        commands_topic(other.id),
        "devices/#".to_owned(),
        values_topic(device.id),
    ] {
        let suback = client.subscribe([Subscription::new(filter, QoS::AtMostOnce)]).await?;
        assert_eq!(suback.reasons, [ReasonCode::NotAuthorized]);
    }
    for topic in [values_topic(other.id), commands_topic(device.id)] {
        let publish = Publish {
            topic,
            ..values(json!({ "temperature": 1.0 }))
        };
        assert!(matches!(
            client.publish(publish).await,
            Err(Error::Rejected(ReasonCode::NotAuthorized))
        ));
    }

    Ok(())
}

#[laravel::test]
async fn devices_connect_with_their_id_and_token(app: Application) -> laravel::Result<()> {
    let Setup { device, .. } = setup().await?;
    let address = start_broker(&app).await?;

    let refused = |connect: Connect| async move {
        match Client::connect_tcp(address, connect).await {
            Err(Error::ConnectionRefused(reason)) => reason,
            other => panic!("expected a refused connection, got {:?}", other.map(|_| ())),
        }
    };

    assert_eq!(
        refused(as_device(V5, &device, "wfd_wrong")).await,
        ReasonCode::BadUserNameOrPassword
    );
    assert_eq!(
        refused(as_device(V5, &device, OTHER_TOKEN)).await,
        ReasonCode::BadUserNameOrPassword
    );
    assert_eq!(
        refused(Connect {
            client_id: "someone-else".into(),
            ..as_device(V5, &device, TOKEN)
        })
        .await,
        ReasonCode::ClientIdentifierNotValid
    );
    assert_eq!(
        refused(Connect {
            username: None,
            ..as_device(V5, &device, TOKEN)
        })
        .await,
        ReasonCode::BadUserNameOrPassword
    );

    let (client, _) = connect_device(address, V311, &device).await;
    assert!(client.is_connected());
    assert!(Device::find_or_fail(device.id).await?.last_seen_at.is_some());

    Ok(())
}

#[laravel::test]
async fn devices_lose_their_connection_when_their_token_changes_or_they_are_deleted(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(
            Workspace::members,
            (
                &user,
                joined!(Membership {
                    role: WorkspaceRole::Admin
                }),
            ),
        )
        .create()
        .await?;
    let device = create!(Device::factory() {
        workspace: &workspace,
        token_hash: Device::hash_token(TOKEN),
    })
    .await?;
    let address = start_broker(&app).await?;

    let (_client, mut events) = connect_device(address, V5, &device).await;
    app.put(format!("/devices/{}/token", device.id))
        .acting_as(&user)
        .await
        .assert_ok();

    assert_disconnected(&mut events, ReasonCode::AdministrativeAction).await;
    assert!(matches!(
        Client::connect_tcp(address, as_device(V5, &device, TOKEN)).await,
        Err(Error::ConnectionRefused(ReasonCode::BadUserNameOrPassword))
    ));

    let mut device = Device::find_or_fail(device.id).await?;
    update!(device {
        token_hash: Device::hash_token(TOKEN)
    })
    .await?;
    let (_client, mut events) = connect_device(address, V311, &device).await;
    app.delete(format!("/devices/{}", device.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert_disconnected(&mut events, None).await;

    Ok(())
}

async fn assert_disconnected(events: &mut Events, reason: impl Into<Option<ReasonCode>>) {
    match timeout(Duration::from_secs(3), events.next()).await {
        Ok(Some(Event::Disconnected(got))) => assert_eq!(got, reason.into()),
        other => panic!("expected the broker to disconnect the device, got {other:?}"),
    }
}

#[laravel::test]
async fn devices_publish_a_limited_number_of_values_a_minute(app: Application) -> laravel::Result<()> {
    // The limit gives an attempt back every half second, which a slow machine would see...
    app.freeze_time();
    let Setup {
        device, temperature, ..
    } = setup().await?;
    let address = start_broker(&app).await?;
    let (client, _) = connect_device(address, V5, &device).await;
    let reading = || Publish {
        topic: values_topic(device.id),
        ..values(json!({ "temperature": 20 }))
    };

    for _ in 0..120 {
        client.publish(reading()).await?;
        // A variable has one value at a time...
        app.travel(1.microseconds());
    }
    assert!(matches!(
        client.publish(reading()).await,
        Err(Error::Rejected(ReasonCode::QuotaExceeded))
    ));
    assert_eq!(temperature.readings().count().await?, 120);

    Ok(())
}

#[laravel::test]
async fn devices_cant_publish_retained_messages(app: Application) -> laravel::Result<()> {
    let Setup {
        device, temperature, ..
    } = setup().await?;
    let address = start_broker(&app).await?;

    for protocol in [V311, V5] {
        let (client, _) = connect_device(address, protocol, &device).await;
        let retained = Publish {
            topic: values_topic(device.id),
            retain: true,
            ..values(json!({ "temperature": 20 }))
        };
        assert!(client.publish(retained).await.is_err());
    }
    assert_eq!(temperature.readings().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn devices_publish_values_they_measured_earlier(app: Application) -> laravel::Result<()> {
    let Setup {
        device, temperature, ..
    } = setup().await?;
    let address = start_broker(&app).await?;
    let start = laravel::now().timestamp().as_second() - 600;
    let batch = |at: i64| Publish {
        topic: values_topic(device.id),
        ..values(json!([
            { "at": at, "values": { "temperature": 20 } },
            { "at": at + 10, "values": { "temperature": 21 } },
        ]))
    };

    for protocol in [V311, V5] {
        let (client, _) = connect_device(address, protocol, &device).await;
        client.publish(batch(start)).await?;
        client.disconnect().await?;
    }
    assert_eq!(temperature.readings().count().await?, 2);
    let temperature = Variable::find_or_fail(temperature.id).await?;
    assert_eq!(temperature.last_value, Some(json!(21)));

    let (client, _) = connect_device(address, V5, &device).await;
    assert!(matches!(
        client.publish(batch(0)).await,
        Err(Error::Rejected(ReasonCode::PayloadFormatInvalid))
    ));

    Ok(())
}
