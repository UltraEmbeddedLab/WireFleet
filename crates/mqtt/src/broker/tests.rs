use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::Duration;

use bytes::Bytes;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};

use super::*;
use crate::packet::{Ack, ConnAck, Connect, Disconnect, Packet, Properties, SubAck, Subscribe, Unsubscribe, Will};
use crate::transport::PacketStream;

const V311: ProtocolVersion = ProtocolVersion::V311;
const V5: ProtocolVersion = ProtocolVersion::V5;
const WAIT: Duration = Duration::from_secs(3);

struct TestHandler;

impl Handler for TestHandler {
    async fn authenticate(&self, request: &ConnectRequest<'_>) -> Result<(), ReasonCode> {
        match request.username {
            Some("intruder") => Err(ReasonCode::BadUserNameOrPassword),
            _ => Ok(()),
        }
    }

    fn can_publish(&self, _client: &ClientInfo, topic: &str) -> bool {
        !topic.starts_with("private/")
    }

    fn can_subscribe(&self, _client: &ClientInfo, filter: &str) -> bool {
        !filter.starts_with("private/")
    }

    async fn published(&self, _client: &ClientInfo, publish: &Publish) -> Result<(), ReasonCode> {
        match publish.payload.as_ref() {
            b"invalid" => Err(ReasonCode::PayloadFormatInvalid),
            b"unavailable" => Err(ReasonCode::ServerUnavailable),
            _ => Ok(()),
        }
    }

    async fn subscribed(&self, _client: &ClientInfo, filter: &str) -> Vec<Publish> {
        match filter {
            "greetings" => vec![qos(QoS::AtLeastOnce, Publish::new("greetings", "hello"))],
            _ => Vec::new(),
        }
    }
}

async fn start(config: Config) -> (Broker<TestHandler>, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let broker = Broker::new(config, TestHandler);
    let serving = broker.clone();
    tokio::spawn(async move { serving.serve(listener).await });

    (broker, address)
}

async fn broker() -> (Broker<TestHandler>, SocketAddr) {
    start(Config::default()).await
}

fn qos(qos: QoS, publish: Publish) -> Publish {
    Publish { qos, ..publish }
}

fn persistent(protocol: ProtocolVersion, client_id: &str) -> Connect {
    let mut connect = Connect::new(protocol, client_id);
    connect.clean_start = false;
    if protocol == V5 {
        connect.properties.session_expiry_interval = Some(60);
    }
    connect
}

struct TestClient {
    stream: PacketStream<TcpStream>,
    next_packet_id: u16,
}

impl TestClient {
    async fn open(address: SocketAddr, protocol: ProtocolVersion) -> Self {
        let stream = TcpStream::connect(address).await.unwrap();
        Self {
            stream: PacketStream::new(stream, protocol, usize::MAX),
            next_packet_id: 0,
        }
    }

    async fn connect(address: SocketAddr, connect: Connect) -> (Self, ConnAck) {
        let mut client = Self::open(address, connect.protocol).await;
        client.send(Packet::Connect(Box::new(connect))).await;
        let Packet::ConnAck(connack) = client.receive().await else {
            panic!("expected CONNACK");
        };
        (client, connack)
    }

    async fn connected(address: SocketAddr, protocol: ProtocolVersion, client_id: &str) -> Self {
        Self::connected_with(address, Connect::new(protocol, client_id)).await
    }

    async fn connected_with(address: SocketAddr, connect: Connect) -> Self {
        let (client, connack) = Self::connect(address, connect).await;
        assert_eq!(connack.reason, ReasonCode::Success);
        client
    }

    async fn send(&mut self, packet: Packet) {
        self.stream.write(&packet).await.unwrap();
    }

    async fn receive(&mut self) -> Packet {
        timeout(WAIT, self.stream.read())
            .await
            .expect("timed out waiting for a packet")
            .unwrap()
            .expect("the connection closed")
    }

    async fn receive_publish(&mut self) -> Publish {
        match self.receive().await {
            Packet::Publish(publish) => publish,
            other => panic!("expected PUBLISH, got {other:?}"),
        }
    }

    async fn assert_silent(&mut self) {
        let read = timeout(Duration::from_millis(300), self.stream.read()).await;
        assert!(read.is_err(), "expected nothing, got {read:?}");
    }

    async fn assert_disconnected(&mut self, reason: ReasonCode) {
        assert_eq!(self.receive().await, Packet::Disconnect(Disconnect::new(reason)));
        self.assert_closed().await;
    }

    async fn assert_closed(&mut self) {
        match timeout(WAIT, self.stream.read())
            .await
            .expect("the connection is still open")
        {
            Ok(None) | Err(_) => {}
            Ok(Some(packet)) => panic!("expected the connection to close, got {packet:?}"),
        }
    }

    fn packet_id(&mut self) -> u16 {
        self.next_packet_id += 1;
        self.next_packet_id
    }

    async fn subscribe_with(&mut self, subscription: Subscription, properties: Properties) -> SubAck {
        let packet_id = self.packet_id();
        self.send(Packet::Subscribe(Subscribe {
            packet_id,
            subscriptions: vec![subscription],
            properties,
        }))
        .await;
        let Packet::SubAck(suback) = self.receive().await else {
            panic!("expected SUBACK");
        };
        assert_eq!(suback.packet_id, packet_id);
        suback
    }

    async fn subscribe(&mut self, filter: &str, qos: QoS) -> ReasonCode {
        let suback = self
            .subscribe_with(Subscription::new(filter, qos), Properties::default())
            .await;
        suback.reasons[0]
    }

    /// Publishes and completes the QoS flow, returning the reason of the PUBACK or PUBREC.
    async fn publish(&mut self, mut publish: Publish) -> ReasonCode {
        if publish.qos != QoS::AtMostOnce {
            publish.packet_id = self.packet_id();
        }
        let packet_id = publish.packet_id;
        let qos = publish.qos;
        self.send(Packet::Publish(publish)).await;

        match qos {
            QoS::AtMostOnce => ReasonCode::Success,
            QoS::AtLeastOnce => {
                let Packet::PubAck(ack) = self.receive().await else {
                    panic!("expected PUBACK");
                };
                assert_eq!(ack.packet_id, packet_id);
                ack.reason
            }
            QoS::ExactlyOnce => {
                let Packet::PubRec(ack) = self.receive().await else {
                    panic!("expected PUBREC");
                };
                if ack.reason.is_error() {
                    return ack.reason;
                }
                self.send(Packet::PubRel(Ack::new(packet_id))).await;
                assert_eq!(self.receive().await, Packet::PubComp(Ack::new(packet_id)));
                ack.reason
            }
        }
    }

