use bytes::{BufMut, Bytes, BytesMut};

use super::encoding::{Reader, Writer};
use super::properties::{Context, Properties};
use super::reason::{decode_optional, encode_optional};
use super::{DecodeError, EncodeError, ProtocolVersion, QoS, ReasonCode};

/// An application message. `packet_id` is `0` for QoS 0 and non-zero otherwise.
#[derive(Clone, Debug, PartialEq)]
pub struct Publish {
    pub dup: bool,
    pub qos: QoS,
    pub retain: bool,
    pub topic: String,
    pub packet_id: u16,
    pub payload: Bytes,
    pub properties: Properties,
}

impl Publish {
    /// A QoS 0 message that is not retained.
    pub fn new(topic: impl Into<String>, payload: impl Into<Bytes>) -> Self {
        Self {
            dup: false,
            qos: QoS::AtMostOnce,
            retain: false,
            topic: topic.into(),
            packet_id: 0,
            payload: payload.into(),
            properties: Properties::default(),
        }
    }

    pub(crate) fn flags(&self) -> u8 {
        u8::from(self.dup) << 3 | (self.qos as u8) << 1 | u8::from(self.retain)
    }

    pub(crate) fn decode(flags: u8, reader: &mut Reader, version: ProtocolVersion) -> Result<Self, DecodeError> {
        let qos = QoS::try_from((flags >> 1) & 0b11)?;
        let dup = flags & 0b1000 != 0;
        if dup && qos == QoS::AtMostOnce {
            return Err(DecodeError::Protocol("DUP flag set on a QoS 0 message"));
        }

        let topic = reader.string()?;
        if topic.contains(['+', '#']) {
            return Err(DecodeError::Protocol("topic name contains a wildcard"));
        }
        let packet_id = match qos {
            QoS::AtMostOnce => 0,
            _ => reader.packet_id()?,
        };
        let properties = Properties::decode(reader, version, Context::Publish)?;
        if topic.is_empty() && properties.topic_alias.is_none() {
            return Err(DecodeError::Protocol("topic name is empty"));
        }

        Ok(Self {
            dup,
            qos,
            retain: flags & 1 != 0,
            topic,
            packet_id,
            payload: reader.rest(),
            properties,
        })
    }

    pub(crate) fn encode(&self, version: ProtocolVersion, out: &mut BytesMut) -> Result<(), EncodeError> {
        out.put_string(&self.topic)?;
        if self.qos != QoS::AtMostOnce {
            out.put_u16(self.packet_id);
        }
        self.properties.encode(out, version)?;
        out.put_slice(&self.payload);
        Ok(())
    }
}

/// PUBACK, PUBREC, PUBREL or PUBCOMP: the packets of the QoS 1 and QoS 2 flows.
#[derive(Clone, Debug, PartialEq)]
pub struct Ack {
    pub packet_id: u16,
    pub reason: ReasonCode,
    pub properties: Properties,
}

impl Ack {
    pub fn new(packet_id: u16) -> Self {
        Self::with_reason(packet_id, ReasonCode::Success)
    }

    pub fn with_reason(packet_id: u16, reason: ReasonCode) -> Self {
        Self {
            packet_id,
            reason,
            properties: Properties::default(),
        }
    }

    pub(crate) fn decode(reader: &mut Reader, version: ProtocolVersion) -> Result<Self, DecodeError> {
        let packet_id = reader.packet_id()?;
        let (reason, properties) = decode_optional(reader, version, Context::Ack)?;

        Ok(Self {
            packet_id,
            reason,
            properties,
        })
    }

    pub(crate) fn encode(&self, version: ProtocolVersion, out: &mut BytesMut) -> Result<(), EncodeError> {
        out.put_u16(self.packet_id);
        encode_optional(out, version, self.reason, &self.properties)
    }
}
