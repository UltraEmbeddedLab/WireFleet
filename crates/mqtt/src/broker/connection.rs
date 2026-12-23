use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::BytesMut;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Notify;
use tokio::time::{Instant, sleep_until, timeout, timeout_at};
use tracing::{debug, info};

use super::session::{Limits, Session};
use super::{Broker, ClientInfo, ConnectRequest, Handler, LastWill, State, deliverable, stopped};
use crate::Error;
use crate::packet::{
    Ack, ConnAck, Connect, DecodeError, Disconnect, Packet, Properties, ProtocolVersion, Publish, QoS, ReasonCode,
    SubAck, Subscribe, Subscription, UnsubAck, Unsubscribe, Will,
};
use crate::tls::CertificateDer;
use crate::topic::{self, TopicAliases};
use crate::transport::PacketStream;

/// How long the broker spends telling a client why it closes the connection.
const GOODBYE_TIMEOUT: Duration = Duration::from_secs(1);

/// The largest packet a client may send before it authenticated, enough for any realistic CONNECT.
const MAX_CONNECT_SIZE: usize = 64 * 1024;

/// Why a connection ends, which decides what MQTT 5.0 clients are told and whether the will is
/// published.
enum Exit {
    /// The client sent DISCONNECT with reason 0x00, which discards its will.
    Normal,
    /// The client sent DISCONNECT with another reason, such as "Disconnect with Will Message".
    WithWill,
    /// The network connection broke, or the client closed it without DISCONNECT.
    Lost,
    /// The broker closes the connection for this reason.
    Closed(ReasonCode),
}

/// How an incoming QoS 2 message relates to the ones waiting for PUBREL.
enum Arrival {
    New,
    Duplicate,
    OverReceiveMaximum,
}

pub(super) async fn run<H, S>(
    broker: Broker<H>,
    stream: S,
    address: SocketAddr,
    certificates: Vec<CertificateDer<'static>>,
    connect_deadline: Instant,
) where
    H: Handler,
    S: AsyncRead + AsyncWrite + Unpin,
{
    let config = &broker.inner.config;
    let mut stream = PacketStream::new(
        stream,
        ProtocolVersion::V311,
        config.max_packet_size.min(MAX_CONNECT_SIZE),
    );

    let connect = match timeout_at(connect_deadline, stream.read()).await {
        Ok(Ok(Some(Packet::Connect(connect)))) => *connect,
        Ok(Err(Error::Decode(DecodeError::UnsupportedProtocolVersion(level)))) => {
            debug!(%address, level, "refused an unsupported MQTT protocol level");
            refuse(&mut stream, ReasonCode::UnsupportedProtocolVersion).await;
            return;
        }
        Ok(Err(error)) => {
            debug!(%address, %error, "closed an MQTT connection with an invalid CONNECT");
            return;
        }
        Ok(Ok(Some(_))) => {
            debug!(%address, "closed an MQTT connection that did not start with CONNECT");
            return;
        }
        Ok(Ok(None)) | Err(_) => return,
    };

    stream.max_incoming_size = config.max_packet_size;

    let Some((mut connection, connack)) = Connection::open(broker, stream, connect, address, &certificates).await
    else {
        return;
    };
    let exit = connection.serve(connack).await;
    connection.close(exit).await;
}

async fn refuse<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut PacketStream<S>, reason: ReasonCode) {
    let goodbye = async {
        let _ = stream.write(&Packet::ConnAck(ConnAck::new(reason, false))).await;
        stream.shutdown().await;
    };
    let _ = timeout(GOODBYE_TIMEOUT, goodbye).await;
}

struct Connection<H, S> {
    broker: Broker<H>,
    stream: PacketStream<S>,
    client: ClientInfo,
    id: u64,
    /// The id of the connection that started the session this one received.
    incarnation: u64,
    wake: Arc<Notify>,
    /// One and a half times the keep alive: the longest a client may stay silent [MQTT-3.1.2-24].
    idle_timeout: Option<Duration>,
    will: Option<Will>,
    limits: Limits,
    requested_session_expiry: u32,
    topic_aliases: TopicAliases,
}

