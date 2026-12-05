use bytes::{BufMut, BytesMut};

use super::encoding::Reader;
use super::properties::{Context, Properties};
use super::{DecodeError, EncodeError, ProtocolVersion, QoS};

macro_rules! reason_codes {
    ($($(#[$meta:meta])* $name:ident = $value:literal,)+) => {
        /// An MQTT 5.0 reason code. MQTT 3.1.1 return codes map onto the closest of them.
        ///
        /// `0x00` means "Success", "Normal disconnection" or "Granted QoS 0" depending on the packet,
        /// so all three are [`ReasonCode::Success`].
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum ReasonCode {
            $($(#[$meta])* $name = $value,)+
        }

        impl TryFrom<u8> for ReasonCode {
            type Error = DecodeError;

            fn try_from(value: u8) -> Result<Self, DecodeError> {
                match value {
                    $($value => Ok(ReasonCode::$name),)+
                    _ => Err(DecodeError::Protocol("unknown reason code")),
                }
            }
        }
    };
}

reason_codes! {
    Success = 0x00,
    GrantedQoS1 = 0x01,
    GrantedQoS2 = 0x02,
    DisconnectWithWillMessage = 0x04,
    NoMatchingSubscribers = 0x10,
    NoSubscriptionExisted = 0x11,
    ContinueAuthentication = 0x18,
    ReAuthenticate = 0x19,
    UnspecifiedError = 0x80,
    MalformedPacket = 0x81,
    ProtocolError = 0x82,
    ImplementationSpecificError = 0x83,
    UnsupportedProtocolVersion = 0x84,
    ClientIdentifierNotValid = 0x85,
    BadUserNameOrPassword = 0x86,
    NotAuthorized = 0x87,
    ServerUnavailable = 0x88,
    ServerBusy = 0x89,
    Banned = 0x8A,
    ServerShuttingDown = 0x8B,
    BadAuthenticationMethod = 0x8C,
    KeepAliveTimeout = 0x8D,
    SessionTakenOver = 0x8E,
    TopicFilterInvalid = 0x8F,
    TopicNameInvalid = 0x90,
    PacketIdentifierInUse = 0x91,
    PacketIdentifierNotFound = 0x92,
    ReceiveMaximumExceeded = 0x93,
    TopicAliasInvalid = 0x94,
    PacketTooLarge = 0x95,
    MessageRateTooHigh = 0x96,
    QuotaExceeded = 0x97,
    AdministrativeAction = 0x98,
    PayloadFormatInvalid = 0x99,
    RetainNotSupported = 0x9A,
    QoSNotSupported = 0x9B,
    UseAnotherServer = 0x9C,
    ServerMoved = 0x9D,
    SharedSubscriptionsNotSupported = 0x9E,
    ConnectionRateExceeded = 0x9F,
    MaximumConnectTime = 0xA0,
    SubscriptionIdentifiersNotSupported = 0xA1,
    WildcardSubscriptionsNotSupported = 0xA2,
}

impl ReasonCode {
    pub fn is_error(self) -> bool {
        self as u8 >= 0x80
    }

    /// The SUBACK code that grants a subscription at `qos`.
    pub fn granted(qos: QoS) -> Self {
        match qos {
            QoS::AtMostOnce => ReasonCode::Success,
            QoS::AtLeastOnce => ReasonCode::GrantedQoS1,
            QoS::ExactlyOnce => ReasonCode::GrantedQoS2,
        }
    }

    /// The reason for answering PUBREL or PUBREC about a packet identifier that is or is not in use.
    pub(crate) fn found(found: bool) -> Self {
        match found {
            true => ReasonCode::Success,
            false => ReasonCode::PacketIdentifierNotFound,
        }
    }

    pub(crate) fn from_v311_connack(code: u8) -> Result<Self, DecodeError> {
        Ok(match code {
            0 => ReasonCode::Success,
            1 => ReasonCode::UnsupportedProtocolVersion,
            2 => ReasonCode::ClientIdentifierNotValid,
            3 => ReasonCode::ServerUnavailable,
            4 => ReasonCode::BadUserNameOrPassword,
            5 => ReasonCode::NotAuthorized,
            _ => return Err(DecodeError::Protocol("unknown CONNACK return code")),
        })
    }

    pub(crate) fn to_v311_connack(self) -> u8 {
        match self {
            ReasonCode::Success => 0,
            ReasonCode::UnsupportedProtocolVersion => 1,
            ReasonCode::ClientIdentifierNotValid => 2,
            ReasonCode::BadUserNameOrPassword | ReasonCode::BadAuthenticationMethod => 4,
            ReasonCode::NotAuthorized | ReasonCode::Banned => 5,
            _ => 3,
        }
    }

    pub(crate) fn from_v311_suback(code: u8) -> Result<Self, DecodeError> {
        match code {
            0x00..=0x02 => ReasonCode::try_from(code),
            0x80 => Ok(ReasonCode::UnspecifiedError),
            _ => Err(DecodeError::Protocol("unknown SUBACK return code")),
        }
    }

    pub(crate) fn to_v311_suback(self) -> u8 {
        if self.is_error() { 0x80 } else { self as u8 }
    }
}

/// Reads the reason code and properties that MQTT 5.0 lets acknowledgements, DISCONNECT and AUTH
/// omit when they are "Success" and empty.
pub(crate) fn decode_optional(
    reader: &mut Reader,
    version: ProtocolVersion,
    context: Context,
) -> Result<(ReasonCode, Properties), DecodeError> {
    if version == ProtocolVersion::V311 || reader.is_empty() {
        return Ok((ReasonCode::Success, Properties::default()));
    }

    let reason = ReasonCode::try_from(reader.u8()?)?;
    let properties = if reader.is_empty() {
        Properties::default()
    } else {
        Properties::decode(reader, version, context)?
    };

    Ok((reason, properties))
}

pub(crate) fn encode_optional(
    out: &mut BytesMut,
    version: ProtocolVersion,
    reason: ReasonCode,
    properties: &Properties,
) -> Result<(), EncodeError> {
    if version == ProtocolVersion::V311 || (reason == ReasonCode::Success && properties.is_empty()) {
        return Ok(());
    }

    out.put_u8(reason as u8);
    if !properties.is_empty() {
        properties.encode(out, version)?;
    }

    Ok(())
}
