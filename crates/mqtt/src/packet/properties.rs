use bytes::{BufMut, Bytes, BytesMut};

use super::encoding::{Reader, Writer};
use super::{DecodeError, EncodeError, ProtocolVersion, QoS};

const PAYLOAD_FORMAT_INDICATOR: u8 = 0x01;
const MESSAGE_EXPIRY_INTERVAL: u8 = 0x02;
const CONTENT_TYPE: u8 = 0x03;
const RESPONSE_TOPIC: u8 = 0x08;
const CORRELATION_DATA: u8 = 0x09;
const SUBSCRIPTION_IDENTIFIER: u8 = 0x0B;
const SESSION_EXPIRY_INTERVAL: u8 = 0x11;
const ASSIGNED_CLIENT_IDENTIFIER: u8 = 0x12;
const SERVER_KEEP_ALIVE: u8 = 0x13;
const AUTHENTICATION_METHOD: u8 = 0x15;
const AUTHENTICATION_DATA: u8 = 0x16;
const REQUEST_PROBLEM_INFORMATION: u8 = 0x17;
const WILL_DELAY_INTERVAL: u8 = 0x18;
const REQUEST_RESPONSE_INFORMATION: u8 = 0x19;
const RESPONSE_INFORMATION: u8 = 0x1A;
const SERVER_REFERENCE: u8 = 0x1C;
const REASON_STRING: u8 = 0x1F;
const RECEIVE_MAXIMUM: u8 = 0x21;
const TOPIC_ALIAS_MAXIMUM: u8 = 0x22;
const TOPIC_ALIAS: u8 = 0x23;
const MAXIMUM_QOS: u8 = 0x24;
const RETAIN_AVAILABLE: u8 = 0x25;
const USER_PROPERTY: u8 = 0x26;
const MAXIMUM_PACKET_SIZE: u8 = 0x27;
const WILDCARD_SUBSCRIPTION_AVAILABLE: u8 = 0x28;
const SUBSCRIPTION_IDENTIFIERS_AVAILABLE: u8 = 0x29;
const SHARED_SUBSCRIPTION_AVAILABLE: u8 = 0x2A;

/// The MQTT 5.0 properties of a packet. Every packet type allows only some of them, and MQTT 3.1.1
/// has none, so encoding for 3.1.1 drops them all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Properties {
    /// `true` when the payload is UTF-8 text.
    pub payload_format_indicator: Option<bool>,
    pub message_expiry_interval: Option<u32>,
    pub content_type: Option<String>,
    pub response_topic: Option<String>,
    pub correlation_data: Option<Bytes>,
    pub subscription_identifiers: Vec<u32>,
    pub session_expiry_interval: Option<u32>,
    pub assigned_client_identifier: Option<String>,
    pub server_keep_alive: Option<u16>,
    pub authentication_method: Option<String>,
    pub authentication_data: Option<Bytes>,
    pub request_problem_information: Option<bool>,
    pub will_delay_interval: Option<u32>,
    pub request_response_information: Option<bool>,
    pub response_information: Option<String>,
    pub server_reference: Option<String>,
    pub reason_string: Option<String>,
    pub receive_maximum: Option<u16>,
    pub topic_alias_maximum: Option<u16>,
    pub topic_alias: Option<u16>,
    pub maximum_qos: Option<QoS>,
    pub retain_available: Option<bool>,
    pub user_properties: Vec<(String, String)>,
    pub maximum_packet_size: Option<u32>,
    pub wildcard_subscription_available: Option<bool>,
    pub subscription_identifiers_available: Option<bool>,
    pub shared_subscription_available: Option<bool>,
}

/// The packet a property list belongs to, which decides the properties it may contain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Context {
    Connect,
    ConnAck,
    Publish,
    Will,
    Ack,
    Subscribe,
    SubAck,
    Unsubscribe,
    UnsubAck,
    Disconnect,
    Auth,
}

impl Properties {
    pub fn is_empty(&self) -> bool {
        *self == Properties::default()
    }

