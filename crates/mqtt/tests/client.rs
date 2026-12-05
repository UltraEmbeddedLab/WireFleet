use std::net::SocketAddr;
use std::time::Duration;

use bytes::Bytes;
use tokio::net::TcpListener;
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};
use wirefleet_mqtt::Error;
use wirefleet_mqtt::broker::{AllowAll, Broker, ClientInfo, Config, ConnectRequest, Handler};
use wirefleet_mqtt::client::{Client, Event, Events};
use wirefleet_mqtt::packet::{Connect, Properties, ProtocolVersion, Publish, QoS, ReasonCode, Subscription, Will};

const V311: ProtocolVersion = ProtocolVersion::V311;
const V5: ProtocolVersion = ProtocolVersion::V5;
const WAIT: Duration = Duration::from_secs(3);

struct Guarded;

impl Handler for Guarded {
    async fn authenticate(&self, request: &ConnectRequest<'_>) -> Result<(), ReasonCode> {
        match request.password {
            Some(b"secret") => Ok(()),
            _ => Err(ReasonCode::BadUserNameOrPassword),
        }
    }

    fn can_publish(&self, _client: &ClientInfo, topic: &str) -> bool {
        !topic.starts_with("private/")
    }
}

async fn start<H: Handler>(handler: H, config: Config) -> (Broker<H>, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let broker = Broker::new(config, handler);
    let serving = broker.clone();
    tokio::spawn(async move { serving.serve(listener).await });

    (broker, address)
}

async fn open_broker() -> (Broker<AllowAll>, SocketAddr) {
    start(AllowAll, Config::default()).await
}

async fn connect(address: SocketAddr, protocol: ProtocolVersion, client_id: &str) -> (Client, Events) {
    Client::connect_tcp(address, Connect::new(protocol, client_id))
        .await
        .unwrap()
}

fn with_password(protocol: ProtocolVersion, client_id: &str, password: &'static [u8]) -> Connect {
    Connect {
        username: Some("device".into()),
        password: Some(Bytes::from_static(password)),
        ..Connect::new(protocol, client_id)
    }
}

async fn next_message(events: &mut Events) -> Publish {
    match timeout(WAIT, events.next()).await {
        Ok(Some(Event::Message(publish))) => publish,
        other => panic!("expected a message, got {other:?}"),
    }
}

async fn assert_no_message(events: &mut Events) {
    let next = timeout(Duration::from_millis(300), events.next()).await;
    assert!(next.is_err(), "expected no event, got {next:?}");
}

/// Exchanges messages at every QoS between clients of both protocol versions.
async fn exchange_messages(address: SocketAddr, prefix: &str) {
    for subscriber_version in [V311, V5] {
        for publisher_version in [V311, V5] {
            let (subscriber, mut messages) = connect(address, subscriber_version, &format!("{prefix}-sub")).await;
            let (publisher, _) = connect(address, publisher_version, &format!("{prefix}-pub")).await;
            let filter = format!("{prefix}/+/data");
            let suback = subscriber
                .subscribe([Subscription::new(&filter, QoS::ExactlyOnce)])
                .await
                .unwrap();
            assert_eq!(suback.reasons, [ReasonCode::GrantedQoS2]);

            for qos in [QoS::AtMostOnce, QoS::AtLeastOnce, QoS::ExactlyOnce] {
                let payload = format!("{qos:?} from {publisher_version:?} to {subscriber_version:?}");
                let publish = Publish {
                    qos,
                    ..Publish::new(format!("{prefix}/sensor/data"), payload.clone())
                };
                publisher.publish(publish).await.unwrap();

                let message = next_message(&mut messages).await;
                assert_eq!(message.qos, qos);
                assert_eq!(message.payload, payload.as_bytes());
            }

            publisher.disconnect().await.unwrap();
            subscriber.disconnect().await.unwrap();
        }
    }
}

