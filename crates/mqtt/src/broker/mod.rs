//! An MQTT 3.1.1 and 5.0 broker.
//!
//! The broker keeps sessions, subscriptions and retained messages in memory. Applications decide
//! who may connect, publish and subscribe through a [`Handler`], and receive the messages clients
//! publish through it.

mod connection;
mod session;
mod subscriptions;

use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, Semaphore, watch};
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout};
use tokio_rustls::TlsAcceptor;
use tracing::{debug, warn};

use crate::Error;
use crate::packet::{ProtocolVersion, Publish, QoS, ReasonCode, RetainHandling, Subscription};
use crate::tls::{CertificateDer, ServerConfig};
use crate::topic;
use session::Session;
use subscriptions::{Subscriber, SubscriptionTree};

#[derive(Clone, Debug)]
pub struct Config {
    pub max_connections: usize,
    /// The largest packet clients may send, announced to MQTT 5.0 clients.
    pub max_packet_size: usize,
    /// How long a new connection may take to finish its TLS handshake and send CONNECT.
    pub connect_timeout: Duration,
    /// Tells MQTT 5.0 clients that ask for a longer (or no) keep alive to use this one instead.
    pub max_keep_alive: Option<u16>,
    /// How many incoming QoS 2 messages a client may have unreleased at once.
    pub receive_maximum: u16,
    /// How many outgoing QoS 1 and 2 messages may wait for acknowledgement per client.
    pub max_inflight: u16,
    pub max_queued_messages: usize,
    pub max_retained_messages: usize,
    /// Caps how long sessions outlive their connection, including MQTT 3.1.1 persistent sessions.
    pub max_session_expiry: Duration,
    pub topic_alias_maximum: u16,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_connections: 10_000,
            max_packet_size: 1024 * 1024,
            connect_timeout: Duration::from_secs(10),
            max_keep_alive: None,
            receive_maximum: 100,
            max_inflight: 32,
            max_queued_messages: 1000,
            max_retained_messages: 10_000,
            max_session_expiry: Duration::from_secs(2 * 60 * 60),
            topic_alias_maximum: 16,
        }
    }
}

/// What a client sent to connect.
#[derive(Debug)]
pub struct ConnectRequest<'a> {
    pub client_id: &'a str,
    pub username: Option<&'a str>,
    pub password: Option<&'a [u8]>,
    pub protocol: ProtocolVersion,
    pub address: SocketAddr,
    /// The certificate chain a TLS client presented, leaf first; empty without mutual TLS.
    pub peer_certificates: &'a [CertificateDer<'static>],
}

/// A connected client, as the [`Handler`] sees it.
#[derive(Clone, Debug)]
pub struct ClientInfo {
    pub id: String,
    pub username: Option<String>,
    pub protocol: ProtocolVersion,
    pub address: SocketAddr,
}

/// The application's side of the broker.
///
/// Will messages are authorized with [`can_publish`](Handler::can_publish) when the client connects
/// and are not passed to [`published`](Handler::published).
pub trait Handler: Send + Sync + 'static {
    /// Accepts the connection, or refuses it with a reason such as
    /// [`ReasonCode::BadUserNameOrPassword`].
    fn authenticate(&self, request: &ConnectRequest<'_>) -> impl Future<Output = Result<(), ReasonCode>> + Send;

    fn can_publish(&self, _client: &ClientInfo, _topic: &str) -> bool {
        true
    }

    fn can_subscribe(&self, _client: &ClientInfo, _filter: &str) -> bool {
        true
    }

    /// Receives every authorized message before the broker routes it. An error reason drops the
    /// message and is reported to MQTT 5.0 clients that published with QoS 1 or 2.
    fn published(
        &self,
        _client: &ClientInfo,
        _publish: &Publish,
    ) -> impl Future<Output = Result<(), ReasonCode>> + Send {
        async { Ok(()) }
    }

    /// Messages to deliver to the client right after it subscribed to `filter`, such as state an
    /// application keeps elsewhere.
    fn subscribed(&self, _client: &ClientInfo, _filter: &str) -> impl Future<Output = Vec<Publish>> + Send {
        async { Vec::new() }
    }

    fn connected(&self, _client: &ClientInfo) -> impl Future<Output = ()> + Send {
        async {}
    }

    fn disconnected(&self, _client: &ClientInfo) -> impl Future<Output = ()> + Send {
        async {}
    }
}

/// A [`Handler`] that lets every client connect, publish and subscribe.
pub struct AllowAll;

impl Handler for AllowAll {
    async fn authenticate(&self, _request: &ConnectRequest<'_>) -> Result<(), ReasonCode> {
        Ok(())
    }
}

/// A handle to a broker. Clones share the same sessions and listeners.
pub struct Broker<H> {
    inner: Arc<Inner<H>>,
}

impl<H> Clone for Broker<H> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

struct Inner<H> {
    config: Config,
    handler: H,
    state: Mutex<State>,
    connections: Arc<Semaphore>,
    shutdown: watch::Sender<bool>,
    last_connection_id: AtomicU64,
    started: Instant,
}

