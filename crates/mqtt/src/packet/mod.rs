//! The control packets of MQTT 3.1.1 and 5.0 and their wire format.
//!
//! Both versions share one set of packet types. Fields that only exist in MQTT 5.0, such as
//! properties and most reason codes, are dropped when encoding for 3.1.1 and left at their defaults
//! when decoding it.

mod connect;
mod encoding;
mod properties;
mod publish;
mod reason;
mod subscribe;

use bytes::{Buf, BufMut, BytesMut};
use thiserror::Error;

pub use connect::{Auth, ConnAck, Connect, Disconnect, Will};
pub use properties::Properties;
pub use publish::{Ack, Publish};
pub use reason::ReasonCode;
pub use subscribe::{RetainHandling, SubAck, Subscribe, Subscription, SubscriptionOptions, UnsubAck, Unsubscribe};

use encoding::{MAX_VARIABLE_INTEGER, Reader, Writer};

const CONNECT: u8 = 1;
const CONNACK: u8 = 2;
const PUBLISH: u8 = 3;
const PUBACK: u8 = 4;
const PUBREC: u8 = 5;
const PUBREL: u8 = 6;
const PUBCOMP: u8 = 7;
const SUBSCRIBE: u8 = 8;
const SUBACK: u8 = 9;
const UNSUBSCRIBE: u8 = 10;
const UNSUBACK: u8 = 11;
const PINGREQ: u8 = 12;
const PINGRESP: u8 = 13;
const DISCONNECT: u8 = 14;
const AUTH: u8 = 15;

/// The flags that PUBREL, SUBSCRIBE and UNSUBSCRIBE must carry in their fixed header...
const REQUIRED_FLAGS: u8 = 0b0010;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProtocolVersion {
    V311,
    V5,
}