async fn retained_messages_reach_late_subscribers(address: SocketAddr, prefix: &str) {
    let topic = format!("{prefix}/status");
    let (publisher, _) = connect(address, V311, &format!("{prefix}-retainer")).await;
    let retained = Publish {
        qos: QoS::AtLeastOnce,
        retain: true,
        ..Publish::new(&topic, "online")
    };
    publisher.publish(retained).await.unwrap();

    let (subscriber, mut messages) = connect(address, V5, &format!("{prefix}-late")).await;
    subscriber
        .subscribe([Subscription::new(&topic, QoS::AtLeastOnce)])
        .await
        .unwrap();
    let message = next_message(&mut messages).await;
    assert!(message.retain);
    assert_eq!(message.payload, "online");

    let clear = Publish {
        retain: true,
        ..Publish::new(&topic, "")
    };
    publisher.publish(clear).await.unwrap();
}

#[tokio::test]
async fn exchanges_messages_at_every_qos_in_both_versions() {
    let (_broker, address) = open_broker().await;

    exchange_messages(address, "exchange").await;
}

#[tokio::test]
async fn receives_retained_messages() {
    let (_broker, address) = open_broker().await;

    retained_messages_reach_late_subscribers(address, "retained").await;
}

/// Runs the same exchanges against another broker, such as Mosquitto:
///
/// ```sh
/// docker run --rm -p 1884:1883 eclipse-mosquitto:2 mosquitto -c /mosquitto-no-auth.conf
/// MQTT_INTEROP_BROKER=127.0.0.1:1884 cargo test -p wirefleet-mqtt --test client -- --ignored
/// ```
#[tokio::test]
#[ignore = "needs an external broker in MQTT_INTEROP_BROKER"]
async fn interoperates_with_an_external_broker() {
    let address = std::env::var("MQTT_INTEROP_BROKER")
        .expect("set MQTT_INTEROP_BROKER to host:port")
        .parse()
        .expect("MQTT_INTEROP_BROKER must be an ip:port");

    exchange_messages(address, "wirefleet-interop").await;
    retained_messages_reach_late_subscribers(address, "wirefleet-interop").await;
}

#[tokio::test]
async fn reports_refused_connections() {
    let (_broker, address) = start(Guarded, Config::default()).await;

    for protocol in [V311, V5] {
        let refused = Client::connect_tcp(address, with_password(protocol, "device", b"wrong")).await;
        assert!(matches!(
            refused,
            Err(Error::ConnectionRefused(ReasonCode::BadUserNameOrPassword))
        ));

        let accepted = Client::connect_tcp(address, with_password(protocol, "device", b"secret")).await;
        assert!(accepted.is_ok());
    }
}

#[tokio::test]
async fn mqtt_5_reports_rejected_publishes() {
    let (_broker, address) = start(Guarded, Config::default()).await;
    let (v5, _) = Client::connect_tcp(address, with_password(V5, "v5", b"secret"))
        .await
        .unwrap();
    let (v311, _) = Client::connect_tcp(address, with_password(V311, "v311", b"secret"))
        .await
        .unwrap();
    let secret = Publish {
        qos: QoS::AtLeastOnce,
        ..Publish::new("private/secret", "x")
    };

    assert!(matches!(
        v5.publish(secret.clone()).await,
        Err(Error::Rejected(ReasonCode::NotAuthorized))
    ));
    assert!(v311.publish(secret).await.is_ok());
}

#[tokio::test]
async fn rejects_invalid_requests_before_sending_them() {
    let (_broker, address) = open_broker().await;
    let (client, _) = connect(address, V5, "client").await;

    assert!(matches!(
        client.publish(Publish::new("sensors/#", "x")).await,
        Err(Error::InvalidTopic(_))
    ));
    assert!(matches!(
        client.subscribe(Vec::new()).await,
        Err(Error::InvalidRequest(_))
    ));
    let mut aliased = Publish::new("sensors/data", "x");
    aliased.properties.topic_alias = Some(1);
    assert!(matches!(client.publish(aliased).await, Err(Error::Unsupported(_))));
    assert!(client.is_connected());
}

#[tokio::test]
async fn learns_the_client_id_the_server_assigned() {
    let (_broker, address) = open_broker().await;

    let (client, _) = connect(address, V5, "").await;

    assert!(client.client_id().starts_with("auto-"));
}

#[tokio::test]
async fn pings_keep_an_idle_connection_open() {
    let (_broker, address) = open_broker().await;
    let connect = Connect {
        keep_alive: 1,
        ..Connect::new(V311, "idle")
    };
    let (client, _events) = Client::connect_tcp(address, connect).await.unwrap();

    sleep(Duration::from_millis(2500)).await;

    assert!(client.is_connected());
    client.publish(Publish::new("still/here", "yes")).await.unwrap();
}

