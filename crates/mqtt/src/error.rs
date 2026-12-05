use std::io;

use thiserror::Error;

use crate::packet::{DecodeError, EncodeError, ReasonCode};

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Decode(#[from] DecodeError),
    #[error(transparent)]
    Encode(#[from] EncodeError),
    #[error(transparent)]
    Tls(#[from] rustls::Error),
    #[error("invalid PEM: {0}")]
    Pem(#[from] rustls::pki_types::pem::Error),
    #[error("`{0}` is not a valid topic name")]
    InvalidTopic(String),
    #[error("the server refused the connection: {0:?}")]
    ConnectionRefused(ReasonCode),
    #[error("the server rejected the request: {0:?}")]
    Rejected(ReasonCode),
    #[error("the server does not support {0}")]
    Unsupported(&'static str),
    #[error("invalid request: {0}")]
    InvalidRequest(&'static str),
    #[error("the packet is larger than the server accepts")]
    PacketTooLarge,
    #[error("the server sent an unexpected packet")]
    UnexpectedPacket,
    #[error("timed out")]
    Timeout,
    #[error("the connection is closed")]
    Disconnected,
}