impl<H: Handler> Broker<H> {
    pub fn new(config: Config, handler: H) -> Self {
        Self {
            inner: Arc::new(Inner {
                connections: Arc::new(Semaphore::new(config.max_connections)),
                config,
                handler,
                state: Mutex::new(State::default()),
                shutdown: watch::Sender::new(false),
                last_connection_id: AtomicU64::new(0),
                started: Instant::now(),
            }),
        }
    }

    pub fn config(&self) -> &Config {
        &self.inner.config
    }

    pub fn handler(&self) -> &H {
        &self.inner.handler
    }

    /// Accepts plain TCP connections until [`shutdown`](Self::shutdown), then waits for them to close.
    pub async fn serve(&self, listener: TcpListener) {
        self.accept(listener, |stream| async move { Ok((stream, Vec::new())) })
            .await;
    }

    /// Accepts TLS connections until [`shutdown`](Self::shutdown), then waits for them to close.
    pub async fn serve_tls(&self, listener: TcpListener, config: Arc<ServerConfig>) {
        let acceptor = TlsAcceptor::from(config);
        self.accept(listener, move |stream| {
            let handshake = acceptor.accept(stream);
            async move {
                let stream = handshake.await?;
                let certificates = stream.get_ref().1.peer_certificates().unwrap_or_default().to_vec();
                Ok((stream, certificates))
            }
        })
        .await;
    }

    /// Publishes a message as the application, such as a command for a device.
    pub fn publish(&self, publish: Publish) -> Result<(), Error> {
        if !topic::is_valid_name(&publish.topic) {
            return Err(Error::InvalidTopic(publish.topic));
        }
        self.lock().publish(publish, None, &self.inner.config);
        Ok(())
    }

    /// The ids of the clients that are connected right now.
    pub fn connected_clients(&self) -> Vec<String> {
        self.lock()
            .sessions
            .iter()
            .filter(|(_, session)| session.wake.is_some())
            .map(|(client_id, _)| client_id.clone())
            .collect()
    }

    /// Stops accepting connections and disconnects every client.
    pub fn shutdown(&self) {
        self.inner.shutdown.send_replace(true);
    }

    async fn accept<S, F, Fut>(&self, listener: TcpListener, handshake: F)
    where
        F: Fn(TcpStream) -> Fut,
        Fut: Future<Output = io::Result<(S, Vec<CertificateDer<'static>>)>> + Send + 'static,
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let mut connections = JoinSet::new();
        let mut shutdown = self.inner.shutdown.subscribe();

        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    let (stream, address) = match accepted {
                        Ok(accepted) => accepted,
                        Err(error) => {
                            warn!(%error, "failed to accept an MQTT connection");
                            tokio::time::sleep(Duration::from_millis(100)).await;
                            continue;
                        }
                    };
                    let Ok(permit) = Arc::clone(&self.inner.connections).try_acquire_owned() else {
                        warn!(%address, "refused an MQTT connection: the connection limit is reached");
                        continue;
                    };
                    let _ = stream.set_nodelay(true);
                    let handshake = handshake(stream);
                    let broker = self.clone();

                    connections.spawn(async move {
                        let _permit = permit;
                        match timeout(broker.inner.config.connect_timeout, handshake).await {
                            Ok(Ok((stream, certificates))) => connection::run(broker, stream, address, certificates).await,
                            Ok(Err(error)) => debug!(%address, %error, "MQTT handshake failed"),
                            Err(_) => debug!(%address, "MQTT handshake timed out"),
                        }
                    });
                }
                Some(_) = connections.join_next() => {}
                () = stopped(&mut shutdown) => break,
            }
        }

        while connections.join_next().await.is_some() {}
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn next_connection_id(&self) -> u64 {
        self.inner.last_connection_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn assign_client_id(&self, connection_id: u64) -> String {
        format!("auto-{:x}-{connection_id}", self.inner.started.elapsed().as_nanos())
    }
}

struct Retained {
    publish: Publish,
    stored_at: Instant,
}

#[derive(Default)]
struct State {
    sessions: HashMap<String, Session>,
    subscriptions: SubscriptionTree,
    retained: HashMap<String, Retained>,
}

impl State {
    /// Gives the session of `client_id` to a new connection, returning whether a session was
    /// present. A connection that still owned it is woken up to find out it was taken over.
    fn attach(
        &mut self,
        client_id: &str,
        connection_id: u64,
        wake: Arc<Notify>,
        clean_start: bool,
        expiry: Duration,
    ) -> bool {
        if let Some(previous) = self.sessions.get_mut(client_id).and_then(|session| session.wake.take()) {
            previous.notify_one();
        }
        if clean_start {
            self.end_session(client_id);
        }

        let session_present = self.sessions.contains_key(client_id);
        let session = self.sessions.entry(client_id.to_owned()).or_default();
        session.wake = Some(wake);
        session.owner = connection_id;
        session.expiry = expiry;
        session_present
    }

    /// Marks the client offline, returning how long its session lives on. `None` means another
    /// connection took the session over.
    fn detach(&mut self, client_id: &str, connection_id: u64) -> Option<Duration> {
        let session = self.owned_session(client_id, connection_id)?;
        session.wake = None;
        let expiry = session.expiry;
        if expiry.is_zero() {
            self.end_session(client_id);
        }
        Some(expiry)
    }