#[tokio::test]
async fn reports_when_the_server_disconnects() {
    let (broker, address) = open_broker().await;
    let (v5, mut v5_events) = connect(address, V5, "v5").await;
    let (v311, mut v311_events) = connect(address, V311, "v311").await;

    broker.shutdown();

    assert_eq!(
        timeout(WAIT, v5_events.next()).await.unwrap(),
        Some(Event::Disconnected(Some(ReasonCode::ServerShuttingDown)))
    );
    assert_eq!(
        timeout(WAIT, v311_events.next()).await.unwrap(),
        Some(Event::Disconnected(None))
    );
    assert!(!v5.is_connected());
    assert!(matches!(
        v311.publish(Publish::new("a", "b")).await,
        Err(Error::Disconnected)
    ));
}

#[tokio::test]
async fn holds_publishes_back_to_the_servers_receive_maximum() {
    let (_broker, address) = start(
        AllowAll,
        Config {
            receive_maximum: 1,
            ..Config::default()
        },
    )
    .await;
    let (subscriber, mut messages) = connect(address, V5, "subscriber").await;
    subscriber
        .subscribe([Subscription::new("jobs", QoS::ExactlyOnce)])
        .await
        .unwrap();
    let (publisher, _) = connect(address, V5, "publisher").await;

    let mut publishes = JoinSet::new();
    for job in 0..5 {
        let publisher = publisher.clone();
        publishes.spawn(async move {
            let publish = Publish {
                qos: QoS::ExactlyOnce,
                ..Publish::new("jobs", job.to_string())
            };
            publisher.publish(publish).await
        });
    }

    while let Some(result) = publishes.join_next().await {
        result.unwrap().unwrap();
    }
    for _ in 0..5 {
        next_message(&mut messages).await;
    }
}

#[tokio::test]
async fn disconnecting_ends_the_events_without_publishing_the_will() {
    let (_broker, address) = open_broker().await;
    let (watcher, mut status) = connect(address, V5, "watcher").await;
    watcher
        .subscribe([Subscription::new("status/#", QoS::AtMostOnce)])
        .await
        .unwrap();
    let connect = Connect {
        will: Some(Will {
            topic: "status/device".into(),
            payload: Bytes::from_static(b"offline"),
            qos: QoS::AtMostOnce,
            retain: false,
            properties: Properties::default(),
        }),
        ..Connect::new(V5, "device")
    };
    let (device, mut events) = Client::connect_tcp(address, connect).await.unwrap();

    device.disconnect().await.unwrap();

    assert_eq!(timeout(WAIT, events.next()).await.unwrap(), None);
    assert!(!device.is_connected());
    assert_no_message(&mut status).await;
}

#[tokio::test]
async fn unsubscribing_stops_messages() {
    let (broker, address) = open_broker().await;
    let (client, mut messages) = connect(address, V5, "client").await;
    client
        .subscribe([Subscription::new("news", QoS::AtMostOnce)])
        .await
        .unwrap();

    let unsuback = client.unsubscribe(["news"]).await.unwrap();

    assert_eq!(unsuback.reasons, [ReasonCode::Success]);
    broker.publish(Publish::new("news", "ignored")).unwrap();
    assert_no_message(&mut messages).await;
}

#[tokio::test]
async fn resumes_a_persistent_session() {
    let (broker, address) = open_broker().await;
    let persistent = Connect {
        clean_start: false,
        ..Connect::new(V311, "device")
    };
    let (device, _) = Client::connect_tcp(address, persistent.clone()).await.unwrap();
    device
        .subscribe([Subscription::new("commands", QoS::AtLeastOnce)])
        .await
        .unwrap();
    device.disconnect().await.unwrap();

    broker
        .publish(Publish {
            qos: QoS::AtLeastOnce,
            ..Publish::new("commands", "reboot")
        })
        .unwrap();
    let (device, mut events) = Client::connect_tcp(address, persistent).await.unwrap();

    assert!(device.session_present());
    assert_eq!(next_message(&mut events).await.payload, "reboot");
}