    async fn disconnect(mut self) {
        self.send(Packet::Disconnect(Disconnect::new(ReasonCode::Success)))
            .await;
        self.assert_closed().await;
    }
}

#[tokio::test]
async fn accepts_both_protocol_versions() {
    let (_broker, address) = broker().await;

    let (_v311, connack) = TestClient::connect(address, Connect::new(V311, "v311")).await;
    assert_eq!(connack, ConnAck::new(ReasonCode::Success, false));

    let (_v5, connack) = TestClient::connect(address, Connect::new(V5, "v5")).await;
    assert_eq!(connack.reason, ReasonCode::Success);
    assert_eq!(connack.properties.receive_maximum, Some(100));
    assert_eq!(connack.properties.maximum_packet_size, Some(1024 * 1024));
    assert_eq!(connack.properties.topic_alias_maximum, Some(16));
    assert_eq!(connack.properties.shared_subscription_available, Some(false));
    assert_eq!(connack.properties.subscription_identifiers_available, Some(true));
}

#[tokio::test]
async fn refuses_rejected_credentials() {
    let (_broker, address) = broker().await;
    let mut connect = Connect::new(V311, "client");
    connect.username = Some("intruder".into());

    let (mut client, connack) = TestClient::connect(address, connect).await;

    assert_eq!(connack, ConnAck::new(ReasonCode::BadUserNameOrPassword, false));
    client.assert_closed().await;
}

#[tokio::test]
async fn refuses_wills_on_topics_the_client_may_not_publish_to() {
    let (_broker, address) = broker().await;
    let mut connect = Connect::new(V5, "client");
    connect.will = Some(Will {
        topic: "private/status".into(),
        payload: Bytes::from_static(b"gone"),
        qos: QoS::AtMostOnce,
        retain: false,
        properties: Properties::default(),
    });

    let (_client, connack) = TestClient::connect(address, connect).await;

    assert_eq!(connack.reason, ReasonCode::NotAuthorized);
}

#[tokio::test]
async fn refuses_unsupported_protocol_levels() {
    let (_broker, address) = broker().await;
    let mut stream = TcpStream::connect(address).await.unwrap();
    let mqtt_31 = [
        0x10, 0x0E, 0x00, 0x06, b'M', b'Q', b'I', b's', b'd', b'p', 0x03, 0x02, 0x00, 0x3C, 0x00, 0x00,
    ];
    stream.write_all(&mqtt_31).await.unwrap();
    let mut client = TestClient {
        stream: PacketStream::new(stream, V311, usize::MAX),
        next_packet_id: 0,
    };

    assert_eq!(
        client.receive().await,
        Packet::ConnAck(ConnAck::new(ReasonCode::UnsupportedProtocolVersion, false))
    );
    client.assert_closed().await;
}

#[tokio::test]
async fn closes_connections_that_do_not_start_with_connect() {
    let (_broker, address) = broker().await;
    let mut client = TestClient::open(address, V311).await;

    client.send(Packet::PingReq).await;

    client.assert_closed().await;
}

#[tokio::test]
async fn assigns_client_ids_to_clients_without_one() {
    let (_broker, address) = broker().await;

    let (_client, connack) = TestClient::connect(address, Connect::new(V5, "")).await;
    let assigned = connack.properties.assigned_client_identifier.unwrap();
    assert!(assigned.starts_with("auto-"));

    let (_client, connack) = TestClient::connect(address, Connect::new(V311, "")).await;
    assert_eq!(connack.reason, ReasonCode::Success);

    let (_client, connack) = TestClient::connect(address, persistent(V311, "")).await;
    assert_eq!(connack.reason, ReasonCode::ClientIdentifierNotValid);
}

#[tokio::test]
async fn answers_pings() {
    let (_broker, address) = broker().await;
    let mut client = TestClient::connected(address, V311, "client").await;

    client.send(Packet::PingReq).await;

    assert_eq!(client.receive().await, Packet::PingResp);
}

#[tokio::test]
async fn delivers_messages_at_the_lower_of_the_published_and_granted_qos() {
    let (_broker, address) = broker().await;
    let mut subscriber = TestClient::connected(address, V311, "subscriber").await;
    let mut publisher = TestClient::connected(address, V5, "publisher").await;
    assert_eq!(
        subscriber.subscribe("sensors/+", QoS::AtLeastOnce).await,
        ReasonCode::GrantedQoS1
    );

    publisher
        .publish(qos(QoS::ExactlyOnce, Publish::new("sensors/a", "1")))
        .await;
    publisher.publish(Publish::new("sensors/b", "2")).await;

    let first = subscriber.receive_publish().await;
    assert_eq!((first.topic.as_str(), first.qos), ("sensors/a", QoS::AtLeastOnce));
    subscriber.send(Packet::PubAck(Ack::new(first.packet_id))).await;
    let second = subscriber.receive_publish().await;
    assert_eq!((second.topic.as_str(), second.qos), ("sensors/b", QoS::AtMostOnce));
}

#[tokio::test]
async fn delivers_exactly_once_through_the_full_qos_2_flow() {
    let (_broker, address) = broker().await;
    let mut subscriber = TestClient::connected(address, V5, "subscriber").await;
    let mut publisher = TestClient::connected(address, V311, "publisher").await;
    subscriber.subscribe("orders", QoS::ExactlyOnce).await;

    let order = qos(QoS::ExactlyOnce, Publish::new("orders", "42"));
    publisher
        .send(Packet::Publish(Publish {
            packet_id: 7,
            ..order.clone()
        }))
        .await;
    assert_eq!(publisher.receive().await, Packet::PubRec(Ack::new(7)));
    publisher
        .send(Packet::Publish(Publish {
            dup: true,
            packet_id: 7,
            ..order
        }))
        .await;
    assert_eq!(publisher.receive().await, Packet::PubRec(Ack::new(7)));
    publisher.send(Packet::PubRel(Ack::new(7))).await;
    assert_eq!(publisher.receive().await, Packet::PubComp(Ack::new(7)));

    let delivered = subscriber.receive_publish().await;
    assert_eq!(
        (delivered.qos, delivered.payload.as_ref()),
        (QoS::ExactlyOnce, &b"42"[..])
    );
    subscriber.send(Packet::PubRec(Ack::new(delivered.packet_id))).await;
    assert_eq!(
        subscriber.receive().await,
        Packet::PubRel(Ack::new(delivered.packet_id))
    );
    subscriber.send(Packet::PubComp(Ack::new(delivered.packet_id))).await;
    subscriber.assert_silent().await;
}