    pub(crate) fn decode(reader: &mut Reader, version: ProtocolVersion, context: Context) -> Result<Self, DecodeError> {
        let mut properties = Properties::default();
        if version == ProtocolVersion::V311 {
            return Ok(properties);
        }

        let length = reader.variable_integer()? as usize;
        let mut reader = reader.take(length)?;
        while !reader.is_empty() {
            let id = u8::try_from(reader.variable_integer()?).unwrap_or(u8::MAX);
            if !is_allowed(id, context) {
                return Err(DecodeError::Protocol(
                    "unknown property or property not allowed in this packet",
                ));
            }
            properties.read(id, &mut reader)?;
        }

        if context == Context::Subscribe && properties.subscription_identifiers.len() > 1 {
            return Err(DecodeError::Protocol("more than one subscription identifier"));
        }

        Ok(properties)
    }

    pub(crate) fn encode(&self, out: &mut BytesMut, version: ProtocolVersion) -> Result<(), EncodeError> {
        if version == ProtocolVersion::V311 {
            return Ok(());
        }

        let mut body = BytesMut::new();
        self.write(&mut PropertyWriter(&mut body))?;
        out.put_variable_integer(body.len())?;
        out.put_slice(&body);

        Ok(())
    }

    fn read(&mut self, id: u8, reader: &mut Reader) -> Result<(), DecodeError> {
        match id {
            PAYLOAD_FORMAT_INDICATOR => set(&mut self.payload_format_indicator, flag(reader)?),
            MESSAGE_EXPIRY_INTERVAL => set(&mut self.message_expiry_interval, reader.u32()?),
            CONTENT_TYPE => set(&mut self.content_type, reader.string()?),
            RESPONSE_TOPIC => set(&mut self.response_topic, reader.string()?),
            CORRELATION_DATA => set(&mut self.correlation_data, reader.binary()?),
            SUBSCRIPTION_IDENTIFIER => {
                self.subscription_identifiers
                    .push(non_zero(reader.variable_integer()?)?);
                Ok(())
            }
            SESSION_EXPIRY_INTERVAL => set(&mut self.session_expiry_interval, reader.u32()?),
            ASSIGNED_CLIENT_IDENTIFIER => set(&mut self.assigned_client_identifier, reader.string()?),
            SERVER_KEEP_ALIVE => set(&mut self.server_keep_alive, reader.u16()?),
            AUTHENTICATION_METHOD => set(&mut self.authentication_method, reader.string()?),
            AUTHENTICATION_DATA => set(&mut self.authentication_data, reader.binary()?),
            REQUEST_PROBLEM_INFORMATION => set(&mut self.request_problem_information, flag(reader)?),
            WILL_DELAY_INTERVAL => set(&mut self.will_delay_interval, reader.u32()?),
            REQUEST_RESPONSE_INFORMATION => set(&mut self.request_response_information, flag(reader)?),
            RESPONSE_INFORMATION => set(&mut self.response_information, reader.string()?),
            SERVER_REFERENCE => set(&mut self.server_reference, reader.string()?),
            REASON_STRING => set(&mut self.reason_string, reader.string()?),
            RECEIVE_MAXIMUM => set(&mut self.receive_maximum, non_zero(reader.u16()?)?),
            TOPIC_ALIAS_MAXIMUM => set(&mut self.topic_alias_maximum, reader.u16()?),
            TOPIC_ALIAS => set(&mut self.topic_alias, non_zero(reader.u16()?)?),
            MAXIMUM_QOS => match reader.u8()? {
                0 => set(&mut self.maximum_qos, QoS::AtMostOnce),
                1 => set(&mut self.maximum_qos, QoS::AtLeastOnce),
                _ => Err(DecodeError::Protocol("maximum QoS must be 0 or 1")),
            },
            RETAIN_AVAILABLE => set(&mut self.retain_available, flag(reader)?),
            USER_PROPERTY => {
                self.user_properties.push((reader.string()?, reader.string()?));
                Ok(())
            }
            MAXIMUM_PACKET_SIZE => set(&mut self.maximum_packet_size, non_zero(reader.u32()?)?),
            WILDCARD_SUBSCRIPTION_AVAILABLE => set(&mut self.wildcard_subscription_available, flag(reader)?),
            SUBSCRIPTION_IDENTIFIERS_AVAILABLE => set(&mut self.subscription_identifiers_available, flag(reader)?),
            SHARED_SUBSCRIPTION_AVAILABLE => set(&mut self.shared_subscription_available, flag(reader)?),
            _ => Err(DecodeError::Protocol("unknown property")),
        }
    }