impl<H, S> Connection<H, S>
where
    H: Handler,
    S: AsyncRead + AsyncWrite + Unpin,
{
    /// Authenticates the client and gives it its session, returning the CONNACK to send.
    async fn open(
        broker: Broker<H>,
        mut stream: PacketStream<S>,
        connect: Connect,
        address: SocketAddr,
        certificates: &[CertificateDer<'static>],
    ) -> Option<(Self, ConnAck)> {
        stream.version = connect.protocol;
        let id = broker.next_connection_id();

        let assigned_id = connect.client_id.is_empty();
        if assigned_id && connect.protocol == ProtocolVersion::V311 && !connect.clean_start {
            refuse(&mut stream, ReasonCode::ClientIdentifierNotValid).await;
            return None;
        }
        if connect.properties.authentication_method.is_some() {
            refuse(&mut stream, ReasonCode::BadAuthenticationMethod).await;
            return None;
        }
        let client = ClientInfo {
            id: if assigned_id {
                broker.assign_client_id(id)
            } else {
                connect.client_id.clone()
            },
            username: connect.username.clone(),
            protocol: connect.protocol,
            address,
        };

        if let Err(reason) = authorize(&broker, &connect, &client, certificates).await {
            info!(client = %client.id, %address, ?reason, "refused an MQTT connection");
            refuse(&mut stream, reason).await;
            return None;
        }

        let config = &broker.inner.config;
        let requested_session_expiry = match connect.protocol {
            ProtocolVersion::V311 if connect.clean_start => 0,
            ProtocolVersion::V311 => u32::MAX,
            ProtocolVersion::V5 => connect.properties.session_expiry_interval.unwrap_or(0),
        };
        let session_expiry = Duration::from_secs(requested_session_expiry.into()).min(config.max_session_expiry);
        let (idle_timeout, server_keep_alive) = keep_alive(&connect, config.max_keep_alive);
        let limits = Limits {
            version: connect.protocol,
            receive_maximum: usize::from(
                connect
                    .properties
                    .receive_maximum
                    .unwrap_or(u16::MAX)
                    .min(config.max_inflight),
            ),
            maximum_packet_size: connect
                .properties
                .maximum_packet_size
                .map_or(usize::MAX, |size| size as usize),
        };

        let wake = Arc::new(Notify::new());
        let attached = broker
            .lock()
            .attach(&client, id, Arc::clone(&wake), connect.clean_start, session_expiry);

        let mut connack = ConnAck::new(ReasonCode::Success, attached.session_present);
        if connect.protocol == ProtocolVersion::V5 {
            let properties = &mut connack.properties;
            properties.assigned_client_identifier = assigned_id.then(|| client.id.clone());
            properties.server_keep_alive = server_keep_alive;
            if session_expiry.as_secs() < u64::from(requested_session_expiry) {
                properties.session_expiry_interval = Some(session_expiry.as_secs() as u32);
            }
            properties.receive_maximum = Some(config.receive_maximum);
            properties.maximum_packet_size = u32::try_from(config.max_packet_size).ok();
            properties.topic_alias_maximum = Some(config.topic_alias_maximum);
            properties.retain_available = Some(config.retain_available);
            properties.wildcard_subscription_available = Some(true);
            properties.subscription_identifiers_available = Some(true);
            properties.shared_subscription_available = Some(false);
        }

        let connection = Self {
            broker,
            stream,
            client,
            id,
            incarnation: attached.incarnation,
            wake,
            idle_timeout,
            will: connect.will,
            limits,
            requested_session_expiry,
            topic_aliases: TopicAliases::default(),
        };
        Some((connection, connack))
    }

    async fn serve(&mut self, connack: ConnAck) -> Exit {
        if let Err(exit) = self.start(connack).await {
            return exit;
        }

        let mut shutdown = self.broker.inner.shutdown.subscribe();
        let mut last_packet = Instant::now();
        loop {
            let idle_deadline = last_packet + self.idle_timeout.unwrap_or_default();
            let result = tokio::select! {
                read = self.stream.read() => match read {
                    Ok(Some(packet)) => {
                        last_packet = Instant::now();
                        self.handle(packet).await
                    }
                    Ok(None) => Err(Exit::Lost),
                    Err(Error::Decode(error)) => {
                        debug!(client = %self.client.id, %error, "received an invalid MQTT packet");
                        Err(Exit::Closed(error.reason_code()))
                    }
                    Err(_) => Err(Exit::Lost),
                },
                () = self.wake.notified() => self.flush().await,
                () = sleep_until(idle_deadline), if self.idle_timeout.is_some() => {
                    Err(Exit::Closed(ReasonCode::KeepAliveTimeout))
                }
                () = stopped(&mut shutdown) => Err(Exit::Closed(ReasonCode::ServerShuttingDown)),
            };
            if let Err(exit) = result {
                return exit;
            }
        }
    }

    async fn start(&mut self, connack: ConnAck) -> Result<(), Exit> {
        self.broker.inner.handler.connected(&self.client).await;

        self.send(&Packet::ConnAck(connack)).await?;
        debug!(client = %self.client.id, address = %self.client.address, "MQTT client connected");

        self.flush().await
    }

    async fn handle(&mut self, packet: Packet) -> Result<(), Exit> {
        match packet {
            Packet::Publish(publish) => self.on_publish(publish).await,
            Packet::PubAck(ack) => {
                self.with_session(|session| session.outbox.acknowledge(ack.packet_id))?;
                self.flush().await
            }
            Packet::PubRec(ack) => self.on_pubrec(ack).await,
            Packet::PubRel(ack) => self.on_pubrel(ack).await,
            Packet::PubComp(ack) => {
                self.with_session(|session| session.outbox.complete(ack.packet_id))?;
                self.flush().await
            }
            Packet::Subscribe(subscribe) => self.on_subscribe(subscribe).await,
            Packet::Unsubscribe(unsubscribe) => self.on_unsubscribe(unsubscribe).await,
            Packet::PingReq => self.send(&Packet::PingResp).await,
            Packet::Disconnect(disconnect) => Err(self.on_disconnect(&disconnect)),
            _ => Err(Exit::Closed(ReasonCode::ProtocolError)),
        }
    }

    async fn on_publish(&mut self, mut publish: Publish) -> Result<(), Exit> {
        if !publish.properties.subscription_identifiers.is_empty() {
            return Err(Exit::Closed(ReasonCode::ProtocolError));
        }
        let alias_maximum = self.broker.inner.config.topic_alias_maximum;
        self.topic_aliases
            .resolve(&mut publish, alias_maximum)
            .map_err(Exit::Closed)?;
        let (qos, packet_id) = (publish.qos, publish.packet_id);
        if publish.retain && !self.broker.inner.config.retain_available {
            return Err(Exit::Closed(ReasonCode::RetainNotSupported));
        }

        if qos == QoS::ExactlyOnce {
            match self.arrive(packet_id)? {
                Arrival::New => {}
                Arrival::Duplicate => return self.send(&Packet::PubRec(Ack::new(packet_id))).await,
                Arrival::OverReceiveMaximum => return Err(Exit::Closed(ReasonCode::ReceiveMaximumExceeded)),
            }
        }

        let reason = accept(&self.broker, &self.client, publish).await;
        if reason == ReasonCode::ServerUnavailable && qos != QoS::AtMostOnce {
            self.with_session(|session| session.awaiting_release.remove(&packet_id))?;
            return Err(Exit::Closed(ReasonCode::ServerBusy));
        }
        match qos {
            QoS::AtMostOnce => Ok(()),
            QoS::AtLeastOnce => self.send(&Packet::PubAck(Ack::with_reason(packet_id, reason))).await,
            QoS::ExactlyOnce => {
                if reason.is_error() {
                    self.with_session(|session| session.awaiting_release.remove(&packet_id))?;
                }
                self.send(&Packet::PubRec(Ack::with_reason(packet_id, reason))).await
            }
        }
    }

    /// Records an incoming QoS 2 message before it is handled, so a retransmission that reaches a
    /// connection resuming the session is not delivered twice.
    fn arrive(&self, packet_id: u16) -> Result<Arrival, Exit> {
        let receive_maximum = usize::from(self.broker.inner.config.receive_maximum);
        self.with_session(|session| {
            if session.awaiting_release.contains(&packet_id) {
                Arrival::Duplicate
            } else if session.awaiting_release.len() >= receive_maximum {
                Arrival::OverReceiveMaximum
            } else {
                session.awaiting_release.insert(packet_id);
                Arrival::New
            }
        })
    }

    async fn on_pubrec(&mut self, ack: Ack) -> Result<(), Exit> {
        if ack.reason.is_error() {
            self.with_session(|session| session.outbox.abandon(ack.packet_id))?;
            return self.flush().await;
        }

        let found = self.with_session(|session| session.outbox.release(ack.packet_id))?;
        let pubrel = Ack::with_reason(ack.packet_id, ReasonCode::found(found));
        self.send(&Packet::PubRel(pubrel)).await
    }

    async fn on_pubrel(&mut self, ack: Ack) -> Result<(), Exit> {
        let found = self.with_session(|session| session.awaiting_release.remove(&ack.packet_id))?;
        let pubcomp = Ack::with_reason(ack.packet_id, ReasonCode::found(found));
        self.send(&Packet::PubComp(pubcomp)).await
    }

    async fn on_subscribe(&mut self, subscribe: Subscribe) -> Result<(), Exit> {
        self.check_filter_count(subscribe.subscriptions.len())?;
        let identifier = subscribe.properties.subscription_identifiers.first().copied();
        let distinct = distinct_subscriptions(&subscribe.subscriptions);
        let refusals: Vec<Option<ReasonCode>> = distinct
            .iter()
            .map(|subscription| self.refusal(&subscription.filter))
            .collect();
        let granted: Vec<ReasonCode> = self.with_state(|state| {
            distinct
                .iter()
                .zip(&refusals)
                .map(|(subscription, refusal)| {
                    refusal.unwrap_or_else(|| state.subscribe(&self.client.id, subscription, identifier))
                })
                .collect()
        })?;
        let outcomes: HashMap<&str, ReasonCode> = distinct
            .iter()
            .map(|subscription| subscription.filter.as_str())
            .zip(granted)
            .collect();
        let reasons = subscribe
            .subscriptions
            .iter()
            .map(|subscription| outcomes[subscription.filter.as_str()])
            .collect();
        let suback = SubAck {
            packet_id: subscribe.packet_id,
            reasons,
            properties: Properties::default(),
        };
        self.send(&Packet::SubAck(suback)).await?;

        let queue_limit = self.broker.inner.config.max_queued_messages;
        for subscription in distinct
            .iter()
            .filter(|subscription| !outcomes[subscription.filter.as_str()].is_error())
        {
            let messages = self
                .broker
                .inner
                .handler
                .subscribed(&self.client, &subscription.filter)
                .await;
            let now = Instant::now();
            self.with_session(|session| {
                for message in &messages {
                    let message = deliverable(message, subscription.options.qos, identifier);
                    session.enqueue(message, now, queue_limit);
                }
            })?;
        }
        self.flush().await
    }

    /// Closes the connection of a client that packs more filters into one packet than it may
    /// subscribe to in total.
    fn check_filter_count(&self, count: usize) -> Result<(), Exit> {
        match count > self.broker.inner.config.max_subscriptions {
            true => Err(Exit::Closed(ReasonCode::QuotaExceeded)),
            false => Ok(()),
        }
    }

    fn refusal(&self, filter: &str) -> Option<ReasonCode> {
        if filter.starts_with(topic::SHARED_SUBSCRIPTION_PREFIX) {
            return Some(ReasonCode::SharedSubscriptionsNotSupported);
        }
        if !topic::is_valid_filter(filter) {
            return Some(ReasonCode::TopicFilterInvalid);
        }
        if !self.broker.inner.handler.can_subscribe(&self.client, filter) {
            return Some(ReasonCode::NotAuthorized);
        }
        None
    }

    async fn on_unsubscribe(&mut self, unsubscribe: Unsubscribe) -> Result<(), Exit> {
        self.check_filter_count(unsubscribe.filters.len())?;
        let reasons = self.with_state(|state| {
            unsubscribe
                .filters
                .iter()
                .map(|filter| match state.unsubscribe(&self.client.id, filter) {
                    true => ReasonCode::Success,
                    false => ReasonCode::NoSubscriptionExisted,
                })
                .collect()
        })?;
        let unsuback = UnsubAck {
            packet_id: unsubscribe.packet_id,
            reasons,
            properties: Properties::default(),
        };
        self.send(&Packet::UnsubAck(unsuback)).await
    }

    fn on_disconnect(&mut self, disconnect: &Disconnect) -> Exit {
        if let Some(interval) = disconnect.properties.session_expiry_interval {
            if self.requested_session_expiry == 0 && interval != 0 {
                return Exit::Closed(ReasonCode::ProtocolError);
            }
            let expiry = Duration::from_secs(interval.into()).min(self.broker.inner.config.max_session_expiry);
            let _ = self.with_session(|session| session.expiry = expiry);
        }

        match disconnect.reason {
            ReasonCode::Success => Exit::Normal,
            _ => Exit::WithWill,
        }
    }

    /// Sends the queued messages the client's receive maximum allows.
    async fn flush(&mut self) -> Result<(), Exit> {
        let mut frames = BytesMut::new();
        self.with_session(|session| session.outbox.drain(&mut frames, &self.limits))?;
        self.write_encoded(&frames).await
    }

    async fn send(&mut self, packet: &Packet) -> Result<(), Exit> {
        let write_timeout = self.broker.inner.config.write_timeout;
        written(write_timeout, self.stream.write(packet)).await
    }

    async fn write_encoded(&mut self, frames: &[u8]) -> Result<(), Exit> {
        if frames.is_empty() {
            return Ok(());
        }
        let write_timeout = self.broker.inner.config.write_timeout;
        written(write_timeout, self.stream.write_encoded(frames)).await
    }

    /// Runs `f` on the broker state, unless the connection lost its session.
    fn with_state<R>(&self, f: impl FnOnce(&mut State) -> R) -> Result<R, Exit> {
        let mut state = self.broker.lock();
        if state.owned_session(&self.client.id, self.id).is_none() {
            return Err(Exit::Closed(state.lost(self.id)));
        }
        Ok(f(&mut state))
    }

    fn with_session<R>(&self, f: impl FnOnce(&mut Session) -> R) -> Result<R, Exit> {
        self.with_state(|state| state.owned_session(&self.client.id, self.id).map(f))?
            .ok_or(Exit::Closed(ReasonCode::SessionTakenOver))
    }

    async fn close(mut self, exit: Exit) {
        let will = match exit {
            Exit::Normal => None,
            _ => self.will.take().map(LastWill::from),
        };
        self.broker
            .lock()
            .detach(&self.client.id, self.id, self.incarnation, will);

        if let Exit::Closed(reason) = exit {
            debug!(client = %self.client.id, ?reason, "closing an MQTT connection");
            if self.client.protocol == ProtocolVersion::V5 {
                let disconnect = Packet::Disconnect(Disconnect::new(reason));
                let _ = timeout(GOODBYE_TIMEOUT, self.stream.write(&disconnect)).await;
            }
        }
        let _ = timeout(GOODBYE_TIMEOUT, self.stream.shutdown()).await;

        debug!(client = %self.client.id, "MQTT client disconnected");
        self.broker.inner.handler.disconnected(&self.client).await;
    }
}

/// Waits for a write, giving up on clients that stop reading.
async fn written(limit: Duration, write: impl Future<Output = Result<(), Error>>) -> Result<(), Exit> {
    match timeout(limit, write).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) | Err(_) => Err(Exit::Lost),
    }
}

