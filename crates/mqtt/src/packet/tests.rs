use bytes::{Bytes, BytesMut};

use super::*;

const MAX: usize = 1024 * 1024;

fn encode(packet: &Packet, version: ProtocolVersion) -> Vec<u8> {
    let mut out = BytesMut::new();
    packet.encode(version, &mut out).unwrap();
    out.to_vec()
}

fn decode(bytes: &[u8], version: ProtocolVersion) -> Result<Option<Packet>, DecodeError> {
    Packet::decode(&mut BytesMut::from(bytes), version, MAX)
}

fn assert_round_trip(packet: Packet, version: ProtocolVersion) {
    let mut buffer = BytesMut::from(&encode(&packet, version)[..]);

    assert_eq!(Packet::decode(&mut buffer, version, MAX).unwrap(), Some(packet));
    assert!(buffer.is_empty());
}

fn assert_malformed(bytes: &[u8], version: ProtocolVersion) {
    assert!(
        matches!(decode(bytes, version), Err(DecodeError::Malformed(_))),
        "expected a malformed packet: {:?}",
        decode(bytes, version)
    );
}

fn assert_protocol_error(bytes: &[u8], version: ProtocolVersion) {
    assert!(
        matches!(decode(bytes, version), Err(DecodeError::Protocol(_))),
        "expected a protocol error: {:?}",
        decode(bytes, version)
    );
}

fn full_connect() -> Connect {
    Connect {
        clean_start: false,
        keep_alive: 30,
        username: Some("device".into()),
        password: Some(Bytes::from_static(b"secret")),
        will: Some(Will {
            topic: "devices/1/status".into(),
            payload: Bytes::from_static(b"offline"),
            qos: QoS::AtLeastOnce,
            retain: true,
            properties: Properties::default(),
        }),
        ..Connect::new(ProtocolVersion::V311, "device-1")
    }
}

#[test]
fn decodes_a_311_connect_as_sent_by_mosquitto_pub() {
    let bytes = [
        0x10, 0x10, 0x00, 0x04, b'M', b'Q', b'T', b'T', 0x04, 0x02, 0x00, 0x3C, 0x00, 0x04, b't', b'e', b's', b't',
    ];

    let packet = decode(&bytes, ProtocolVersion::V311).unwrap().unwrap();

    assert_eq!(
        packet,
        Packet::Connect(Box::new(Connect::new(ProtocolVersion::V311, "test")))
    );
    assert_eq!(encode(&packet, ProtocolVersion::V311), bytes);
}

#[test]
fn decodes_a_5_connect_with_its_protocol_version_whatever_the_reader_expects() {
    let bytes = [
        0x10, 0x16, 0x00, 0x04, b'M', b'Q', b'T', b'T', 0x05, 0x02, 0x00, 0x3C, 0x05, 0x11, 0x00, 0x00, 0x0E, 0x10,
        0x00, 0x04, b't', b'e', b's', b't',
    ];

    let Some(Packet::Connect(connect)) = decode(&bytes, ProtocolVersion::V311).unwrap() else {
        panic!("expected CONNECT");
    };

    assert_eq!(connect.protocol, ProtocolVersion::V5);
    assert_eq!(connect.properties.session_expiry_interval, Some(3600));
    assert_eq!(connect.client_id, "test");
}

#[test]
fn connect_round_trips_in_both_versions() {
    assert_round_trip(Packet::Connect(Box::new(full_connect())), ProtocolVersion::V311);

    let mut connect = full_connect();
    connect.protocol = ProtocolVersion::V5;
    connect.properties.session_expiry_interval = Some(120);
    connect.properties.receive_maximum = Some(10);
    if let Some(will) = &mut connect.will {
        will.properties.will_delay_interval = Some(5);
        will.properties.content_type = Some("text/plain".into());
    }
    assert_round_trip(Packet::Connect(Box::new(connect)), ProtocolVersion::V5);
}