#[tokio::test]
async fn answers_unknown_releases_with_packet_identifier_not_found() {
    let (_broker, address) = broker().await;
    let mut client = TestClient::connected(address, V5, "client").await;

    client.send(Packet::PubRel(Ack::new(99))).await;

    assert_eq!(
        client.receive().await,
        Packet::PubComp(Ack::with_reason(99, ReasonCode::PacketIdentifierNotFound))
    );
}

#[tokio::test]
async fn retained_messages_reach_new_subscribers_until_cleared() {
    let (_broker, address) = broker().await;
    let mut publisher = TestClient::connected(address, V311, "publisher").await;
    let retained = Publish {
        retain: true,
        ..Publish::new("devices/1/status", "online")
    };
    publisher.publish(qos(QoS::AtLeastOnce, retained)).await;

    let mut early = TestClient::connected(address, V311, "early").await;
    early.subscribe("devices/+/status", QoS::AtLeastOnce).await;
    let message = early.receive_publish().await;
    assert!(message.retain);
    assert_eq!(message.payload.as_ref(), b"online");

    let clear = Publish {
        retain: true,
        ..Publish::new("devices/1/status", "")
    };
    publisher.publish(qos(QoS::AtLeastOnce, clear)).await;
    let cleared = early.receive_publish().await;
    assert!(!cleared.retain);
    early.send(Packet::PubAck(Ack::new(cleared.packet_id))).await;

    let mut late = TestClient::connected(address, V311, "late").await;
    late.subscribe("devices/#", QoS::AtLeastOnce).await;
    late.assert_silent().await;
}

#[tokio::test]
async fn forwarded_messages_keep_the_retain_flag_only_when_retained_as_published() {
    let (_broker, address) = broker().await;
    let mut plain = TestClient::connected(address, V5, "plain").await;
    let mut as_published = TestClient::connected(address, V5, "as-published").await;
    plain.subscribe("news", QoS::AtMostOnce).await;
    let mut subscription = Subscription::new("news", QoS::AtMostOnce);
    subscription.options.retain_as_published = true;
    as_published.subscribe_with(subscription, Properties::default()).await;

    let mut publisher = TestClient::connected(address, V5, "publisher").await;
    publisher
        .publish(Publish {
            retain: true,
            ..Publish::new("news", "headline")
        })
        .await;

    assert!(!plain.receive_publish().await.retain);
    assert!(as_published.receive_publish().await.retain);
}

#[tokio::test]
async fn retain_handling_controls_retained_messages_on_subscribe() {
    let (broker, address) = broker().await;
    broker
        .publish(Publish {
            retain: true,
            ..Publish::new("config", "v1")
        })
        .unwrap();
    let mut client = TestClient::connected(address, V5, "client").await;

    let mut never = Subscription::new("config", QoS::AtMostOnce);
    never.options.retain_handling = RetainHandling::Never;
    client.subscribe_with(never, Properties::default()).await;
    client.assert_silent().await;

    let mut new_only = Subscription::new("config", QoS::AtMostOnce);
    new_only.options.retain_handling = RetainHandling::OnNewSubscription;
    client.subscribe_with(new_only, Properties::default()).await;
    client.assert_silent().await;

    client.subscribe("config", QoS::AtMostOnce).await;
    assert_eq!(client.receive_publish().await.payload.as_ref(), b"v1");
}

#[tokio::test]
async fn publishes_the_will_when_a_connection_drops() {
    let (_broker, address) = broker().await;
    let mut watcher = TestClient::connected(address, V311, "watcher").await;
    watcher.subscribe("status/#", QoS::AtMostOnce).await;

    let mut connect = Connect::new(V311, "device");
    connect.will = Some(Will {
        topic: "status/device".into(),
        payload: Bytes::from_static(b"offline"),
        qos: QoS::AtMostOnce,
        retain: false,
        properties: Properties::default(),
    });
    let device = TestClient::connected_with(address, connect.clone()).await;
    drop(device);

    assert_eq!(watcher.receive_publish().await.payload.as_ref(), b"offline");

    let device = TestClient::connected_with(address, connect).await;
    device.disconnect().await;
    watcher.assert_silent().await;
}

#[tokio::test]
async fn delays_the_will_and_skips_it_when_the_session_resumes() {
    let (_broker, address) = broker().await;
    let mut watcher = TestClient::connected(address, V5, "watcher").await;
    watcher.subscribe("status/#", QoS::AtMostOnce).await;

    let mut connect = persistent(V5, "device");
    let will_properties = Properties {
        will_delay_interval: Some(1),
        ..Properties::default()
    };
    connect.will = Some(Will {
        topic: "status/device".into(),
        payload: Bytes::from_static(b"offline"),
        qos: QoS::AtMostOnce,
        retain: false,
        properties: will_properties,
    });

    drop(TestClient::connected_with(address, connect.clone()).await);
    sleep(Duration::from_millis(200)).await;
    let _back = TestClient::connected_with(address, persistent(V5, "device")).await;
    sleep(Duration::from_millis(1200)).await;
    watcher.assert_silent().await;

    drop(TestClient::connected_with(address, connect).await);
    watcher.assert_silent().await;
    sleep(Duration::from_millis(1000)).await;
    assert_eq!(watcher.receive_publish().await.payload.as_ref(), b"offline");
}

#[tokio::test]
async fn persistent_sessions_queue_qos_1_and_2_messages_while_offline() {
    let (broker, address) = broker().await;
    let mut device = TestClient::connected_with(address, persistent(V311, "device")).await;
    device.subscribe("commands", QoS::AtLeastOnce).await;
    device.disconnect().await;

    broker.publish(Publish::new("commands", "dropped")).unwrap();
    broker
        .publish(qos(QoS::AtLeastOnce, Publish::new("commands", "kept")))
        .unwrap();

    let (mut device, connack) = TestClient::connect(address, persistent(V311, "device")).await;
    assert!(connack.session_present);
    let queued = device.receive_publish().await;
    assert_eq!(queued.payload.as_ref(), b"kept");
    device.send(Packet::PubAck(Ack::new(queued.packet_id))).await;
    device.assert_silent().await;
}