/// Authorizes a message, hands it to the handler and routes it to the subscribers.
async fn accept<H: Handler>(broker: &Broker<H>, client: &ClientInfo, publish: Publish) -> ReasonCode {
    let handler = &broker.inner.handler;
    if !topic::is_valid_name(&publish.topic) {
        return ReasonCode::TopicNameInvalid;
    }
    if publish.topic.starts_with('$') || !handler.can_publish(client, &publish.topic) {
        debug!(client = %client.id, topic = %publish.topic, "refused an unauthorized publish");
        return ReasonCode::NotAuthorized;
    }
    if let Err(reason) = handler.published(client, &publish).await {
        return reason;
    }

    match broker.lock().publish(publish, Some(&client.id)) {
        Ok(()) => ReasonCode::Success,
        Err(reason) => reason,
    }
}

/// Accepts the credentials and the will topic.
async fn authorize<H: Handler>(
    broker: &Broker<H>,
    connect: &Connect,
    client: &ClientInfo,
    certificates: &[CertificateDer<'static>],
) -> Result<(), ReasonCode> {
    let handler = &broker.inner.handler;
    let request = ConnectRequest {
        client_id: &client.id,
        username: connect.username.as_deref(),
        password: connect.password.as_deref(),
        protocol: connect.protocol,
        address: client.address,
        peer_certificates: certificates,
    };
    let config = &broker.inner.config;
    match timeout(config.connect_timeout, handler.authenticate(&request)).await {
        Ok(authenticated) => authenticated?,
        Err(_) => {
            debug!(client = %client.id, address = %client.address, "MQTT authentication timed out");
            return Err(ReasonCode::ServerUnavailable);
        }
    }

    if connect.will.as_ref().is_some_and(|will| will.retain) && !config.retain_available {
        return Err(ReasonCode::RetainNotSupported);
    }
    if let Some(will) = &connect.will
        && (will.topic.starts_with('$') || !handler.can_publish(client, &will.topic))
    {
        return Err(ReasonCode::NotAuthorized);
    }
    Ok(())
}

/// The latest of the subscriptions to each filter, in the order the filters first appear. A
/// later subscription to a filter replaces an earlier one [MQTT-3.8.4-3].
fn distinct_subscriptions(subscriptions: &[Subscription]) -> Vec<&Subscription> {
    let mut positions: HashMap<&str, usize> = HashMap::new();
    let mut distinct: Vec<&Subscription> = Vec::new();
    for subscription in subscriptions {
        match positions.entry(&subscription.filter) {
            Entry::Occupied(position) => distinct[*position.get()] = subscription,
            Entry::Vacant(position) => {
                position.insert(distinct.len());
                distinct.push(subscription);
            }
        }
    }
    distinct
}

/// The idle timeout to enforce, and the Server Keep Alive to send when the broker overrides the
/// keep alive an MQTT 5.0 client asked for. MQTT 3.1.1 clients get the same limit without being
/// told.
fn keep_alive(connect: &Connect, max: Option<u16>) -> (Option<Duration>, Option<u16>) {
    let overridden = max.filter(|&max| connect.keep_alive == 0 || connect.keep_alive > max);
    let seconds = overridden.unwrap_or(connect.keep_alive);
    let idle_timeout = (seconds > 0).then(|| Duration::from_secs(seconds.into()) * 3 / 2);

    (
        idle_timeout,
        overridden.filter(|_| connect.protocol == ProtocolVersion::V5),
    )
}