#[test]
fn connect_5_allows_a_password_without_a_user_name() {
    let connect = Connect {
        password: Some(Bytes::from_static(b"token")),
        ..Connect::new(ProtocolVersion::V5, "id")
    };

    assert_round_trip(Packet::Connect(Box::new(connect)), ProtocolVersion::V5);
}

#[test]
fn rejects_invalid_connect_flags() {
    let connect = |flags: u8| {
        [
            0x10, 0x0C, 0x00, 0x04, b'M', b'Q', b'T', b'T', 0x04, flags, 0x00, 0x3C, 0x00, 0x00,
        ]
    };

    assert_malformed(&connect(0b0000_0011), ProtocolVersion::V311);
    assert_malformed(&connect(0b0000_1010), ProtocolVersion::V311);
    assert_malformed(&connect(0b0010_0010), ProtocolVersion::V311);
    assert_malformed(&connect(0b0001_1110), ProtocolVersion::V311);
    assert_malformed(&connect(0b0100_0010), ProtocolVersion::V311);
}

#[test]
fn reports_unsupported_protocol_levels() {
    let mqtt_31 = [
        0x10, 0x0E, 0x00, 0x06, b'M', b'Q', b'I', b's', b'd', b'p', 0x03, 0x02, 0x00, 0x3C, 0x00, 0x00,
    ];
    assert_eq!(
        decode(&mqtt_31, ProtocolVersion::V311),
        Err(DecodeError::UnsupportedProtocolVersion(3))
    );

    let mqtt_6 = [
        0x10, 0x0C, 0x00, 0x04, b'M', b'Q', b'T', b'T', 0x06, 0x02, 0x00, 0x3C, 0x00, 0x00,
    ];
    assert_eq!(
        decode(&mqtt_6, ProtocolVersion::V311),
        Err(DecodeError::UnsupportedProtocolVersion(6))
    );

    let other = [
        0x10, 0x0C, 0x00, 0x04, b'H', b'T', b'T', b'P', 0x04, 0x02, 0x00, 0x3C, 0x00, 0x00,
    ];
    assert_protocol_error(&other, ProtocolVersion::V311);
}

#[test]
fn connack_maps_reason_codes_to_311_return_codes() {
    let refused = Packet::ConnAck(ConnAck::new(ReasonCode::BadUserNameOrPassword, false));
    assert_eq!(encode(&refused, ProtocolVersion::V311), [0x20, 0x02, 0x00, 0x04]);
    assert_eq!(encode(&refused, ProtocolVersion::V5), [0x20, 0x03, 0x00, 0x86, 0x00]);

    let accepted = Packet::ConnAck(ConnAck::new(ReasonCode::Success, true));
    assert_round_trip(accepted.clone(), ProtocolVersion::V311);
    assert_round_trip(accepted, ProtocolVersion::V5);

    assert_eq!(
        decode(&[0x20, 0x02, 0x00, 0x05], ProtocolVersion::V311).unwrap(),
        Some(Packet::ConnAck(ConnAck::new(ReasonCode::NotAuthorized, false)))
    );
    assert_malformed(&[0x20, 0x02, 0x02, 0x00], ProtocolVersion::V311);
    assert_protocol_error(&[0x20, 0x03, 0x00, 0x01, 0x00], ProtocolVersion::V5);
}

#[test]
fn publish_encodes_its_flags_and_packet_id() {
    let publish = Publish {
        qos: QoS::AtLeastOnce,
        packet_id: 10,
        ..Publish::new("a/b", "hi")
    };

    assert_eq!(
        encode(&Packet::Publish(publish), ProtocolVersion::V311),
        [0x32, 0x09, 0x00, 0x03, b'a', b'/', b'b', 0x00, 0x0A, b'h', b'i']
    );
}

