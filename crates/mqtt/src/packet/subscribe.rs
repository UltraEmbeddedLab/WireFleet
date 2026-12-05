use bytes::{BufMut, BytesMut};

use super::encoding::{Reader, Writer};
use super::properties::{Context, Properties};
use super::{DecodeError, EncodeError, ProtocolVersion, QoS, ReasonCode};

#[derive(Clone, Debug, PartialEq)]
pub struct Subscribe {
    pub packet_id: u16,
    pub subscriptions: Vec<Subscription>,
    pub properties: Properties,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subscription {
    pub filter: String,
    pub options: SubscriptionOptions,
}

/// How a subscription receives messages. Only `qos` exists in MQTT 3.1.1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SubscriptionOptions {
    pub qos: QoS,
    /// Do not deliver the client's own messages back to it.
    pub no_local: bool,
    /// Keep the RETAIN flag of forwarded messages instead of clearing it.
    pub retain_as_published: bool,
    pub retain_handling: RetainHandling,
}

/// When the server sends retained messages for a new subscription.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RetainHandling {
    #[default]
    OnSubscribe = 0,
    OnNewSubscription = 1,
    Never = 2,
}

impl Subscription {
    pub fn new(filter: impl Into<String>, qos: QoS) -> Self {
        Self {
            filter: filter.into(),
            options: SubscriptionOptions {
                qos,
                ..SubscriptionOptions::default()
            },
        }
    }
}

impl SubscriptionOptions {
    fn decode(byte: u8, version: ProtocolVersion) -> Result<Self, DecodeError> {
        let reserved = match version {
            ProtocolVersion::V311 => 0b1111_1100,
            ProtocolVersion::V5 => 0b1100_0000,
        };
        if byte & reserved != 0 {
            return Err(DecodeError::Malformed("reserved subscription option bits are set"));
        }
        let retain_handling = match (byte >> 4) & 0b11 {
            0 => RetainHandling::OnSubscribe,
            1 => RetainHandling::OnNewSubscription,
            2 => RetainHandling::Never,
            _ => return Err(DecodeError::Protocol("invalid retain handling option")),
        };

        Ok(Self {
            qos: QoS::try_from(byte & 0b11)?,
            no_local: byte & 0b0100 != 0,
            retain_as_published: byte & 0b1000 != 0,
            retain_handling,
        })
    }

    fn encode(self, version: ProtocolVersion) -> u8 {
        match version {
            ProtocolVersion::V311 => self.qos as u8,
            ProtocolVersion::V5 => {
                self.qos as u8
                    | u8::from(self.no_local) << 2
                    | u8::from(self.retain_as_published) << 3
                    | (self.retain_handling as u8) << 4
            }
        }
    }
}

impl Subscribe {
    pub(crate) fn decode(reader: &mut Reader, version: ProtocolVersion) -> Result<Self, DecodeError> {
        let packet_id = reader.packet_id()?;
        let properties = Properties::decode(reader, version, Context::Subscribe)?;
        let mut subscriptions = Vec::new();
        while !reader.is_empty() {
            let filter = reader.string()?;
            let options = SubscriptionOptions::decode(reader.u8()?, version)?;
            subscriptions.push(Subscription { filter, options });
        }
        if subscriptions.is_empty() {
            return Err(DecodeError::Protocol("SUBSCRIBE without topic filters"));
        }

        Ok(Self {
            packet_id,
            subscriptions,
            properties,
        })
    }

    pub(crate) fn encode(&self, version: ProtocolVersion, out: &mut BytesMut) -> Result<(), EncodeError> {
        out.put_u16(self.packet_id);
        self.properties.encode(out, version)?;
        for subscription in &self.subscriptions {
            out.put_string(&subscription.filter)?;
            out.put_u8(subscription.options.encode(version));
        }
        Ok(())
    }
}

/// The server's answer to SUBSCRIBE, with one reason code per topic filter.
#[derive(Clone, Debug, PartialEq)]
pub struct SubAck {
    pub packet_id: u16,
    pub reasons: Vec<ReasonCode>,
    pub properties: Properties,
}

impl SubAck {
    pub(crate) fn decode(reader: &mut Reader, version: ProtocolVersion) -> Result<Self, DecodeError> {
        let packet_id = reader.packet_id()?;
        let properties = Properties::decode(reader, version, Context::SubAck)?;
        let mut reasons = Vec::new();
        while !reader.is_empty() {
            let code = reader.u8()?;
            reasons.push(match version {
                ProtocolVersion::V311 => ReasonCode::from_v311_suback(code)?,
                ProtocolVersion::V5 => ReasonCode::try_from(code)?,
            });
        }

        Ok(Self {
            packet_id,
            reasons,
            properties,
        })
    }

    pub(crate) fn encode(&self, version: ProtocolVersion, out: &mut BytesMut) -> Result<(), EncodeError> {
        out.put_u16(self.packet_id);
        self.properties.encode(out, version)?;
        for reason in &self.reasons {
            out.put_u8(match version {
                ProtocolVersion::V311 => reason.to_v311_suback(),
                ProtocolVersion::V5 => *reason as u8,
            });
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Unsubscribe {
    pub packet_id: u16,
    pub filters: Vec<String>,
    pub properties: Properties,
}

impl Unsubscribe {
    pub(crate) fn decode(reader: &mut Reader, version: ProtocolVersion) -> Result<Self, DecodeError> {
        let packet_id = reader.packet_id()?;
        let properties = Properties::decode(reader, version, Context::Unsubscribe)?;
        let mut filters = Vec::new();
        while !reader.is_empty() {
            filters.push(reader.string()?);
        }
        if filters.is_empty() {
            return Err(DecodeError::Protocol("UNSUBSCRIBE without topic filters"));
        }

        Ok(Self {
            packet_id,
            filters,
            properties,
        })
    }

    pub(crate) fn encode(&self, version: ProtocolVersion, out: &mut BytesMut) -> Result<(), EncodeError> {
        out.put_u16(self.packet_id);
        self.properties.encode(out, version)?;
        for filter in &self.filters {
            out.put_string(filter)?;
        }
        Ok(())
    }
}

/// The server's answer to UNSUBSCRIBE. Only MQTT 5.0 carries reason codes.
#[derive(Clone, Debug, PartialEq)]
pub struct UnsubAck {
    pub packet_id: u16,
    pub reasons: Vec<ReasonCode>,
    pub properties: Properties,
}

impl UnsubAck {
    pub(crate) fn decode(reader: &mut Reader, version: ProtocolVersion) -> Result<Self, DecodeError> {
        let packet_id = reader.packet_id()?;
        let properties = Properties::decode(reader, version, Context::UnsubAck)?;
        let mut reasons = Vec::new();
        while version == ProtocolVersion::V5 && !reader.is_empty() {
            reasons.push(ReasonCode::try_from(reader.u8()?)?);
        }

        Ok(Self {
            packet_id,
            reasons,
            properties,
        })
    }

    pub(crate) fn encode(&self, version: ProtocolVersion, out: &mut BytesMut) -> Result<(), EncodeError> {
        out.put_u16(self.packet_id);
        if version == ProtocolVersion::V5 {
            self.properties.encode(out, version)?;
            for reason in &self.reasons {
                out.put_u8(*reason as u8);
            }
        }
        Ok(())
    }
}
