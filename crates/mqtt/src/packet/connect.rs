use bytes::{BufMut, Bytes, BytesMut};

use super::encoding::{Reader, Writer};
use super::properties::{Context, Properties};
use super::reason::{decode_optional, encode_optional};
use super::{DecodeError, EncodeError, ProtocolVersion, QoS, ReasonCode};
use crate::topic;

const USERNAME_FLAG: u8 = 0x80;
const PASSWORD_FLAG: u8 = 0x40;
const WILL_RETAIN_FLAG: u8 = 0x20;
const WILL_FLAG: u8 = 0x04;
const CLEAN_START_FLAG: u8 = 0x02;
const RESERVED_FLAG: u8 = 0x01;

/// The first packet a client sends. `clean_start` is MQTT 3.1.1's "Clean Session" flag.
#[derive(Clone, Debug, PartialEq)]
pub struct Connect {
    pub protocol: ProtocolVersion,
    pub client_id: String,
    pub clean_start: bool,
    /// Seconds; `0` turns the keep alive mechanism off.
    pub keep_alive: u16,
    pub username: Option<String>,
    pub password: Option<Bytes>,
    pub will: Option<Will>,
    pub properties: Properties,
}

/// The message the server publishes when a client disappears without a DISCONNECT.
#[derive(Clone, Debug, PartialEq)]
pub struct Will {
    pub topic: String,
    pub payload: Bytes,
    pub qos: QoS,
    pub retain: bool,
    pub properties: Properties,
}

impl Connect {
    pub fn new(protocol: ProtocolVersion, client_id: impl Into<String>) -> Self {
        Self {
            protocol,
            client_id: client_id.into(),
            clean_start: true,
            keep_alive: 60,
            username: None,
            password: None,
            will: None,
            properties: Properties::default(),
        }
    }

    pub(crate) fn decode(reader: &mut Reader) -> Result<Self, DecodeError> {
        let name = reader.string()?;
        let level = reader.u8()?;
        let protocol = match (name.as_str(), level) {
            ("MQTT", 4) => ProtocolVersion::V311,
            ("MQTT", 5) => ProtocolVersion::V5,
            ("MQTT" | "MQIsdp", _) => return Err(DecodeError::UnsupportedProtocolVersion(level)),
            _ => return Err(DecodeError::Protocol("unknown protocol name")),
        };

        let flags = reader.u8()?;
        if flags & RESERVED_FLAG != 0 {
            return Err(DecodeError::Malformed("reserved CONNECT flag is set"));
        }
        let has_will = flags & WILL_FLAG != 0;
        let will_qos = QoS::try_from((flags >> 3) & 0b11)?;
        let will_retain = flags & WILL_RETAIN_FLAG != 0;
        if !has_will && (will_qos != QoS::AtMostOnce || will_retain) {
            return Err(DecodeError::Malformed("will QoS or retain set without a will"));
        }
        let has_username = flags & USERNAME_FLAG != 0;
        let has_password = flags & PASSWORD_FLAG != 0;
        if protocol == ProtocolVersion::V311 && has_password && !has_username {
            return Err(DecodeError::Malformed("password without a user name"));
        }

        let keep_alive = reader.u16()?;
        let properties = Properties::decode(reader, protocol, Context::Connect)?;
        if properties.authentication_data.is_some() && properties.authentication_method.is_none() {
            return Err(DecodeError::Protocol("authentication data without a method"));
        }

        let client_id = reader.string()?;
        let will = if has_will {
            let properties = Properties::decode(reader, protocol, Context::Will)?;
            let topic = reader.string()?;
            if !topic::is_valid_name(&topic) {
                return Err(DecodeError::Protocol("invalid will topic"));
            }
            Some(Will {
                topic,
                payload: reader.binary()?,
                qos: will_qos,
                retain: will_retain,
                properties,
            })
        } else {
            None
        };
        let username = if has_username { Some(reader.string()?) } else { None };
        let password = if has_password { Some(reader.binary()?) } else { None };

        Ok(Self {
            protocol,
            client_id,
            clean_start: flags & CLEAN_START_FLAG != 0,
            keep_alive,
            username,
            password,
            will,
            properties,
        })
    }