#[test]
fn publish_round_trips_in_both_versions() {
    let publish = Publish {
        dup: true,
        qos: QoS::ExactlyOnce,
        retain: true,
        packet_id: 65_535,
        ..Publish::new("sensors/temperature", Bytes::from_static(&[0, 1, 2, 255]))
    };
    assert_round_trip(Packet::Publish(publish.clone()), ProtocolVersion::V311);

    let mut with_properties = publish;
    with_properties.properties.message_expiry_interval = Some(30);
    with_properties.properties.user_properties = vec![("unit".into(), "C".into())];
    assert_round_trip(Packet::Publish(with_properties), ProtocolVersion::V5);

    assert_round_trip(
        Packet::Publish(Publish::new("empty/payload", "")),
        ProtocolVersion::V311,
    );
}

#[test]
fn publish_5_may_use_a_topic_alias_instead_of_a_topic_name() {
    let mut publish = Publish::new("", "21.5");
    publish.properties.topic_alias = Some(1);

    assert_round_trip(Packet::Publish(publish), ProtocolVersion::V5);
    assert_protocol_error(&[0x30, 0x03, 0x00, 0x00, 0x00], ProtocolVersion::V5);
    assert_protocol_error(&[0x30, 0x02, 0x00, 0x00], ProtocolVersion::V311);
}

#[test]
fn rejects_invalid_publish_packets() {
    assert_malformed(&[0x36, 0x05, 0x00, 0x01, b'a', 0x00, 0x01], ProtocolVersion::V311);
    assert_protocol_error(&[0x38, 0x03, 0x00, 0x01, b'a'], ProtocolVersion::V311);
    assert_protocol_error(&[0x32, 0x05, 0x00, 0x01, b'a', 0x00, 0x00], ProtocolVersion::V311);
    assert_protocol_error(&[0x30, 0x03, 0x00, 0x01, b'#'], ProtocolVersion::V311);
    assert_protocol_error(&[0x30, 0x05, 0x00, 0x03, b'a', b'/', b'+'], ProtocolVersion::V311);
}

#[test]
fn acknowledgements_omit_success_codes_and_empty_properties() {
    for packet in [
        Packet::PubAck(Ack::new(7)),
        Packet::PubRec(Ack::new(7)),
        Packet::PubRel(Ack::new(7)),
        Packet::PubComp(Ack::new(7)),
    ] {
        assert_eq!(encode(&packet, ProtocolVersion::V5).len(), 4);
        assert_round_trip(packet.clone(), ProtocolVersion::V5);
        assert_round_trip(packet, ProtocolVersion::V311);
    }

    let refused = Packet::PubAck(Ack::with_reason(7, ReasonCode::NotAuthorized));
    assert_eq!(encode(&refused, ProtocolVersion::V5), [0x40, 0x03, 0x00, 0x07, 0x87]);
    assert_eq!(encode(&refused, ProtocolVersion::V311), [0x40, 0x02, 0x00, 0x07]);

    let mut explained = Ack::with_reason(7, ReasonCode::PayloadFormatInvalid);
    explained.properties.reason_string = Some("expected JSON".into());
    assert_round_trip(Packet::PubAck(explained), ProtocolVersion::V5);
}

#[test]
fn pubrel_subscribe_and_unsubscribe_require_their_fixed_header_flags() {
    assert_eq!(encode(&Packet::PubRel(Ack::new(1)), ProtocolVersion::V311)[0], 0x62);
    assert_malformed(&[0x60, 0x02, 0x00, 0x01], ProtocolVersion::V311);
    assert_malformed(&[0x80, 0x06, 0x00, 0x01, 0x00, 0x01, b'a', 0x00], ProtocolVersion::V311);
    assert_malformed(&[0xA0, 0x05, 0x00, 0x01, 0x00, 0x01, b'a'], ProtocolVersion::V311);
    assert_malformed(&[0xC1, 0x00], ProtocolVersion::V311);
}