#[tokio::test]
async fn resends_unacknowledged_messages_when_the_session_resumes() {
    let (broker, address) = broker().await;
    let mut device = TestClient::connected_with(address, persistent(V5, "device")).await;
    device.subscribe("commands", QoS::AtLeastOnce).await;
    broker
        .publish(qos(QoS::AtLeastOnce, Publish::new("commands", "reboot")))
        .unwrap();
    let first = device.receive_publish().await;
    drop(device);

    let (mut device, connack) = TestClient::connect(address, persistent(V5, "device")).await;

    assert!(connack.session_present);
    let resent = device.receive_publish().await;
    assert!(resent.dup);
    assert_eq!(resent.packet_id, first.packet_id);
    assert_eq!(resent.payload.as_ref(), b"reboot");
}

#[tokio::test]
async fn clean_start_discards_the_previous_session() {
    let (broker, address) = broker().await;
    let mut device = TestClient::connected_with(address, persistent(V311, "device")).await;
    device.subscribe("commands", QoS::AtLeastOnce).await;
    device.disconnect().await;

    let (mut device, connack) = TestClient::connect(address, Connect::new(V311, "device")).await;
    assert!(!connack.session_present);

    broker
        .publish(qos(QoS::AtLeastOnce, Publish::new("commands", "lost")))
        .unwrap();
    device.assert_silent().await;
}

#[tokio::test]
async fn sessions_expire_after_their_expiry_interval() {
    let (_broker, address) = broker().await;
    let mut connect = persistent(V5, "device");
    connect.properties.session_expiry_interval = Some(1);
    TestClient::connected_with(address, connect.clone())
        .await
        .disconnect()
        .await;

    sleep(Duration::from_millis(1300)).await;
    let (_device, connack) = TestClient::connect(address, connect).await;

    assert!(!connack.session_present);
}

#[tokio::test]
async fn a_new_connection_takes_the_session_over() {
    let (_broker, address) = broker().await;
    let mut first = TestClient::connected(address, V5, "device").await;

    let mut second = TestClient::connected(address, V5, "device").await;

    first.assert_disconnected(ReasonCode::SessionTakenOver).await;
    second.send(Packet::PingReq).await;
    assert_eq!(second.receive().await, Packet::PingResp);
}

#[tokio::test]
async fn the_application_disconnects_clients_and_ends_their_sessions() {
    let (broker, address) = broker().await;
    let mut device = TestClient::connected_with(address, persistent(V5, "device")).await;
    device.subscribe("commands", QoS::AtLeastOnce).await;

    assert!(broker.disconnect("device"));

    device.assert_disconnected(ReasonCode::AdministrativeAction).await;
    let (_device, connack) = TestClient::connect(address, persistent(V5, "device")).await;
    assert!(!connack.session_present);
    assert!(!broker.disconnect("unknown"));
}

#[tokio::test]
async fn closes_connections_that_stay_silent_beyond_the_keep_alive() {
    let (_broker, address) = broker().await;
    let mut connect = Connect::new(V5, "sleepy");
    connect.keep_alive = 1;
    let mut client = TestClient::connected_with(address, connect).await;

    sleep(Duration::from_millis(1000)).await;
    client.send(Packet::PingReq).await;
    assert_eq!(client.receive().await, Packet::PingResp);

    client.assert_disconnected(ReasonCode::KeepAliveTimeout).await;
}

#[tokio::test]
async fn overrides_the_keep_alive_of_mqtt_5_clients() {
    let (_broker, address) = start(Config {
        max_keep_alive: Some(30),
        ..Config::default()
    })
    .await;

    let mut brief = Connect::new(V5, "brief");
    brief.keep_alive = 20;
    let (_client, connack) = TestClient::connect(address, brief).await;
    assert_eq!(connack.properties.server_keep_alive, None);

    let (_client, connack) = TestClient::connect(address, Connect::new(V5, "long")).await;
    assert_eq!(connack.properties.server_keep_alive, Some(30));

    let mut forever = Connect::new(V5, "forever");
    forever.keep_alive = 0;
    let (_client, connack) = TestClient::connect(address, forever).await;
    assert_eq!(connack.properties.server_keep_alive, Some(30));
}

#[tokio::test]
async fn refuses_unauthorized_or_invalid_subscriptions() {
    let (_broker, address) = broker().await;
    let mut v5 = TestClient::connected(address, V5, "v5").await;
    let mut v311 = TestClient::connected(address, V311, "v311").await;

    assert_eq!(
        v5.subscribe("private/#", QoS::AtLeastOnce).await,
        ReasonCode::NotAuthorized
    );
    assert_eq!(
        v5.subscribe("a/#/b", QoS::AtLeastOnce).await,
        ReasonCode::TopicFilterInvalid
    );
    assert_eq!(
        v5.subscribe("$share/group/a", QoS::AtLeastOnce).await,
        ReasonCode::SharedSubscriptionsNotSupported
    );
    assert_eq!(
        v311.subscribe("private/#", QoS::AtLeastOnce).await,
        ReasonCode::UnspecifiedError
    );
}

#[tokio::test]
async fn refuses_unauthorized_publishes() {
    let (_broker, address) = broker().await;
    let mut spy = TestClient::connected(address, V311, "spy").await;
    spy.subscribe("#", QoS::AtLeastOnce).await;
    let mut v5 = TestClient::connected(address, V5, "v5").await;
    let mut v311 = TestClient::connected(address, V311, "v311").await;

    let secret = qos(QoS::AtLeastOnce, Publish::new("private/secret", "x"));
    assert_eq!(v5.publish(secret.clone()).await, ReasonCode::NotAuthorized);
    assert_eq!(v311.publish(secret).await, ReasonCode::Success);
    assert_eq!(
        v5.publish(qos(QoS::ExactlyOnce, Publish::new("$SYS/fake", "x"))).await,
        ReasonCode::NotAuthorized
    );

    spy.assert_silent().await;
}

#[tokio::test]
async fn wildcard_subscriptions_do_not_receive_dollar_topics() {
    let (broker, address) = broker().await;
    let mut everything = TestClient::connected(address, V311, "everything").await;
    let mut system = TestClient::connected(address, V311, "system").await;
    everything.subscribe("#", QoS::AtMostOnce).await;
    system.subscribe("$SYS/#", QoS::AtMostOnce).await;

    broker.publish(Publish::new("$SYS/uptime", "1")).unwrap();

    assert_eq!(system.receive_publish().await.topic, "$SYS/uptime");
    everything.assert_silent().await;
}