    fn owned_session(&mut self, client_id: &str, connection_id: u64) -> Option<&mut Session> {
        self.sessions
            .get_mut(client_id)
            .filter(|session| session.owner == connection_id)
    }

    fn expire_session(&mut self, client_id: &str, connection_id: u64) {
        if self
            .sessions
            .get(client_id)
            .is_some_and(|session| session.owner == connection_id && session.wake.is_none())
        {
            self.end_session(client_id);
        }
    }

    fn end_session(&mut self, client_id: &str) {
        if let Some(session) = self.sessions.remove(client_id) {
            for filter in session.subscriptions.keys() {
                self.subscriptions.remove(filter, client_id);
            }
        }
    }

    fn subscribe(&mut self, client_id: &str, subscription: &Subscription, identifier: Option<u32>, queue_limit: usize) {
        let subscriber = Subscriber {
            options: subscription.options,
            identifier,
        };
        let existed = self.subscriptions.insert(&subscription.filter, client_id, subscriber);
        let Some(session) = self.sessions.get_mut(client_id) else {
            return;
        };
        session.subscriptions.insert(subscription.filter.clone(), subscriber);

        let send_retained = match subscription.options.retain_handling {
            RetainHandling::OnSubscribe => true,
            RetainHandling::OnNewSubscription => !existed,
            RetainHandling::Never => false,
        };
        if !send_retained {
            return;
        }
        for retained in self
            .retained
            .values()
            .filter(|retained| topic::matches(&subscription.filter, &retained.publish.topic))
        {
            let message = deliverable(&retained.publish, subscription.options.qos, identifier);
            session.enqueue(message, retained.stored_at, queue_limit);
        }
    }

    fn unsubscribe(&mut self, client_id: &str, filter: &str) -> bool {
        if let Some(session) = self.sessions.get_mut(client_id) {
            session.subscriptions.remove(filter);
        }
        self.subscriptions.remove(filter, client_id)
    }

    fn publish(&mut self, publish: Publish, from: Option<&str>, config: &Config) {
        if publish.retain {
            self.retain(&publish, config);
        }
        self.route(&publish, from, config);
    }

    fn retain(&mut self, publish: &Publish, config: &Config) {
        if publish.payload.is_empty() {
            self.retained.remove(&publish.topic);
            return;
        }
        if self.retained.len() >= config.max_retained_messages && !self.retained.contains_key(&publish.topic) {
            warn!(topic = %publish.topic, "dropped a retained message: the retained message limit is reached");
            return;
        }

        let retained = Retained {
            publish: deliverable(publish, publish.qos, None),
            stored_at: Instant::now(),
        };
        self.retained.insert(publish.topic.clone(), retained);
    }

    fn route(&mut self, publish: &Publish, from: Option<&str>, config: &Config) {
        let mut deliveries: HashMap<&str, Delivery> = HashMap::new();
        for (client_id, subscriber) in self.subscriptions.matches(&publish.topic) {
            if subscriber.options.no_local && from == Some(client_id) {
                continue;
            }
            deliveries.entry(client_id).or_default().add(subscriber);
        }

        let now = Instant::now();
        for (client_id, delivery) in deliveries {
            let Some(session) = self.sessions.get_mut(client_id) else {
                continue;
            };
            if !session.enqueue(delivery.message(publish), now, config.max_queued_messages) {
                warn!(client = client_id, topic = %publish.topic, "dropped a message: the client's queue is full");
            }
        }
    }
}

/// How one client receives a message that matches one or more of its subscriptions: once, at the
/// highest QoS granted, with every matching subscription identifier [MQTT-3.3.4-2].
#[derive(Default)]
struct Delivery {
    qos: QoS,
    retain_as_published: bool,
    identifiers: Vec<u32>,
}

impl Delivery {
    fn add(&mut self, subscriber: &Subscriber) {
        self.qos = self.qos.max(subscriber.options.qos);
        self.retain_as_published |= subscriber.options.retain_as_published;
        self.identifiers.extend(subscriber.identifier);
    }

    fn message(self, publish: &Publish) -> Publish {
        let mut message = deliverable(publish, self.qos, None);
        message.retain = publish.retain && self.retain_as_published;
        message.properties.subscription_identifiers = self.identifiers;
        message
    }
}

/// Resolves once the broker starts shutting down.
async fn stopped(shutdown: &mut watch::Receiver<bool>) {
    let _ = shutdown.wait_for(|stopping| *stopping).await;
}

/// A copy of `publish` ready to be queued for a subscriber granted `qos`.
fn deliverable(publish: &Publish, qos: QoS, identifier: Option<u32>) -> Publish {
    let mut message = publish.clone();
    message.dup = false;
    message.qos = publish.qos.min(qos);
    message.packet_id = 0;
    message.properties.topic_alias = None;
    message.properties.subscription_identifiers = identifier.into_iter().collect();
    message
}

#[cfg(test)]
mod tests;