#[test]
fn subscribe_round_trips_with_its_options() {
    let subscribe = Subscribe {
        packet_id: 3,
        subscriptions: vec![
            Subscription::new("devices/+/values", QoS::AtLeastOnce),
            Subscription::new("alerts/#", QoS::ExactlyOnce),
        ],
        properties: Properties::default(),
    };
    assert_round_trip(Packet::Subscribe(subscribe.clone()), ProtocolVersion::V311);

    let mut with_options = subscribe;
    with_options.subscriptions[0].options = SubscriptionOptions {
        qos: QoS::AtMostOnce,
        no_local: true,
        retain_as_published: true,
        retain_handling: RetainHandling::Never,
    };
    with_options.properties.subscription_identifiers = vec![42];
    assert_round_trip(Packet::Subscribe(with_options), ProtocolVersion::V5);
}

#[test]
fn rejects_invalid_subscribe_packets() {
    assert_protocol_error(&[0x82, 0x02, 0x00, 0x01], ProtocolVersion::V311);
    assert_malformed(&[0x82, 0x06, 0x00, 0x01, 0x00, 0x01, b'a', 0x04], ProtocolVersion::V311);
    assert_malformed(&[0x82, 0x06, 0x00, 0x01, 0x00, 0x01, b'a', 0x03], ProtocolVersion::V311);
    assert_protocol_error(
        &[0x82, 0x07, 0x00, 0x01, 0x00, 0x00, 0x01, b'a', 0x30],
        ProtocolVersion::V5,
    );
    assert_malformed(
        &[0x82, 0x07, 0x00, 0x01, 0x00, 0x00, 0x01, b'a', 0x40],
        ProtocolVersion::V5,
    );
}

#[test]
fn suback_maps_failures_to_the_311_failure_code() {
    let suback = SubAck {
        packet_id: 3,
        reasons: vec![ReasonCode::GrantedQoS1, ReasonCode::NotAuthorized],
        properties: Properties::default(),
    };

    assert_eq!(
        encode(&Packet::SubAck(suback.clone()), ProtocolVersion::V311),
        [0x90, 0x04, 0x00, 0x03, 0x01, 0x80]
    );
    assert_eq!(
        encode(&Packet::SubAck(suback.clone()), ProtocolVersion::V5),
        [0x90, 0x05, 0x00, 0x03, 0x00, 0x01, 0x87]
    );
    assert_round_trip(Packet::SubAck(suback), ProtocolVersion::V5);
    assert_protocol_error(&[0x90, 0x03, 0x00, 0x03, 0x03], ProtocolVersion::V311);
}

#[test]
fn unsubscribe_round_trips_and_unsuback_only_has_reasons_in_5() {
    let unsubscribe = Unsubscribe {
        packet_id: 4,
        filters: vec!["a/b".into(), "c/#".into()],
        properties: Properties::default(),
    };
    assert_round_trip(Packet::Unsubscribe(unsubscribe.clone()), ProtocolVersion::V311);
    assert_round_trip(Packet::Unsubscribe(unsubscribe), ProtocolVersion::V5);
    assert_protocol_error(&[0xA2, 0x02, 0x00, 0x01], ProtocolVersion::V311);

    let unsuback = UnsubAck {
        packet_id: 4,
        reasons: vec![ReasonCode::Success, ReasonCode::NoSubscriptionExisted],
        properties: Properties::default(),
    };
    assert_eq!(
        encode(&Packet::UnsubAck(unsuback.clone()), ProtocolVersion::V311),
        [0xB0, 0x02, 0x00, 0x04]
    );
    assert_round_trip(Packet::UnsubAck(unsuback), ProtocolVersion::V5);
}