#[tokio::test]
async fn the_handler_can_reject_messages() {
    let (_broker, address) = broker().await;
    let mut subscriber = TestClient::connected(address, V311, "subscriber").await;
    subscriber.subscribe("values", QoS::AtLeastOnce).await;
    let mut publisher = TestClient::connected(address, V5, "publisher").await;

    let reason = publisher
        .publish(qos(QoS::AtLeastOnce, Publish::new("values", "invalid")))
        .await;

    assert_eq!(reason, ReasonCode::PayloadFormatInvalid);
    subscriber.assert_silent().await;
}

#[tokio::test]
async fn messages_the_handler_cant_take_now_stay_unacknowledged() {
    let (_broker, address) = broker().await;

    for protocol in [V311, V5] {
        for level in [QoS::AtLeastOnce, QoS::ExactlyOnce] {
            let device = format!("device-{protocol:?}-{level:?}");
            let mut subscriber = TestClient::connected(address, protocol, "subscriber").await;
            subscriber.subscribe("values", QoS::AtLeastOnce).await;
            let publish = |payload: &'static str| {
                Packet::Publish(Publish {
                    packet_id: 7,
                    ..qos(level, Publish::new("values", payload))
                })
            };

            let mut client = TestClient::connected_with(address, persistent(protocol, &device)).await;
            client.send(publish("unavailable")).await;
            match protocol {
                V5 => client.assert_disconnected(ReasonCode::ServerBusy).await,
                _ => client.assert_closed().await,
            }

            // Sent again with the same packet identifier, it isn't mistaken for a duplicate...
            let mut client = TestClient::connected_with(address, persistent(protocol, &device)).await;
            client.send(publish("21.5")).await;
            assert_eq!(subscriber.receive_publish().await.payload, "21.5");
            assert!(matches!(client.receive().await, Packet::PubAck(_) | Packet::PubRec(_)));
        }
    }
}

#[tokio::test]
async fn the_handler_can_send_messages_after_a_subscription() {
    let (_broker, address) = broker().await;
    let mut client = TestClient::connected(address, V311, "client").await;

    client.subscribe("greetings", QoS::AtMostOnce).await;

    let greeting = client.receive_publish().await;
    assert_eq!(
        (greeting.payload.as_ref(), greeting.qos),
        (&b"hello"[..], QoS::AtMostOnce)
    );
}

#[tokio::test]
async fn no_local_subscriptions_skip_the_clients_own_messages() {
    let (_broker, address) = broker().await;
    let mut client = TestClient::connected(address, V5, "client").await;
    let mut subscription = Subscription::new("chat", QoS::AtMostOnce);
    subscription.options.no_local = true;
    client.subscribe_with(subscription, Properties::default()).await;

    client.publish(Publish::new("chat", "me")).await;

    client.assert_silent().await;
}

#[tokio::test]
async fn overlapping_subscriptions_deliver_once_with_every_identifier() {
    let (_broker, address) = broker().await;
    let mut client = TestClient::connected(address, V5, "client").await;
    let first = Properties {
        subscription_identifiers: vec![1],
        ..Properties::default()
    };
    client
        .subscribe_with(Subscription::new("home/+/temperature", QoS::AtMostOnce), first)
        .await;
    let second = Properties {
        subscription_identifiers: vec![2],
        ..Properties::default()
    };
    client
        .subscribe_with(Subscription::new("home/#", QoS::AtLeastOnce), second)
        .await;
    let mut publisher = TestClient::connected(address, V5, "publisher").await;

    publisher
        .publish(qos(QoS::ExactlyOnce, Publish::new("home/kitchen/temperature", "21")))
        .await;

    let mut message = client.receive_publish().await;
    assert_eq!(message.qos, QoS::AtLeastOnce);
    message.properties.subscription_identifiers.sort_unstable();
    assert_eq!(message.properties.subscription_identifiers, [1, 2]);
    client.send(Packet::PubAck(Ack::new(message.packet_id))).await;
    client.assert_silent().await;
}

#[tokio::test]
async fn resolves_topic_aliases() {
    let (_broker, address) = broker().await;
    let mut subscriber = TestClient::connected(address, V5, "subscriber").await;
    subscriber.subscribe("sensors/#", QoS::AtMostOnce).await;
    let mut publisher = TestClient::connected(address, V5, "publisher").await;

    let mut first = Publish::new("sensors/temperature", "20");
    first.properties.topic_alias = Some(3);
    publisher.publish(first).await;
    let mut second = Publish::new("", "21");
    second.properties.topic_alias = Some(3);
    publisher.publish(second).await;

    for payload in ["20", "21"] {
        let message = subscriber.receive_publish().await;
        assert_eq!(message.topic, "sensors/temperature");
        assert_eq!(message.payload.as_ref(), payload.as_bytes());
        assert_eq!(message.properties.topic_alias, None);
    }

    let mut unknown = Publish::new("", "22");
    unknown.properties.topic_alias = Some(4);
    publisher.send(Packet::Publish(unknown)).await;
    publisher.assert_disconnected(ReasonCode::ProtocolError).await;
}

#[tokio::test]
async fn closes_connections_that_send_packets_above_the_maximum_size() {
    let (_broker, address) = start(Config {
        max_packet_size: 64,
        ..Config::default()
    })
    .await;
    let mut client = TestClient::connected(address, V5, "client").await;

    client.send(Packet::Publish(Publish::new("big", vec![0; 100]))).await;

    client.assert_disconnected(ReasonCode::PacketTooLarge).await;
}

#[tokio::test]
async fn skips_messages_larger_than_the_client_accepts() {
    let (broker, address) = broker().await;
    let mut connect = Connect::new(V5, "small");
    connect.properties.maximum_packet_size = Some(64);
    let mut client = TestClient::connected_with(address, connect).await;
    client.subscribe("data", QoS::AtMostOnce).await;

    broker.publish(Publish::new("data", vec![0; 100])).unwrap();
    broker.publish(Publish::new("data", "small")).unwrap();

    assert_eq!(client.receive_publish().await.payload.as_ref(), b"small");
}

