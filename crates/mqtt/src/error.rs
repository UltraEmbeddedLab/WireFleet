use std::io;

use thiserror::Error;

use crate::packet::{DecodeError, EncodeError};

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Decode(#[from] DecodeError),
    #[error(transparent)]
    Encode(#[from] EncodeError),
    #[error("`{0}` is not a valid topic name")]
    InvalidTopic(String),
}