    fn write(&self, out: &mut PropertyWriter) -> Result<(), EncodeError> {
        out.byte(PAYLOAD_FORMAT_INDICATOR, self.payload_format_indicator.map(u8::from));
        out.u32(MESSAGE_EXPIRY_INTERVAL, self.message_expiry_interval);
        out.string(CONTENT_TYPE, self.content_type.as_deref())?;
        out.string(RESPONSE_TOPIC, self.response_topic.as_deref())?;
        out.binary(CORRELATION_DATA, self.correlation_data.as_deref())?;
        for id in &self.subscription_identifiers {
            out.variable_integer(SUBSCRIPTION_IDENTIFIER, *id)?;
        }
        out.u32(SESSION_EXPIRY_INTERVAL, self.session_expiry_interval);
        out.string(ASSIGNED_CLIENT_IDENTIFIER, self.assigned_client_identifier.as_deref())?;
        out.u16(SERVER_KEEP_ALIVE, self.server_keep_alive);
        out.string(AUTHENTICATION_METHOD, self.authentication_method.as_deref())?;
        out.binary(AUTHENTICATION_DATA, self.authentication_data.as_deref())?;
        out.byte(
            REQUEST_PROBLEM_INFORMATION,
            self.request_problem_information.map(u8::from),
        );
        out.u32(WILL_DELAY_INTERVAL, self.will_delay_interval);
        out.byte(
            REQUEST_RESPONSE_INFORMATION,
            self.request_response_information.map(u8::from),
        );
        out.string(RESPONSE_INFORMATION, self.response_information.as_deref())?;
        out.string(SERVER_REFERENCE, self.server_reference.as_deref())?;
        out.string(REASON_STRING, self.reason_string.as_deref())?;
        out.u16(RECEIVE_MAXIMUM, self.receive_maximum);
        out.u16(TOPIC_ALIAS_MAXIMUM, self.topic_alias_maximum);
        out.u16(TOPIC_ALIAS, self.topic_alias);
        out.byte(MAXIMUM_QOS, self.maximum_qos.map(|qos| qos as u8));
        out.byte(RETAIN_AVAILABLE, self.retain_available.map(u8::from));
        for (name, value) in &self.user_properties {
            out.string_pair(USER_PROPERTY, name, value)?;
        }
        out.u32(MAXIMUM_PACKET_SIZE, self.maximum_packet_size);
        out.byte(
            WILDCARD_SUBSCRIPTION_AVAILABLE,
            self.wildcard_subscription_available.map(u8::from),
        );
        out.byte(
            SUBSCRIPTION_IDENTIFIERS_AVAILABLE,
            self.subscription_identifiers_available.map(u8::from),
        );
        out.byte(
            SHARED_SUBSCRIPTION_AVAILABLE,
            self.shared_subscription_available.map(u8::from),
        );
        Ok(())
    }
}