#[tokio::test]
async fn respects_the_receive_maximum_of_mqtt_5_clients() {
    let (broker, address) = broker().await;
    let mut connect = Connect::new(V5, "slow");
    connect.properties.receive_maximum = Some(1);
    let mut client = TestClient::connected_with(address, connect).await;
    client.subscribe("jobs", QoS::AtLeastOnce).await;

    for job in ["1", "2"] {
        broker
            .publish(qos(QoS::AtLeastOnce, Publish::new("jobs", job)))
            .unwrap();
    }

    let first = client.receive_publish().await;
    client.assert_silent().await;
    client.send(Packet::PubAck(Ack::new(first.packet_id))).await;
    assert_eq!(client.receive_publish().await.payload.as_ref(), b"2");
}

#[tokio::test]
async fn unsubscribing_stops_deliveries() {
    let (broker, address) = broker().await;
    let mut client = TestClient::connected(address, V5, "client").await;
    client.subscribe("news", QoS::AtMostOnce).await;

    client
        .send(Packet::Unsubscribe(Unsubscribe {
            packet_id: 9,
            filters: vec!["news".into(), "never".into()],
            properties: Properties::default(),
        }))
        .await;
    let Packet::UnsubAck(unsuback) = client.receive().await else {
        panic!("expected UNSUBACK");
    };
    assert_eq!(
        unsuback.reasons,
        [ReasonCode::Success, ReasonCode::NoSubscriptionExisted]
    );

    broker.publish(Publish::new("news", "ignored")).unwrap();
    client.assert_silent().await;
}

#[tokio::test]
async fn reports_the_connected_clients() {
    let (broker, address) = broker().await;
    let _online = TestClient::connected(address, V311, "online").await;
    TestClient::connected_with(address, persistent(V311, "offline"))
        .await
        .disconnect()
        .await;

    assert_eq!(broker.connected_clients(), ["online"]);
}

#[tokio::test]
async fn shutting_down_disconnects_every_client() {
    let (broker, address) = broker().await;
    let mut v5 = TestClient::connected(address, V5, "v5").await;
    let mut v311 = TestClient::connected(address, V311, "v311").await;

    broker.shutdown();

    v5.assert_disconnected(ReasonCode::ServerShuttingDown).await;
    v311.assert_closed().await;
}

fn will(topic: &str, delay: u32) -> Will {
    Will {
        topic: topic.into(),
        payload: Bytes::from_static(b"offline"),
        qos: QoS::AtMostOnce,
        retain: false,
        properties: Properties {
            will_delay_interval: (delay > 0).then_some(delay),
            ..Properties::default()
        },
    }
}

async fn watch_status(address: SocketAddr) -> TestClient {
    let mut watcher = TestClient::connected(address, V5, "watcher").await;
    watcher.subscribe("status/#", QoS::AtMostOnce).await;
    watcher
}

#[tokio::test]
async fn a_clean_session_ends_when_another_connection_takes_its_client_id() {
    let (_broker, address) = broker().await;
    let mut first = TestClient::connected(address, V311, "device").await;
    first.subscribe("commands", QoS::AtLeastOnce).await;

    let (_second, connack) = TestClient::connect(address, persistent(V311, "device")).await;

    assert!(!connack.session_present);
}

#[tokio::test]
async fn another_user_cannot_resume_a_session() {
    let (_broker, address) = broker().await;
    let alice = Connect {
        username: Some("alice".into()),
        ..persistent(V5, "shared-id")
    };
    TestClient::connected_with(address, alice).await.disconnect().await;

    let mallory = Connect {
        username: Some("mallory".into()),
        ..persistent(V5, "shared-id")
    };
    let (_client, connack) = TestClient::connect(address, mallory).await;

    assert!(!connack.session_present);
}

#[tokio::test]
async fn a_takeover_publishes_a_will_without_delay() {
    let (_broker, address) = broker().await;
    let mut watcher = watch_status(address).await;
    let connect = Connect {
        will: Some(will("status/device", 0)),
        ..Connect::new(V5, "device")
    };
    let mut first = TestClient::connected_with(address, connect).await;

    let _second = TestClient::connected(address, V5, "device").await;

    first.assert_disconnected(ReasonCode::SessionTakenOver).await;
    assert_eq!(watcher.receive_publish().await.payload, "offline");
}

#[tokio::test]
async fn resuming_within_the_will_delay_cancels_the_will_for_good() {
    let (_broker, address) = broker().await;
    let mut watcher = watch_status(address).await;
    let connect = Connect {
        will: Some(will("status/device", 1)),
        ..persistent(V5, "device")
    };
    drop(TestClient::connected_with(address, connect).await);
    sleep(Duration::from_millis(200)).await;

    let mut short_lived = persistent(V5, "device");
    short_lived.properties.session_expiry_interval = Some(0);
    TestClient::connected_with(address, short_lived)
        .await
        .disconnect()
        .await;

    sleep(Duration::from_millis(1500)).await;
    watcher.assert_silent().await;
}

#[tokio::test]
async fn a_clean_start_publishes_the_delayed_will_of_the_session_it_ends() {
    let (_broker, address) = broker().await;
    let mut watcher = watch_status(address).await;
    let connect = Connect {
        will: Some(will("status/device", 30)),
        ..persistent(V5, "device")
    };
    drop(TestClient::connected_with(address, connect).await);
    sleep(Duration::from_millis(200)).await;

    let _fresh = TestClient::connected(address, V5, "device").await;

    assert_eq!(watcher.receive_publish().await.payload, "offline");
}

#[tokio::test]
async fn limits_the_subscriptions_of_a_client() {
    let (_broker, address) = start(Config {
        max_subscriptions: 2,
        ..Config::default()
    })
    .await;
    let mut client = TestClient::connected(address, V5, "client").await;

    assert_eq!(client.subscribe("a", QoS::AtMostOnce).await, ReasonCode::Success);
    assert_eq!(client.subscribe("b", QoS::AtMostOnce).await, ReasonCode::Success);
    assert_eq!(client.subscribe("a", QoS::AtLeastOnce).await, ReasonCode::GrantedQoS1);
    assert_eq!(client.subscribe("c", QoS::AtMostOnce).await, ReasonCode::QuotaExceeded);
}

#[tokio::test]
async fn expired_retained_messages_free_their_place() {
    let (_broker, address) = start(Config {
        max_retained_messages: 1,
        ..Config::default()
    })
    .await;
    let mut publisher = TestClient::connected(address, V5, "publisher").await;
    let mut expiring = Publish {
        qos: QoS::AtLeastOnce,
        retain: true,
        ..Publish::new("first", "1")
    };
    expiring.properties.message_expiry_interval = Some(1);
    assert_eq!(publisher.publish(expiring).await, ReasonCode::Success);

    let second = Publish {
        qos: QoS::AtLeastOnce,
        retain: true,
        ..Publish::new("second", "2")
    };
    assert_eq!(publisher.publish(second.clone()).await, ReasonCode::QuotaExceeded);

    sleep(Duration::from_millis(1300)).await;
    assert_eq!(publisher.publish(second).await, ReasonCode::Success);
}

