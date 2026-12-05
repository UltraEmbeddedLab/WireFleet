//! An MQTT 3.1.1 and 5.0 client.
//!
//! [`Client::connect`] sends CONNECT over any byte stream, such as TCP or [TLS](crate::tls), and
//! hands the connection to a background task. [`Client`] sends requests to that task and waits for
//! their acknowledgements, while [`Events`] yields the messages the server delivers. Keep receiving
//! events: a full event queue pauses the connection until there is room again.
//!
//! The client does not reconnect by itself. When [`Events::next`] reports the disconnection, connect
//! again; sessions that the server kept resume with `clean_start` set to `false`. Each [`Client`]
//! tracks QoS 1 and 2 flows for its own connection only, so a publish that failed with
//! [`Error::Disconnected`] is not resent by the next one; publish it again if it matters.

mod driver;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpStream, ToSocketAddrs};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::pki_types::ServerName;

use crate::Error;
use crate::packet::{Connect, Packet, ProtocolVersion, Publish, ReasonCode, SubAck, Subscription, UnsubAck};
use crate::tls::ClientConfig;
use crate::transport::PacketStream;
use driver::{Driver, Request};

/// How long each step of connecting may take: the TCP connection, the TLS handshake and CONNACK.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// The largest packet the client accepts from the server.
const MAX_INCOMING_PACKET_SIZE: usize = 16 * 1024 * 1024;
const EVENT_QUEUE: usize = 1024;

/// A handle to a connection. Clones share the connection, which closes once every clone is dropped.
#[derive(Clone)]
pub struct Client {
    requests: mpsc::Sender<Request>,
    connected: Arc<AtomicBool>,
    client_id: Arc<str>,
    session_present: bool,
}

/// What happens on a connection besides the answers to requests.
#[expect(clippy::large_enum_variant, reason = "messages are the common event")]
#[derive(Debug, PartialEq)]
pub enum Event {
    Message(Publish),
    /// The connection ended. MQTT 5.0 servers say why with a reason code.
    Disconnected(Option<ReasonCode>),
}

pub struct Events {
    receiver: mpsc::Receiver<Event>,
}

impl Events {
    /// The next event, or `None` after the client disconnected on purpose.
    pub async fn next(&mut self) -> Option<Event> {
        self.receiver.recv().await
    }
}

impl Client {
    /// Connects over TCP.
    pub async fn connect_tcp(address: impl ToSocketAddrs, connect: Connect) -> Result<(Self, Events), Error> {
        let stream = open_tcp(address).await?;
        Self::connect(stream, connect).await
    }

    /// Connects over TLS, checking that the server's certificate is valid for `server_name`.
    pub async fn connect_tls(
        address: impl ToSocketAddrs,
        server_name: &str,
        config: Arc<ClientConfig>,
        connect: Connect,
    ) -> Result<(Self, Events), Error> {
        let server_name = ServerName::try_from(server_name.to_owned())
            .map_err(|_| Error::InvalidRequest("the server name is not a valid DNS name or IP address"))?;
        let stream = open_tcp(address).await?;
        let handshake = TlsConnector::from(config).connect(server_name, stream);
        let stream = timeout(CONNECT_TIMEOUT, handshake)
            .await
            .map_err(|_| Error::Timeout)??;
        Self::connect(stream, connect).await
    }

    /// Sends CONNECT over `stream` and waits for the server to accept it.
    pub async fn connect<S>(stream: S, connect: Connect) -> Result<(Self, Events), Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let mut stream = PacketStream::new(stream, connect.protocol, MAX_INCOMING_PACKET_SIZE);
        stream.write(&Packet::Connect(Box::new(connect.clone()))).await?;

        let connack = match timeout(CONNECT_TIMEOUT, stream.read()).await {
            Err(_) => return Err(Error::Timeout),
            Ok(Ok(Some(Packet::ConnAck(connack)))) => connack,
            Ok(Ok(Some(_))) => return Err(Error::UnexpectedPacket),
            Ok(Ok(None)) => return Err(Error::Disconnected),
            Ok(Err(error)) => return Err(error),
        };
        if connack.reason.is_error() {
            return Err(Error::ConnectionRefused(connack.reason));
        }

        let client_id: Arc<str> = match &connack.properties.assigned_client_identifier {
            Some(assigned) if connect.protocol == ProtocolVersion::V5 => assigned.as_str().into(),
            _ => connect.client_id.as_str().into(),
        };
        let connected = Arc::new(AtomicBool::new(true));
        let (requests, request_receiver) = mpsc::channel(64);
        let (event_sender, receiver) = mpsc::channel(EVENT_QUEUE);
        let driver = Driver::new(
            stream,
            &connect,
            &connack,
            request_receiver,
            event_sender,
            Arc::clone(&connected),
        );
        tokio::spawn(driver.run());

        let client = Self {
            requests,
            connected,
            client_id,
            session_present: connack.session_present,
        };
        Ok((client, Events { receiver }))
    }

    /// The client id, including one the server assigned.
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    pub fn session_present(&self) -> bool {
        self.session_present
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    /// Publishes a message. QoS 1 and 2 messages resolve once the server acknowledged them.
    pub async fn publish(&self, publish: Publish) -> Result<(), Error> {
        self.request(|respond| Request::Publish(publish, respond)).await
    }

    /// Subscribes and returns the server's answer, with one reason code per subscription.
    pub async fn subscribe(&self, subscriptions: impl IntoIterator<Item = Subscription>) -> Result<SubAck, Error> {
        let subscriptions = subscriptions.into_iter().collect();
        self.request(|respond| Request::Subscribe(subscriptions, respond)).await
    }

    pub async fn unsubscribe(&self, filters: impl IntoIterator<Item = impl Into<String>>) -> Result<UnsubAck, Error> {
        let filters = filters.into_iter().map(Into::into).collect();
        self.request(|respond| Request::Unsubscribe(filters, respond)).await
    }

    /// Disconnects normally, so the server discards the will.
    pub async fn disconnect(&self) -> Result<(), Error> {
        self.request(Request::Disconnect).await
    }

    async fn request<T>(&self, request: impl FnOnce(oneshot::Sender<Result<T, Error>>) -> Request) -> Result<T, Error> {
        let (respond, response) = oneshot::channel();
        self.requests
            .send(request(respond))
            .await
            .map_err(|_| Error::Disconnected)?;
        response.await.map_err(|_| Error::Disconnected)?
    }
}

async fn open_tcp(address: impl ToSocketAddrs) -> Result<TcpStream, Error> {
    let stream = timeout(CONNECT_TIMEOUT, TcpStream::connect(address))
        .await
        .map_err(|_| Error::Timeout)??;
    stream.set_nodelay(true)?;
    Ok(stream)
}
