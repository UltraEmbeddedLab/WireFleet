use std::io;

use bytes::BytesMut;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::Error;
use crate::packet::{Packet, ProtocolVersion};

/// Reads and writes whole packets on a byte stream such as a TCP or TLS connection.
pub(crate) struct PacketStream<S> {
    stream: S,
    read_buffer: BytesMut,
    write_buffer: BytesMut,
    pub(crate) version: ProtocolVersion,
    pub(crate) max_incoming_size: usize,
}

impl<S: AsyncRead + AsyncWrite + Unpin> PacketStream<S> {
    pub(crate) fn new(stream: S, version: ProtocolVersion, max_incoming_size: usize) -> Self {
        Self {
            stream,
            read_buffer: BytesMut::with_capacity(4096),
            write_buffer: BytesMut::with_capacity(4096),
            version,
            max_incoming_size,
        }
    }

    /// The next packet, or `None` once the peer closed the connection between packets.
    ///
    /// Cancel safe: a partly received packet stays buffered for the next call...
    pub(crate) async fn read(&mut self) -> Result<Option<Packet>, Error> {
        loop {
            if let Some(packet) = Packet::decode(&mut self.read_buffer, self.version, self.max_incoming_size)? {
                return Ok(Some(packet));
            }
            if self.stream.read_buf(&mut self.read_buffer).await? == 0 {
                if self.read_buffer.is_empty() {
                    return Ok(None);
                }
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
        }
    }

    pub(crate) async fn write(&mut self, packet: &Packet) -> Result<(), Error> {
        packet.encode(self.version, &mut self.write_buffer)?;
        self.flush().await
    }

    /// Writes packets that were encoded elsewhere, such as a batch of queued messages.
    pub(crate) async fn write_encoded(&mut self, frames: &[u8]) -> Result<(), Error> {
        self.write_buffer.extend_from_slice(frames);
        self.flush().await
    }

    pub(crate) async fn shutdown(&mut self) {
        let _ = self.stream.shutdown().await;
    }

    async fn flush(&mut self) -> Result<(), Error> {
        self.stream.write_all_buf(&mut self.write_buffer).await?;
        self.stream.flush().await?;
        Ok(())
    }
}