    pub(crate) fn encode(&self, out: &mut BytesMut) -> Result<(), EncodeError> {
        out.put_string("MQTT")?;
        out.put_u8(self.protocol.level());
        out.put_u8(self.flags());
        out.put_u16(self.keep_alive);
        self.properties.encode(out, self.protocol)?;
        out.put_string(&self.client_id)?;
        if let Some(will) = &self.will {
            will.properties.encode(out, self.protocol)?;
            out.put_string(&will.topic)?;
            out.put_binary(&will.payload)?;
        }
        if let Some(username) = &self.username {
            out.put_string(username)?;
        }
        if let Some(password) = &self.password {
            out.put_binary(password)?;
        }

        Ok(())
    }

    fn flags(&self) -> u8 {
        let mut flags = 0;
        if self.username.is_some() {
            flags |= USERNAME_FLAG;
        }
        if self.password.is_some() {
            flags |= PASSWORD_FLAG;
        }
        if let Some(will) = &self.will {
            flags |= WILL_FLAG | (will.qos as u8) << 3;
            if will.retain {
                flags |= WILL_RETAIN_FLAG;
            }
        }
        if self.clean_start {
            flags |= CLEAN_START_FLAG;
        }
        flags
    }
}

/// The server's answer to CONNECT.
#[derive(Clone, Debug, PartialEq)]
pub struct ConnAck {
    pub session_present: bool,
    pub reason: ReasonCode,
    pub properties: Properties,
}

impl ConnAck {
    pub fn new(reason: ReasonCode, session_present: bool) -> Self {
        Self {
            session_present,
            reason,
            properties: Properties::default(),
        }
    }

    pub(crate) fn decode(reader: &mut Reader, version: ProtocolVersion) -> Result<Self, DecodeError> {
        let flags = reader.u8()?;
        if flags & !1 != 0 {
            return Err(DecodeError::Malformed("reserved CONNACK flag is set"));
        }
        let code = reader.u8()?;
        let reason = match version {
            ProtocolVersion::V311 => ReasonCode::from_v311_connack(code)?,
            ProtocolVersion::V5 => ReasonCode::try_from(code)?,
        };
        if reason != ReasonCode::Success && !reason.is_error() {
            return Err(DecodeError::Protocol(
                "CONNACK reason code is neither success nor an error",
            ));
        }

        Ok(Self {
            session_present: flags & 1 != 0,
            reason,
            properties: Properties::decode(reader, version, Context::ConnAck)?,
        })
    }

    pub(crate) fn encode(&self, version: ProtocolVersion, out: &mut BytesMut) -> Result<(), EncodeError> {
        out.put_u8(u8::from(self.session_present));
        out.put_u8(match version {
            ProtocolVersion::V311 => self.reason.to_v311_connack(),
            ProtocolVersion::V5 => self.reason as u8,
        });
        self.properties.encode(out, version)
    }
}

/// Ends a connection. MQTT 3.1.1 only lets clients send it, without a reason.
#[derive(Clone, Debug, PartialEq)]
pub struct Disconnect {
    pub reason: ReasonCode,
    pub properties: Properties,
}

impl Disconnect {
    pub fn new(reason: ReasonCode) -> Self {
        Self {
            reason,
            properties: Properties::default(),
        }
    }

    pub(crate) fn decode(reader: &mut Reader, version: ProtocolVersion) -> Result<Self, DecodeError> {
        let (reason, properties) = decode_optional(reader, version, Context::Disconnect)?;
        Ok(Self { reason, properties })
    }

    pub(crate) fn encode(&self, version: ProtocolVersion, out: &mut BytesMut) -> Result<(), EncodeError> {
        encode_optional(out, version, self.reason, &self.properties)
    }
}

/// An MQTT 5.0 enhanced authentication exchange.
#[derive(Clone, Debug, PartialEq)]
pub struct Auth {
    pub reason: ReasonCode,
    pub properties: Properties,
}

impl Auth {
    pub(crate) fn decode(reader: &mut Reader) -> Result<Self, DecodeError> {
        let (reason, properties) = decode_optional(reader, ProtocolVersion::V5, Context::Auth)?;
        Ok(Self { reason, properties })
    }

    pub(crate) fn encode(&self, out: &mut BytesMut) -> Result<(), EncodeError> {
        encode_optional(out, ProtocolVersion::V5, self.reason, &self.properties)
    }
}