#[tokio::test]
async fn no_local_subscriptions_skip_retained_messages_the_client_published() {
    let (_broker, address) = broker().await;
    let mut client = TestClient::connected(address, V5, "client").await;
    client
        .publish(Publish {
            retain: true,
            ..Publish::new("state", "mine")
        })
        .await;

    let mut subscription = Subscription::new("state", QoS::AtMostOnce);
    subscription.options.no_local = true;
    client.subscribe_with(subscription, Properties::default()).await;

    client.assert_silent().await;
}

#[tokio::test]
async fn clients_may_not_send_subscription_identifiers() {
    let (_broker, address) = broker().await;
    let mut client = TestClient::connected(address, V5, "client").await;
    let mut publish = Publish::new("a", "b");
    publish.properties.subscription_identifiers = vec![1];

    client.send(Packet::Publish(publish)).await;

    client.assert_disconnected(ReasonCode::ProtocolError).await;
}

#[tokio::test]
async fn refuses_topics_deeper_than_the_level_limit() {
    let (_broker, address) = broker().await;
    let mut client = TestClient::connected(address, V5, "client").await;
    let too_deep = vec!["level"; topic::MAX_LEVELS + 1].join("/");

    assert_eq!(
        client.subscribe(&too_deep, QoS::AtMostOnce).await,
        ReasonCode::TopicFilterInvalid
    );
    assert_eq!(
        client.publish(qos(QoS::AtLeastOnce, Publish::new(too_deep, "x"))).await,
        ReasonCode::TopicNameInvalid
    );
}

#[tokio::test]
async fn a_refused_qos_2_message_frees_its_packet_identifier() {
    let (_broker, address) = broker().await;
    let mut subscriber = TestClient::connected(address, V5, "subscriber").await;
    subscriber.subscribe("values", QoS::AtMostOnce).await;
    let mut publisher = TestClient::connected(address, V5, "publisher").await;
    let message = |payload: &'static str| Publish {
        qos: QoS::ExactlyOnce,
        packet_id: 5,
        ..Publish::new("values", payload)
    };

    publisher.send(Packet::Publish(message("invalid"))).await;
    assert_eq!(
        publisher.receive().await,
        Packet::PubRec(Ack::with_reason(5, ReasonCode::PayloadFormatInvalid))
    );
    publisher.send(Packet::Publish(message("valid"))).await;
    assert_eq!(publisher.receive().await, Packet::PubRec(Ack::new(5)));

    assert_eq!(subscriber.receive_publish().await.payload, "valid");
}

#[tokio::test]
async fn closes_connections_that_stop_reading() {
    let broker = Broker::new(
        Config {
            write_timeout: Duration::from_millis(300),
            ..Config::default()
        },
        TestHandler,
    );
    let (client_end, broker_end) = tokio::io::duplex(64 * 1024);
    let serving = broker.clone();
    tokio::spawn(async move {
        let deadline = Instant::now() + Duration::from_secs(10);
        connection::run(
            serving,
            broker_end,
            "127.0.0.1:1883".parse().unwrap(),
            Vec::new(),
            deadline,
        )
        .await;
    });
    let mut stalled = PacketStream::new(client_end, V311, usize::MAX);
    stalled
        .write(&Packet::Connect(Box::new(Connect::new(V311, "stalled"))))
        .await
        .unwrap();
    assert!(matches!(stalled.read().await.unwrap(), Some(Packet::ConnAck(_))));
    let subscribe = Subscribe {
        packet_id: 1,
        subscriptions: vec![Subscription::new("bulk", QoS::AtMostOnce)],
        properties: Properties::default(),
    };
    stalled.write(&Packet::Subscribe(subscribe)).await.unwrap();
    assert!(matches!(stalled.read().await.unwrap(), Some(Packet::SubAck(_))));

    for _ in 0..4 {
        broker.publish(Publish::new("bulk", vec![0; 64 * 1024])).unwrap();
    }

    for _ in 0..30 {
        if broker.connected_clients().is_empty() {
            return;
        }
        sleep(Duration::from_millis(100)).await;
    }
    panic!("the broker kept a client that stopped reading");
}

/// A handler that records the filters it is asked to answer, and can be made to hang.
#[derive(Default)]
struct RecordingHandler {
    subscribed: Mutex<Vec<String>>,
    hang: bool,
}

impl Handler for RecordingHandler {
    async fn authenticate(&self, _request: &ConnectRequest<'_>) -> Result<(), ReasonCode> {
        if self.hang {
            std::future::pending::<()>().await;
        }
        Ok(())
    }

    async fn subscribed(&self, _client: &ClientInfo, filter: &str) -> Vec<Publish> {
        self.subscribed.lock().unwrap().push(filter.to_owned());
        Vec::new()
    }
}

async fn start_recording(config: Config, handler: RecordingHandler) -> (Broker<RecordingHandler>, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let broker = Broker::new(config, handler);
    let serving = broker.clone();
    tokio::spawn(async move { serving.serve(listener).await });

    (broker, address)
}

fn subscribe_packet(filters: &[(&str, QoS)]) -> Packet {
    Packet::Subscribe(Subscribe {
        packet_id: 1,
        subscriptions: filters
            .iter()
            .map(|(filter, qos)| Subscription::new(*filter, *qos))
            .collect(),
        properties: Properties::default(),
    })
}

#[tokio::test]
async fn limits_the_connections_of_an_ip_address() {
    let (_broker, address) = start(Config {
        max_connections_per_ip: 2,
        ..Config::default()
    })
    .await;
    let first = TestClient::connected(address, V311, "first").await;
    let _second = TestClient::connected(address, V311, "second").await;

    let mut third = TestClient::open(address, V311).await;
    let _ = third
        .stream
        .write(&Packet::Connect(Box::new(Connect::new(V311, "third"))))
        .await;
    third.assert_closed().await;

    drop(first);
    for _ in 0..30 {
        let mut client = TestClient::open(address, V311).await;
        let _ = client
            .stream
            .write(&Packet::Connect(Box::new(Connect::new(V311, "fourth"))))
            .await;
        if matches!(
            timeout(WAIT, client.stream.read()).await,
            Ok(Ok(Some(Packet::ConnAck(_))))
        ) {
            return;
        }
        sleep(Duration::from_millis(100)).await;
    }
    panic!("the broker kept counting a connection that closed");
}