impl ProtocolVersion {
    fn level(self) -> u8 {
        match self {
            ProtocolVersion::V311 => 4,
            ProtocolVersion::V5 => 5,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum QoS {
    #[default]
    AtMostOnce = 0,
    AtLeastOnce = 1,
    ExactlyOnce = 2,
}

impl TryFrom<u8> for QoS {
    type Error = DecodeError;

    fn try_from(value: u8) -> Result<Self, DecodeError> {
        match value {
            0 => Ok(QoS::AtMostOnce),
            1 => Ok(QoS::AtLeastOnce),
            2 => Ok(QoS::ExactlyOnce),
            _ => Err(DecodeError::Malformed("QoS 3 does not exist")),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Packet {
    Connect(Box<Connect>),
    ConnAck(ConnAck),
    Publish(Publish),
    PubAck(Ack),
    PubRec(Ack),
    PubRel(Ack),
    PubComp(Ack),
    Subscribe(Subscribe),
    SubAck(SubAck),
    Unsubscribe(Unsubscribe),
    UnsubAck(UnsubAck),
    PingReq,
    PingResp,
    Disconnect(Disconnect),
    Auth(Auth),
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum DecodeError {
    #[error("malformed packet: {0}")]
    Malformed(&'static str),
    #[error("protocol error: {0}")]
    Protocol(&'static str),
    #[error("unsupported protocol level {0}")]
    UnsupportedProtocolVersion(u8),
    #[error("packet is larger than the maximum packet size")]
    PacketTooLarge,
}

impl DecodeError {
    /// The reason code to close the connection with.
    pub fn reason_code(&self) -> ReasonCode {
        match self {
            DecodeError::Malformed(_) => ReasonCode::MalformedPacket,
            DecodeError::Protocol(_) => ReasonCode::ProtocolError,
            DecodeError::UnsupportedProtocolVersion(_) => ReasonCode::UnsupportedProtocolVersion,
            DecodeError::PacketTooLarge => ReasonCode::PacketTooLarge,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum EncodeError {
    #[error("a string or binary field is longer than 65,535 bytes")]
    FieldTooLong,
    #[error("the packet is larger than MQTT allows")]
    PacketTooLarge,
}

impl Packet {
    /// Takes one packet off the front of `buffer`, or returns `None` until all of it has arrived.
    ///
    /// CONNECT carries its own protocol version; every other packet is decoded as `version`.
    /// Packets whose fixed header announces more than `max_size` bytes are rejected before they
    /// are buffered, and nothing is allocated for a packet before its bytes arrive.
    pub fn decode(
        buffer: &mut BytesMut,
        version: ProtocolVersion,
        max_size: usize,
    ) -> Result<Option<Self>, DecodeError> {
        let Some((header_length, remaining_length)) = frame_length(buffer)? else {
            return Ok(None);
        };
        let size = header_length + remaining_length;
        if size > max_size {
            return Err(DecodeError::PacketTooLarge);
        }
        if buffer.len() < size {
            return Ok(None);
        }

        let first_byte = buffer[0];
        let mut frame = buffer.split_to(size).freeze();
        frame.advance(header_length);

        decode_body(first_byte, Reader::new(frame), version).map(Some)
    }

    pub fn encode(&self, version: ProtocolVersion, out: &mut BytesMut) -> Result<(), EncodeError> {
        let mut body = BytesMut::new();
        let first_byte = match self {
            Packet::Connect(connect) => {
                connect.encode(&mut body)?;
                CONNECT << 4
            }
            Packet::ConnAck(connack) => {
                connack.encode(version, &mut body)?;
                CONNACK << 4
            }
            Packet::Publish(publish) => {
                publish.encode(version, &mut body)?;
                PUBLISH << 4 | publish.flags()
            }
            Packet::PubAck(ack) => {
                ack.encode(version, &mut body)?;
                PUBACK << 4
            }
            Packet::PubRec(ack) => {
                ack.encode(version, &mut body)?;
                PUBREC << 4
            }
            Packet::PubRel(ack) => {
                ack.encode(version, &mut body)?;
                PUBREL << 4 | REQUIRED_FLAGS
            }
            Packet::PubComp(ack) => {
                ack.encode(version, &mut body)?;
                PUBCOMP << 4
            }
            Packet::Subscribe(subscribe) => {
                subscribe.encode(version, &mut body)?;
                SUBSCRIBE << 4 | REQUIRED_FLAGS
            }
            Packet::SubAck(suback) => {
                suback.encode(version, &mut body)?;
                SUBACK << 4
            }
            Packet::Unsubscribe(unsubscribe) => {
                unsubscribe.encode(version, &mut body)?;
                UNSUBSCRIBE << 4 | REQUIRED_FLAGS
            }
            Packet::UnsubAck(unsuback) => {
                unsuback.encode(version, &mut body)?;
                UNSUBACK << 4
            }
            Packet::PingReq => PINGREQ << 4,
            Packet::PingResp => PINGRESP << 4,
            Packet::Disconnect(disconnect) => {
                disconnect.encode(version, &mut body)?;
                DISCONNECT << 4
            }
            Packet::Auth(auth) => {
                auth.encode(&mut body)?;
                AUTH << 4
            }
        };

        if body.len() > MAX_VARIABLE_INTEGER {
            return Err(EncodeError::PacketTooLarge);
        }
        out.put_u8(first_byte);
        out.put_variable_integer(body.len())?;
        out.put_slice(&body);

        Ok(())
    }
}

/// The length of the fixed header and the Remaining Length it announces, once both are buffered.
fn frame_length(buffer: &[u8]) -> Result<Option<(usize, usize)>, DecodeError> {
    let mut remaining_length = 0;
    for (index, byte) in buffer.iter().skip(1).take(4).enumerate() {
        if *byte == 0 && index > 0 {
            return Err(DecodeError::Malformed("remaining length is not minimally encoded"));
        }
        remaining_length |= usize::from(byte & 0x7F) << (7 * index);
        if byte & 0x80 == 0 {
            return Ok(Some((index + 2, remaining_length)));
        }
    }

    if buffer.len() > 4 {
        return Err(DecodeError::Malformed("remaining length is longer than four bytes"));
    }
    Ok(None)
}

fn decode_body(first_byte: u8, mut body: Reader, version: ProtocolVersion) -> Result<Packet, DecodeError> {
    let (kind, flags) = (first_byte >> 4, first_byte & 0x0F);
    let expected_flags = match kind {
        PUBREL | SUBSCRIBE | UNSUBSCRIBE => REQUIRED_FLAGS,
        _ => 0,
    };
    if kind != PUBLISH && flags != expected_flags {
        return Err(DecodeError::Malformed("invalid fixed header flags"));
    }

    let packet = match kind {
        CONNECT => Packet::Connect(Box::new(Connect::decode(&mut body)?)),
        CONNACK => Packet::ConnAck(ConnAck::decode(&mut body, version)?),
        PUBLISH => Packet::Publish(Publish::decode(flags, &mut body, version)?),
        PUBACK => Packet::PubAck(Ack::decode(&mut body, version)?),
        PUBREC => Packet::PubRec(Ack::decode(&mut body, version)?),
        PUBREL => Packet::PubRel(Ack::decode(&mut body, version)?),
        PUBCOMP => Packet::PubComp(Ack::decode(&mut body, version)?),
        SUBSCRIBE => Packet::Subscribe(Subscribe::decode(&mut body, version)?),
        SUBACK => Packet::SubAck(SubAck::decode(&mut body, version)?),
        UNSUBSCRIBE => Packet::Unsubscribe(Unsubscribe::decode(&mut body, version)?),
        UNSUBACK => Packet::UnsubAck(UnsubAck::decode(&mut body, version)?),
        PINGREQ => Packet::PingReq,
        PINGRESP => Packet::PingResp,
        DISCONNECT => Packet::Disconnect(Disconnect::decode(&mut body, version)?),
        AUTH if version == ProtocolVersion::V5 => Packet::Auth(Auth::decode(&mut body)?),
        _ => return Err(DecodeError::Malformed("unknown packet type")),
    };

    if !body.is_empty() {
        return Err(DecodeError::Malformed("unexpected bytes at the end of the packet"));
    }
    Ok(packet)
}

#[cfg(test)]
mod tests;