fn is_allowed(id: u8, context: Context) -> bool {
    use Context::*;

    match id {
        PAYLOAD_FORMAT_INDICATOR | MESSAGE_EXPIRY_INTERVAL | CONTENT_TYPE | RESPONSE_TOPIC | CORRELATION_DATA => {
            matches!(context, Publish | Will)
        }
        SUBSCRIPTION_IDENTIFIER => matches!(context, Publish | Subscribe),
        SESSION_EXPIRY_INTERVAL => matches!(context, Connect | ConnAck | Disconnect),
        ASSIGNED_CLIENT_IDENTIFIER
        | SERVER_KEEP_ALIVE
        | RESPONSE_INFORMATION
        | MAXIMUM_QOS
        | RETAIN_AVAILABLE
        | WILDCARD_SUBSCRIPTION_AVAILABLE
        | SUBSCRIPTION_IDENTIFIERS_AVAILABLE
        | SHARED_SUBSCRIPTION_AVAILABLE => context == ConnAck,
        AUTHENTICATION_METHOD | AUTHENTICATION_DATA => matches!(context, Connect | ConnAck | Auth),
        REQUEST_PROBLEM_INFORMATION | REQUEST_RESPONSE_INFORMATION => context == Connect,
        WILL_DELAY_INTERVAL => context == Will,
        SERVER_REFERENCE => matches!(context, ConnAck | Disconnect),
        REASON_STRING => matches!(context, ConnAck | Ack | SubAck | UnsubAck | Disconnect | Auth),
        RECEIVE_MAXIMUM | TOPIC_ALIAS_MAXIMUM | MAXIMUM_PACKET_SIZE => matches!(context, Connect | ConnAck),
        TOPIC_ALIAS => context == Publish,
        USER_PROPERTY => true,
        _ => false,
    }
}

fn set<T>(slot: &mut Option<T>, value: T) -> Result<(), DecodeError> {
    match slot.replace(value) {
        Some(_) => Err(DecodeError::Protocol("property included more than once")),
        None => Ok(()),
    }
}

fn flag(reader: &mut Reader) -> Result<bool, DecodeError> {
    match reader.u8()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(DecodeError::Protocol("property flag must be 0 or 1")),
    }
}

fn non_zero<T: Default + PartialEq>(value: T) -> Result<T, DecodeError> {
    if value == T::default() {
        return Err(DecodeError::Protocol("property value must not be zero"));
    }
    Ok(value)
}

struct PropertyWriter<'a>(&'a mut BytesMut);

