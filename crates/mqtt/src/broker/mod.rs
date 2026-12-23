//! An MQTT 3.1.1 and 5.0 broker.
//!
//! The broker keeps sessions, subscriptions and retained messages in memory. Applications decide
//! who may connect, publish and subscribe through a [`Handler`], and receive the messages clients
//! publish through it.

mod connection;
mod session;
mod subscriptions;

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, Semaphore, watch};
use tokio::task::JoinSet;
use tokio::time::{Instant, MissedTickBehavior, interval, timeout_at};
use tokio_rustls::TlsAcceptor;
use tracing::{debug, warn};

use crate::Error;
use crate::packet::{ProtocolVersion, Publish, QoS, ReasonCode, RetainHandling, Subscription, Will};
use crate::tls::{CertificateDer, ServerConfig};
use crate::topic;
use session::{PendingWill, Session};
use subscriptions::{Subscriber, SubscriptionTree};

/// How often delayed wills are published, offline sessions expire and retained messages expire.
const SWEEP_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Clone, Debug)]
pub struct Config {
    pub max_connections: usize,
    /// How many connections one IP address may have open at once, which keeps a single host from
    /// using up `max_connections`.
    pub max_connections_per_ip: usize,
    /// The largest packet clients may send, announced to MQTT 5.0 clients.
    pub max_packet_size: usize,
    /// How long a new connection may take to finish its TLS handshake and send CONNECT together,
    /// and how long the handler may take to authenticate it.
    pub connect_timeout: Duration,
    /// How long writing to a client may stall, such as when it stops reading, before the broker
    /// closes the connection.
    pub write_timeout: Duration,
    /// Caps the keep alive of clients that ask for a longer one, or none. MQTT 5.0 clients are told
    /// to use this one instead; MQTT 3.1.1 clients are closed when they stay silent for 1.5 times it.
    pub max_keep_alive: Option<u16>,
    /// How many incoming QoS 2 messages a client may have unreleased at once.
    pub receive_maximum: u16,
    /// How many outgoing QoS 1 and 2 messages may wait for acknowledgement per client.
    pub max_inflight: u16,
    pub max_queued_messages: usize,
    /// How many topic filters one client may subscribe to, and the most filters one SUBSCRIBE or
    /// UNSUBSCRIBE may carry.
    pub max_subscriptions: usize,
    pub max_retained_messages: usize,
    /// Whether clients may publish retained messages or set retained wills. When off, CONNACK tells
    /// MQTT 5.0 clients so, a CONNECT with a retained will is refused, and a retained PUBLISH closes
    /// the connection, as MQTT 5.0 asks [MQTT-3.3.1-8].
    pub retain_available: bool,
    /// Caps how long sessions outlive their connection, including MQTT 3.1.1 persistent sessions.
    pub max_session_expiry: Duration,
    pub topic_alias_maximum: u16,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_connections: 10_000,
            max_connections_per_ip: 100,
            max_packet_size: 1024 * 1024,
            connect_timeout: Duration::from_secs(10),
            write_timeout: Duration::from_secs(30),
            max_keep_alive: None,
            receive_maximum: 100,
            max_inflight: 32,
            max_queued_messages: 1000,
            max_subscriptions: 100,
            max_retained_messages: 10_000,
            retain_available: true,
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
/// Sessions belong to a client id and a user name: a client resumes a session only with both.
/// Will messages are authorized with [`can_publish`](Handler::can_publish) when the client connects
/// and are not passed to [`published`](Handler::published).
pub trait Handler: Send + Sync + 'static {
    /// Accepts the connection, or refuses it with a reason such as
    /// [`ReasonCode::BadUserNameOrPassword`]. Bind the client id to the credentials, so one client
    /// cannot take over another's connection.
    fn authenticate(&self, request: &ConnectRequest<'_>) -> impl Future<Output = Result<(), ReasonCode>> + Send;

    fn can_publish(&self, _client: &ClientInfo, _topic: &str) -> bool {
        true
    }

    fn can_subscribe(&self, _client: &ClientInfo, _filter: &str) -> bool {
        true
    }

    /// Receives every authorized message before the broker routes it. An error reason drops the
    /// message and is reported to MQTT 5.0 clients that published with QoS 1 or 2.
    ///
    /// [`ReasonCode::ServerUnavailable`] instead means the message can't be handled right now, such
    /// as while a database is down. The broker then closes the connection without acknowledging the
    /// message, so a client that published with QoS 1 or 2 sends it again once it reconnects. An
    /// acknowledgement would make the client forget it, and MQTT 3.1.1 has no way to report an error.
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
    address_connections: Arc<Mutex<HashMap<IpAddr, usize>>>,
    shutdown: watch::Sender<bool>,
    last_connection_id: AtomicU64,
    started: Instant,
}

impl<H: Handler> Broker<H> {
    pub fn new(config: Config, handler: H) -> Self {
        Self {
            inner: Arc::new(Inner {
                connections: Arc::new(Semaphore::new(config.max_connections)),
                address_connections: Arc::default(),
                state: Mutex::new(State::new(config.clone())),
                config,
                handler,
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
        self.lock().publish(publish, None).map_err(Error::Rejected)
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

    /// Disconnects a client and ends its session, such as when its credentials were revoked. MQTT
    /// 5.0 clients learn the reason: administrative action. Returns whether the client had a
    /// session.
    pub fn disconnect(&self, client_id: &str) -> bool {
        self.lock().disconnect(client_id)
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
        let mut sweep = interval(SWEEP_INTERVAL);
        sweep.set_missed_tick_behavior(MissedTickBehavior::Delay);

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
                    let Some(address_slot) = AddressSlot::acquire(
                        &self.inner.address_connections,
                        address.ip(),
                        self.inner.config.max_connections_per_ip,
                    ) else {
                        warn!(%address, "refused an MQTT connection: the limit for its IP address is reached");
                        continue;
                    };
                    let Ok(permit) = Arc::clone(&self.inner.connections).try_acquire_owned() else {
                        warn!(%address, "refused an MQTT connection: the connection limit is reached");
                        continue;
                    };
                    let _ = stream.set_nodelay(true);
                    let handshake = handshake(stream);
                    let broker = self.clone();

                    connections.spawn(async move {
                        let _slots = (permit, address_slot);
                        let deadline = Instant::now() + broker.inner.config.connect_timeout;
                        match timeout_at(deadline, handshake).await {
                            Ok(Ok((stream, certificates))) => {
                                connection::run(broker, stream, address, certificates, deadline).await;
                            }
                            Ok(Err(error)) => debug!(%address, %error, "MQTT handshake failed"),
                            Err(_) => debug!(%address, "MQTT handshake timed out"),
                        }
                    });
                }
                Some(_) = connections.join_next() => {}
                _ = sweep.tick() => self.lock().sweep(),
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

/// One of the connections an IP address may have open, released on drop.
struct AddressSlot {
    connections: Arc<Mutex<HashMap<IpAddr, usize>>>,
    ip: IpAddr,
}

impl AddressSlot {
    fn acquire(connections: &Arc<Mutex<HashMap<IpAddr, usize>>>, ip: IpAddr, limit: usize) -> Option<Self> {
        let ip = ip.to_canonical();
        let mut counts = connections.lock().unwrap_or_else(PoisonError::into_inner);
        let count = counts.entry(ip).or_default();
        if *count >= limit {
            if *count == 0 {
                counts.remove(&ip);
            }
            return None;
        }
        *count += 1;
        Some(Self {
            connections: Arc::clone(connections),
            ip,
        })
    }
}

impl Drop for AddressSlot {
    fn drop(&mut self) {
        let mut counts = self.connections.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = counts.get_mut(&self.ip) {
            *count -= 1;
            if *count == 0 {
                counts.remove(&self.ip);
            }
        }
    }
}

/// The will of a connection that closed without a normal DISCONNECT.
struct LastWill {
    publish: Publish,
    delay: Duration,
}

impl From<Will> for LastWill {
    fn from(will: Will) -> Self {
        let delay = Duration::from_secs(will.properties.will_delay_interval.unwrap_or(0).into());
        let mut properties = will.properties;
        properties.will_delay_interval = None;

        Self {
            publish: Publish {
                dup: false,
                qos: will.qos,
                retain: will.retain,
                topic: will.topic,
                packet_id: 0,
                payload: will.payload,
                properties,
            },
            delay,
        }
    }
}

struct Retained {
    publish: Publish,
    stored_at: Instant,
    publisher: Option<String>,
}

impl Retained {
    fn has_expired(&self) -> bool {
        self.publish
            .properties
            .message_expiry_interval
            .is_some_and(|interval| self.stored_at.elapsed().as_secs() >= u64::from(interval))
    }
}

/// The session a connection received.
#[derive(Clone, Copy)]
struct Attached {
    session_present: bool,
    /// The id of the connection that started the session, which tells a resumed session from a new
    /// one under the same client id.
    incarnation: u64,
}

struct State {
    config: Config,
    sessions: HashMap<String, Session>,
    subscriptions: SubscriptionTree,
    retained: HashMap<String, Retained>,
    /// Connections the application disconnected, until they notice.
    disconnected: HashSet<u64>,
}

impl State {
    fn new(config: Config) -> Self {
        Self {
            config,
            sessions: HashMap::new(),
            subscriptions: SubscriptionTree::default(),
            retained: HashMap::new(),
            disconnected: HashSet::new(),
        }
    }

    fn disconnect(&mut self, client_id: &str) -> bool {
        let Some(session) = self.sessions.get_mut(client_id) else {
            return false;
        };
        if let Some(wake) = session.wake.take() {
            self.disconnected.insert(session.owner);
            wake.notify_one();
        }
        self.end_session(client_id);
        true
    }

    /// Why a connection lost its session: the application disconnected it, or another connection
    /// took the session over.
    fn lost(&mut self, connection_id: u64) -> ReasonCode {
        match self.disconnected.remove(&connection_id) {
            true => ReasonCode::AdministrativeAction,
            false => ReasonCode::SessionTakenOver,
        }
    }

    /// Gives the session of a client id to a new connection and returns whether a session was
    /// present. A connection that still owned it is woken up to find out it was taken over.
    ///
    /// The session survives only for a client that does not ask for a clean start, connects with
    /// the same user name, and whose session was meant to outlive its connection; a pending will
    /// is then dropped [MQTT-3.1.3-9]. Otherwise the session ends, which publishes that will.
    fn attach(
        &mut self,
        client: &ClientInfo,
        connection_id: u64,
        wake: Arc<Notify>,
        clean_start: bool,
        expiry: Duration,
    ) -> Attached {
        if let Some(session) = self.sessions.get_mut(&client.id) {
            if let Some(previous) = session.wake.take() {
                previous.notify_one();
            }
            let resumable = !clean_start && !session.expiry.is_zero() && session.username == client.username;
            if resumable {
                session.will = None;
            } else {
                self.end_session(&client.id);
            }
        }

        let session_present = self.sessions.contains_key(&client.id);
        let session = self.sessions.entry(client.id.clone()).or_insert_with(|| Session {
            incarnation: connection_id,
            ..Session::default()
        });
        session.wake = Some(wake);
        session.owner = connection_id;
        session.username.clone_from(&client.username);
        session.expiry = expiry;
        session.expires_at = None;
        session.outbox.resume();

        Attached {
            session_present,
            incarnation: session.incarnation,
        }
    }

    /// Marks the client offline after its connection closed, and publishes its will now, after its
    /// delay, or not at all if a new connection resumed the session first [MQTT-3.1.2-8].
    fn detach(&mut self, client_id: &str, connection_id: u64, incarnation: u64, will: Option<LastWill>) {
        let now = Instant::now();
        self.disconnected.remove(&connection_id);
        let Some(session) = self.sessions.get_mut(client_id) else {
            if let Some(will) = will {
                self.publish_will(will.publish, client_id);
            }
            return;
        };

        if session.owner != connection_id {
            let resumed = session.incarnation == incarnation;
            if let Some(will) = will.filter(|will| will.delay.is_zero() || !resumed) {
                self.publish_will(will.publish, client_id);
            }
            return;
        }

        session.wake = None;
        let expiry = session.expiry;
        match will {
            Some(will) if !will.delay.min(expiry).is_zero() => {
                session.will = Some(PendingWill {
                    publish: will.publish,
                    due: now + will.delay.min(expiry),
                });
            }
            Some(will) => self.publish_will(will.publish, client_id),
            None => {}
        }

        match expiry.is_zero() {
            true => self.end_session(client_id),
            false => {
                if let Some(session) = self.sessions.get_mut(client_id) {
                    session.expires_at = Some(now + expiry);
                }
            }
        }
    }

    fn owned_session(&mut self, client_id: &str, connection_id: u64) -> Option<&mut Session> {
        self.sessions
            .get_mut(client_id)
            .filter(|session| session.owner == connection_id)
    }

    /// Publishes the wills whose delay passed, ends offline sessions that expired and drops
    /// expired retained messages.
    fn sweep(&mut self) {
        let now = Instant::now();
        let due_wills: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, session)| session.will.as_ref().is_some_and(|will| will.due <= now))
            .map(|(client_id, _)| client_id.clone())
            .collect();
        for client_id in due_wills {
            if let Some(will) = self
                .sessions
                .get_mut(&client_id)
                .and_then(|session| session.will.take())
            {
                self.publish_will(will.publish, &client_id);
            }
        }

        let expired: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, session)| session.wake.is_none() && session.expires_at.is_some_and(|at| at <= now))
            .map(|(client_id, _)| client_id.clone())
            .collect();
        for client_id in expired {
            self.end_session(&client_id);
        }

        self.retained.retain(|_, retained| !retained.has_expired());
    }

    /// Removes a session with its subscriptions and publishes the will it still held.
    fn end_session(&mut self, client_id: &str) {
        let Some(session) = self.sessions.remove(client_id) else {
            return;
        };
        for filter in session.subscriptions.keys() {
            self.subscriptions.remove(filter, client_id);
        }
        if let Some(will) = session.will {
            self.publish_will(will.publish, client_id);
        }
    }

    fn publish_will(&mut self, publish: Publish, client_id: &str) {
        if let Err(reason) = self.publish(publish, Some(client_id)) {
            warn!(client = client_id, ?reason, "dropped a will message");
        }
    }

    /// Adds or replaces a subscription and queues the retained messages it asks for. Returns the
    /// SUBACK reason for it.
    fn subscribe(&mut self, client_id: &str, subscription: &Subscription, identifier: Option<u32>) -> ReasonCode {
        let Some(session) = self.sessions.get_mut(client_id) else {
            return ReasonCode::UnspecifiedError;
        };
        let new = !session.subscriptions.contains_key(&subscription.filter);
        if new && session.subscriptions.len() >= self.config.max_subscriptions {
            return ReasonCode::QuotaExceeded;
        }

        let subscriber = Subscriber {
            options: subscription.options,
            identifier,
        };
        session.subscriptions.insert(subscription.filter.clone(), subscriber);
        self.subscriptions.insert(&subscription.filter, client_id, subscriber);

        let send_retained = match subscription.options.retain_handling {
            RetainHandling::OnSubscribe => true,
            RetainHandling::OnNewSubscription => new,
            RetainHandling::Never => false,
        };
        let retained = self.retained.values().filter(|retained| {
            send_retained
                && topic::matches(&subscription.filter, &retained.publish.topic)
                && !(subscription.options.no_local && retained.publisher.as_deref() == Some(client_id))
        });
        for retained in retained {
            let message = deliverable(&retained.publish, subscription.options.qos, identifier);
            session.enqueue(message, retained.stored_at, self.config.max_queued_messages);
        }

        ReasonCode::granted(subscription.options.qos)
    }

    fn unsubscribe(&mut self, client_id: &str, filter: &str) -> bool {
        if let Some(session) = self.sessions.get_mut(client_id) {
            session.subscriptions.remove(filter);
        }
        self.subscriptions.remove(filter, client_id)
    }

    /// Retains the message if asked to and routes it to the subscribers.
    fn publish(&mut self, publish: Publish, from: Option<&str>) -> Result<(), ReasonCode> {
        if publish.retain {
            self.retain(&publish, from)?;
        }
        self.route(&publish, from);
        Ok(())
    }

    fn retain(&mut self, publish: &Publish, from: Option<&str>) -> Result<(), ReasonCode> {
        if publish.payload.is_empty() {
            self.retained.remove(&publish.topic);
            return Ok(());
        }
        if self.retained.len() >= self.config.max_retained_messages && !self.retained.contains_key(&publish.topic) {
            self.retained.retain(|_, retained| !retained.has_expired());
            if self.retained.len() >= self.config.max_retained_messages {
                warn!(topic = %publish.topic, "refused a retained message: the retained message limit is reached");
                return Err(ReasonCode::QuotaExceeded);
            }
        }

        let retained = Retained {
            publish: deliverable(publish, publish.qos, None),
            stored_at: Instant::now(),
            publisher: from.map(str::to_owned),
        };
        self.retained.insert(publish.topic.clone(), retained);
        Ok(())
    }

    fn route(&mut self, publish: &Publish, from: Option<&str>) {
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
            if !session.enqueue(delivery.message(publish), now, self.config.max_queued_messages) {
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