#[tokio::test]
async fn the_connect_deadline_covers_the_handshake_and_the_connect_packet() {
    let broker = Broker::new(
        Config {
            connect_timeout: Duration::from_millis(600),
            ..Config::default()
        },
        TestHandler,
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let serving = broker.clone();
    tokio::spawn(async move {
        serving
            .accept(listener, |stream| async move {
                sleep(Duration::from_millis(400)).await;
                Ok((stream, Vec::new()))
            })
            .await;
    });

    let mut client = TestClient::open(address, V311).await;
    sleep(Duration::from_millis(800)).await;
    let _ = client
        .stream
        .write(&Packet::Connect(Box::new(Connect::new(V311, "late"))))
        .await;

    client.assert_closed().await;
}

#[tokio::test]
async fn limits_the_size_of_packets_sent_before_authenticating() {
    let (_broker, address) = broker().await;
    let mut connect = Connect::new(V311, "heavy");
    connect.username = Some("d".repeat(1000));
    connect.password = Some(Bytes::from(vec![0; 65_535]));
    let mut client = TestClient::open(address, V311).await;
    client.send(Packet::Connect(Box::new(connect))).await;
    client.assert_closed().await;

    let mut publisher = TestClient::connected(address, V311, "publisher").await;
    let mut subscriber = TestClient::connected(address, V311, "subscriber").await;
    subscriber.subscribe("big", QoS::AtMostOnce).await;
    publisher.publish(Publish::new("big", vec![0; 100_000])).await;
    assert_eq!(subscriber.receive_publish().await.payload.len(), 100_000);
}

#[tokio::test]
async fn closes_connections_that_subscribe_to_more_filters_than_allowed() {
    let (_broker, address) = start(Config {
        max_subscriptions: 2,
        ..Config::default()
    })
    .await;
    let mut v5 = TestClient::connected(address, V5, "v5").await;
    let mut v311 = TestClient::connected(address, V311, "v311").await;
    let filters = [("a", QoS::AtMostOnce), ("b", QoS::AtMostOnce), ("c", QoS::AtMostOnce)];

    v5.send(subscribe_packet(&filters)).await;
    v5.assert_disconnected(ReasonCode::QuotaExceeded).await;
    v311.send(subscribe_packet(&filters)).await;
    v311.assert_closed().await;
}

#[tokio::test]
async fn closes_connections_that_unsubscribe_from_more_filters_than_allowed() {
    let (_broker, address) = start(Config {
        max_subscriptions: 2,
        ..Config::default()
    })
    .await;
    let mut client = TestClient::connected(address, V5, "client").await;

    client
        .send(Packet::Unsubscribe(Unsubscribe {
            packet_id: 1,
            filters: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
            properties: Properties::default(),
        }))
        .await;

    client.assert_disconnected(ReasonCode::QuotaExceeded).await;
}

#[tokio::test]
async fn answers_duplicate_filters_in_one_subscribe_once() {
    let (broker, address) = start_recording(Config::default(), RecordingHandler::default()).await;
    let mut client = TestClient::connected(address, V5, "client").await;

    client
        .send(subscribe_packet(&[
            ("a", QoS::AtMostOnce),
            ("b", QoS::AtMostOnce),
            ("a", QoS::AtLeastOnce),
            ("a", QoS::ExactlyOnce),
        ]))
        .await;
    let Packet::SubAck(suback) = client.receive().await else {
        panic!("expected SUBACK");
    };

    assert_eq!(
        suback.reasons,
        [
            ReasonCode::GrantedQoS2,
            ReasonCode::Success,
            ReasonCode::GrantedQoS2,
            ReasonCode::GrantedQoS2
        ]
    );
    client.send(Packet::PingReq).await;
    assert_eq!(client.receive().await, Packet::PingResp);
    assert_eq!(*broker.handler().subscribed.lock().unwrap(), ["a", "b"]);
}

#[tokio::test]
async fn closes_connections_whose_authentication_takes_too_long() {
    let (_broker, address) = start_recording(
        Config {
            connect_timeout: Duration::from_millis(300),
            ..Config::default()
        },
        RecordingHandler {
            hang: true,
            ..RecordingHandler::default()
        },
    )
    .await;

    let (mut client, connack) = TestClient::connect(address, Connect::new(V311, "client")).await;

    assert_eq!(connack.reason, ReasonCode::ServerUnavailable);
    client.assert_closed().await;
}

#[tokio::test]
async fn limits_the_keep_alive_of_mqtt_3_1_1_clients() {
    let (_broker, address) = start(Config {
        max_keep_alive: Some(1),
        ..Config::default()
    })
    .await;
    let mut forever = Connect::new(V311, "forever");
    forever.keep_alive = 0;
    let mut forever = TestClient::connected_with(address, forever).await;
    let mut long = Connect::new(V311, "long");
    long.keep_alive = u16::MAX;
    let mut long = TestClient::connected_with(address, long).await;

    forever.assert_closed().await;
    long.assert_closed().await;
}

#[tokio::test]
async fn refuses_retained_messages_when_retain_is_unavailable() {
    let (_broker, address) = start(Config {
        retain_available: false,
        ..Config::default()
    })
    .await;

    let (_client, connack) = TestClient::connect(address, Connect::new(V5, "announced")).await;
    assert_eq!(connack.properties.retain_available, Some(false));

    let mut connect = Connect::new(V5, "will");
    connect.will = Some(Will {
        topic: "devices/1/status".into(),
        payload: Bytes::from_static(b"gone"),
        qos: QoS::AtMostOnce,
        retain: true,
        properties: Properties::default(),
    });
    let (_client, connack) = TestClient::connect(address, connect).await;
    assert_eq!(connack.reason, ReasonCode::RetainNotSupported);

    let mut publisher = TestClient::connected(address, V5, "publisher").await;
    let retained = Publish {
        retain: true,
        packet_id: 1,
        ..Publish::new("devices/1/status", "online")
    };
    publisher.send(Packet::Publish(qos(QoS::AtLeastOnce, retained))).await;
    publisher.assert_disconnected(ReasonCode::RetainNotSupported).await;

    let mut late = TestClient::connected(address, V5, "late").await;
    late.subscribe("devices/#", QoS::AtLeastOnce).await;
    late.assert_silent().await;
}