#[test]
fn ping_and_disconnect_round_trip() {
    for version in [ProtocolVersion::V311, ProtocolVersion::V5] {
        assert_round_trip(Packet::PingReq, version);
        assert_round_trip(Packet::PingResp, version);
        assert_round_trip(Packet::Disconnect(Disconnect::new(ReasonCode::Success)), version);
    }
    assert_eq!(
        encode(
            &Packet::Disconnect(Disconnect::new(ReasonCode::Success)),
            ProtocolVersion::V5
        ),
        [0xE0, 0x00]
    );

    let mut taken_over = Disconnect::new(ReasonCode::SessionTakenOver);
    taken_over.properties.reason_string = Some("another connection uses this client id".into());
    assert_round_trip(Packet::Disconnect(taken_over), ProtocolVersion::V5);

    assert_malformed(&[0xC0, 0x01, 0x00], ProtocolVersion::V311);
    assert_malformed(&[0xE0, 0x01, 0x00], ProtocolVersion::V311);
}

#[test]
fn auth_only_exists_in_5() {
    let mut auth = Auth {
        reason: ReasonCode::ContinueAuthentication,
        properties: Properties::default(),
    };
    auth.properties.authentication_method = Some("SCRAM-SHA-256".into());
    auth.properties.authentication_data = Some(Bytes::from_static(b"challenge"));

    assert_round_trip(Packet::Auth(auth), ProtocolVersion::V5);
    assert_malformed(&[0xF0, 0x00], ProtocolVersion::V311);
}

#[test]
fn waits_for_the_rest_of_a_packet() {
    let bytes = encode(&Packet::Publish(Publish::new("a/b", "payload")), ProtocolVersion::V311);
    let mut buffer = BytesMut::new();

    for byte in &bytes[..bytes.len() - 1] {
        buffer.extend_from_slice(&[*byte]);
        assert_eq!(Packet::decode(&mut buffer, ProtocolVersion::V311, MAX), Ok(None));
    }
    buffer.extend_from_slice(&bytes[bytes.len() - 1..]);

    assert!(matches!(
        Packet::decode(&mut buffer, ProtocolVersion::V311, MAX),
        Ok(Some(Packet::Publish(_)))
    ));
    assert!(buffer.is_empty());
}

#[test]
fn decodes_packets_one_at_a_time_from_a_shared_buffer() {
    let mut buffer = BytesMut::new();
    buffer.extend_from_slice(&encode(&Packet::PingReq, ProtocolVersion::V311));
    buffer.extend_from_slice(&encode(&Packet::PubAck(Ack::new(9)), ProtocolVersion::V311));

    assert_eq!(
        Packet::decode(&mut buffer, ProtocolVersion::V311, MAX),
        Ok(Some(Packet::PingReq))
    );
    assert_eq!(
        Packet::decode(&mut buffer, ProtocolVersion::V311, MAX),
        Ok(Some(Packet::PubAck(Ack::new(9))))
    );
    assert_eq!(Packet::decode(&mut buffer, ProtocolVersion::V311, MAX), Ok(None));
}

#[test]
fn rejects_packets_above_the_size_limit_from_their_header_alone() {
    let mut header_only = BytesMut::from(&[0x30, 0xFF, 0xFF, 0x7F][..]);

    assert_eq!(
        Packet::decode(&mut header_only, ProtocolVersion::V311, MAX),
        Err(DecodeError::PacketTooLarge)
    );
}

#[test]
fn rejects_malformed_remaining_lengths_and_trailing_bytes() {
    assert_malformed(&[0x30, 0xFF, 0xFF, 0xFF, 0xFF, 0x01], ProtocolVersion::V311);
    assert_malformed(&[0xC0, 0x80, 0x00], ProtocolVersion::V311);
    assert_malformed(&[0x40, 0x03, 0x00, 0x01, 0x00], ProtocolVersion::V311);
    assert_malformed(&[0x00, 0x00], ProtocolVersion::V311);
}

#[test]
fn mqtt_311_drops_version_5_fields() {
    let mut publish = Publish::new("a", "b");
    publish.properties.message_expiry_interval = Some(10);

    let bytes = encode(&Packet::Publish(publish), ProtocolVersion::V311);

    assert_eq!(bytes, [0x30, 0x04, 0x00, 0x01, b'a', b'b']);
}