impl PropertyWriter<'_> {
    fn byte(&mut self, id: u8, value: Option<u8>) {
        if let Some(value) = value {
            self.0.put_u8(id);
            self.0.put_u8(value);
        }
    }

    fn u16(&mut self, id: u8, value: Option<u16>) {
        if let Some(value) = value {
            self.0.put_u8(id);
            self.0.put_u16(value);
        }
    }

    fn u32(&mut self, id: u8, value: Option<u32>) {
        if let Some(value) = value {
            self.0.put_u8(id);
            self.0.put_u32(value);
        }
    }

    fn variable_integer(&mut self, id: u8, value: u32) -> Result<(), EncodeError> {
        self.0.put_u8(id);
        self.0.put_variable_integer(value as usize)
    }

    fn string(&mut self, id: u8, value: Option<&str>) -> Result<(), EncodeError> {
        self.binary(id, value.map(str::as_bytes))
    }

    fn binary(&mut self, id: u8, value: Option<&[u8]>) -> Result<(), EncodeError> {
        if let Some(value) = value {
            self.0.put_u8(id);
            self.0.put_binary(value)?;
        }
        Ok(())
    }

    fn string_pair(&mut self, id: u8, name: &str, value: &str) -> Result<(), EncodeError> {
        self.0.put_u8(id);
        self.0.put_string(name)?;
        self.0.put_string(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(bytes: &'static [u8], context: Context) -> Result<Properties, DecodeError> {
        Properties::decode(
            &mut Reader::new(Bytes::from_static(bytes)),
            ProtocolVersion::V5,
            context,
        )
    }

    fn round_trip(properties: &Properties, context: Context) -> Properties {
        let mut out = BytesMut::new();
        properties.encode(&mut out, ProtocolVersion::V5).unwrap();
        Properties::decode(&mut Reader::new(out.freeze()), ProtocolVersion::V5, context).unwrap()
    }

    #[test]
    fn connect_properties_round_trip() {
        let properties = Properties {
            session_expiry_interval: Some(3600),
            receive_maximum: Some(20),
            maximum_packet_size: Some(4096),
            topic_alias_maximum: Some(10),
            request_problem_information: Some(false),
            request_response_information: Some(true),
            authentication_method: Some("SCRAM-SHA-256".into()),
            authentication_data: Some(Bytes::from_static(b"nonce")),
            user_properties: vec![("region".into(), "eu".into()), ("region".into(), "us".into())],
            ..Properties::default()
        };

        assert_eq!(round_trip(&properties, Context::Connect), properties);
    }

    #[test]
    fn connack_properties_round_trip() {
        let properties = Properties {
            assigned_client_identifier: Some("auto-1".into()),
            server_keep_alive: Some(30),
            maximum_qos: Some(QoS::AtLeastOnce),
            retain_available: Some(true),
            wildcard_subscription_available: Some(true),
            subscription_identifiers_available: Some(true),
            shared_subscription_available: Some(false),
            reason_string: Some("welcome".into()),
            server_reference: Some("other.example".into()),
            response_information: Some("responses/".into()),
            ..Properties::default()
        };

        assert_eq!(round_trip(&properties, Context::ConnAck), properties);
    }

    #[test]
    fn publish_properties_round_trip() {
        let properties = Properties {
            payload_format_indicator: Some(true),
            message_expiry_interval: Some(60),
            content_type: Some("application/json".into()),
            response_topic: Some("replies/1".into()),
            correlation_data: Some(Bytes::from_static(&[1, 2, 3])),
            subscription_identifiers: vec![1, 268_435_455],
            topic_alias: Some(4),
            ..Properties::default()
        };

        assert_eq!(round_trip(&properties, Context::Publish), properties);
    }

    #[test]
    fn properties_outside_their_packet_are_protocol_errors() {
        assert!(matches!(
            decode(&[2, 0x23, 0x00], Context::Connect),
            Err(DecodeError::Protocol(_))
        ));
        assert!(matches!(
            decode(&[5, 0x18, 0, 0, 0, 1], Context::Publish),
            Err(DecodeError::Protocol(_))
        ));
        assert!(matches!(
            decode(&[2, 0x7F, 0x00], Context::Publish),
            Err(DecodeError::Protocol(_))
        ));
    }

    #[test]
    fn duplicated_properties_are_protocol_errors() {
        let twice = decode(&[10, 0x11, 0, 0, 0, 1, 0x11, 0, 0, 0, 2], Context::Connect);
        assert!(matches!(twice, Err(DecodeError::Protocol(_))));
    }

    #[test]
    fn invalid_property_values_are_protocol_errors() {
        assert!(matches!(
            decode(&[3, 0x21, 0, 0], Context::Connect),
            Err(DecodeError::Protocol(_))
        ));
        assert!(matches!(
            decode(&[2, 0x01, 2], Context::Publish),
            Err(DecodeError::Protocol(_))
        ));
        assert!(matches!(
            decode(&[2, 0x0B, 0], Context::Publish),
            Err(DecodeError::Protocol(_))
        ));
        assert!(matches!(
            decode(&[2, 0x24, 2], Context::ConnAck),
            Err(DecodeError::Protocol(_))
        ));
        assert!(matches!(
            decode(&[4, 0x0B, 1, 0x0B, 2], Context::Subscribe),
            Err(DecodeError::Protocol(_))
        ));
    }

    #[test]
    fn a_length_beyond_the_packet_is_malformed() {
        assert!(matches!(
            decode(&[9, 0x11, 0, 0], Context::Connect),
            Err(DecodeError::Malformed(_))
        ));
    }

    #[test]
    fn mqtt_311_has_no_properties() {
        let properties = Properties {
            session_expiry_interval: Some(10),
            ..Properties::default()
        };
        let mut out = BytesMut::new();
        properties.encode(&mut out, ProtocolVersion::V311).unwrap();

        assert!(out.is_empty());
    }
}
