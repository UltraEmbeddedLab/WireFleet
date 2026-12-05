use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::BytesMut;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Notify;
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tracing::{debug, info};

use super::session::{Limits, Session};
use super::{Broker, ClientInfo, ConnectRequest, Handler, State, deliverable, stopped};
use crate::Error;
use crate::packet::{
    Ack, ConnAck, Connect, DecodeError, Disconnect, Packet, Properties, ProtocolVersion, Publish, QoS, ReasonCode,
    SubAck, Subscribe, UnsubAck, Unsubscribe, Will,
};
use crate::topic;
use crate::transport::PacketStream;

/// How long the broker spends telling a client why it closes the connection.
const GOODBYE_TIMEOUT: Duration = Duration::from_secs(1);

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

pub(super) async fn run<H, S>(broker: Broker<H>, stream: S, address: SocketAddr)
where
    H: Handler,
    S: AsyncRead + AsyncWrite + Unpin,
{
    let config = &broker.inner.config;
    let mut stream = PacketStream::new(stream, ProtocolVersion::V311, config.max_packet_size);

    let connect = match timeout(config.connect_timeout, stream.read()).await {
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

    let Some((mut connection, connack)) = Connection::open(broker, stream, connect, address).await else {
        return;
    };
    let exit = connection.serve(connack).await;
    connection.close(exit).await;
}

async fn refuse<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut PacketStream<S>, reason: ReasonCode) {
    let _ = stream.write(&Packet::ConnAck(ConnAck::new(reason, false))).await;
    stream.shutdown().await;
}

struct Connection<H, S> {
    broker: Broker<H>,
    stream: PacketStream<S>,
    client: ClientInfo,
    id: u64,
    wake: Arc<Notify>,
    /// One and a half times the keep alive: the longest a client may stay silent [MQTT-3.1.2-24].
    idle_timeout: Option<Duration>,
    will: Option<Will>,
    limits: Limits,
    requested_session_expiry: u32,
    topic_aliases: HashMap<u16, String>,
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

        if let Err(reason) = authorize(&broker, &connect, &client).await {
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
        let session_present =
            broker
                .lock()
                .attach(&client.id, id, Arc::clone(&wake), connect.clean_start, session_expiry);

        let mut connack = ConnAck::new(ReasonCode::Success, session_present);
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
            properties.retain_available = Some(true);
            properties.wildcard_subscription_available = Some(true);
            properties.subscription_identifiers_available = Some(true);
            properties.shared_subscription_available = Some(false);
        }

        let connection = Self {
            broker,
            stream,
            client,
            id,
            wake,
            idle_timeout,
            will: connect.will,
            limits,
            requested_session_expiry,
            topic_aliases: HashMap::new(),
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

        let session_present = connack.session_present;
        self.send(&Packet::ConnAck(connack)).await?;
        debug!(client = %self.client.id, address = %self.client.address, "MQTT client connected");

        if session_present {
            let mut frames = BytesMut::new();
            self.with_session(|session| session.outbox.resend(&mut frames, self.limits.version))?;
            self.write_encoded(&frames).await?;
        }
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
        self.resolve_topic_alias(&mut publish)?;
        let (qos, packet_id) = (publish.qos, publish.packet_id);

        if qos == QoS::ExactlyOnce {
            let (duplicate, unreleased) = self.with_session(|session| {
                (
                    session.awaiting_release.contains(&packet_id),
                    session.awaiting_release.len(),
                )
            })?;
            if duplicate {
                return self.send(&Packet::PubRec(Ack::new(packet_id))).await;
            }
            if unreleased >= usize::from(self.broker.inner.config.receive_maximum) {
                return Err(Exit::Closed(ReasonCode::ReceiveMaximumExceeded));
            }
        }

        let reason = accept(&self.broker, &self.client, publish).await;
        match qos {
            QoS::AtMostOnce => Ok(()),
            QoS::AtLeastOnce => self.send(&Packet::PubAck(Ack::with_reason(packet_id, reason))).await,
            QoS::ExactlyOnce => {
                if !reason.is_error() {
                    self.with_session(|session| session.awaiting_release.insert(packet_id))?;
                }
                self.send(&Packet::PubRec(Ack::with_reason(packet_id, reason))).await
            }
        }
    }

    fn resolve_topic_alias(&mut self, publish: &mut Publish) -> Result<(), Exit> {
        let Some(alias) = publish.properties.topic_alias.take() else {
            return Ok(());
        };
        if alias > self.broker.inner.config.topic_alias_maximum {
            return Err(Exit::Closed(ReasonCode::TopicAliasInvalid));
        }

        if publish.topic.is_empty() {
            publish.topic = self
                .topic_aliases
                .get(&alias)
                .cloned()
                .ok_or(Exit::Closed(ReasonCode::ProtocolError))?;
        } else {
            self.topic_aliases.insert(alias, publish.topic.clone());
        }
        Ok(())
    }

    async fn on_pubrec(&mut self, ack: Ack) -> Result<(), Exit> {
        if ack.reason.is_error() {
            self.with_session(|session| session.outbox.complete(ack.packet_id))?;
            return self.flush().await;
        }

        let found = self.with_session(|session| session.outbox.release(ack.packet_id))?;
        let pubrel = Ack::with_reason(ack.packet_id, found_or_not(found));
        self.send(&Packet::PubRel(pubrel)).await
    }

    async fn on_pubrel(&mut self, ack: Ack) -> Result<(), Exit> {
        let found = self.with_session(|session| session.awaiting_release.remove(&ack.packet_id))?;
        let pubcomp = Ack::with_reason(ack.packet_id, found_or_not(found));
        self.send(&Packet::PubComp(pubcomp)).await
    }

    async fn on_subscribe(&mut self, subscribe: Subscribe) -> Result<(), Exit> {
        let identifier = subscribe.properties.subscription_identifiers.first().copied();
        let queue_limit = self.broker.inner.config.max_queued_messages;

        let mut reasons = Vec::with_capacity(subscribe.subscriptions.len());
        let mut accepted = Vec::new();
        for subscription in subscribe.subscriptions {
            match self.refusal(&subscription.filter) {
                Some(reason) => reasons.push(reason),
                None => {
                    reasons.push(ReasonCode::granted(subscription.options.qos));
                    accepted.push(subscription);
                }
            }
        }

        self.with_state(|state| {
            for subscription in &accepted {
                state.subscribe(&self.client.id, subscription, identifier, queue_limit);
            }
        })?;
        let suback = SubAck {
            packet_id: subscribe.packet_id,
            reasons,
            properties: Properties::default(),
        };
        self.send(&Packet::SubAck(suback)).await?;

        for subscription in &accepted {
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
        self.stream.write(packet).await.map_err(|_| Exit::Lost)
    }

    async fn write_encoded(&mut self, frames: &[u8]) -> Result<(), Exit> {
        if frames.is_empty() {
            return Ok(());
        }
        self.stream.write_encoded(frames).await.map_err(|_| Exit::Lost)
    }

    /// Runs `f` on the broker state, unless another connection took the session over.
    fn with_state<R>(&self, f: impl FnOnce(&mut State) -> R) -> Result<R, Exit> {
        let mut state = self.broker.lock();
        if state.owned_session(&self.client.id, self.id).is_none() {
            return Err(Exit::Closed(ReasonCode::SessionTakenOver));
        }
        Ok(f(&mut state))
    }

    fn with_session<R>(&self, f: impl FnOnce(&mut Session) -> R) -> Result<R, Exit> {
        self.broker
            .lock()
            .owned_session(&self.client.id, self.id)
            .map(f)
            .ok_or(Exit::Closed(ReasonCode::SessionTakenOver))
    }

    async fn close(mut self, exit: Exit) {
        let session_expiry = self.broker.lock().detach(&self.client.id, self.id);

        if let Exit::Closed(reason) = exit {
            debug!(client = %self.client.id, ?reason, "closing an MQTT connection");
            if self.client.protocol == ProtocolVersion::V5 {
                let disconnect = Packet::Disconnect(Disconnect::new(reason));
                let _ = timeout(GOODBYE_TIMEOUT, self.stream.write(&disconnect)).await;
            }
        }
        let _ = timeout(GOODBYE_TIMEOUT, self.stream.shutdown()).await;

        if let Some(expiry) = session_expiry
            && !expiry.is_zero()
        {
            self.expire_session_later(expiry);
        }
        if !matches!(exit, Exit::Normal)
            && let Some(will) = self.will.take()
        {
            self.publish_will(will, session_expiry.unwrap_or_default());
        }

        debug!(client = %self.client.id, "MQTT client disconnected");
        self.broker.inner.handler.disconnected(&self.client).await;
    }

    fn expire_session_later(&self, expiry: Duration) {
        let broker = self.broker.clone();
        let client_id = self.client.id.clone();
        let connection_id = self.id;

        tokio::spawn(async move {
            sleep(expiry).await;
            broker.lock().expire_session(&client_id, connection_id);
        });
    }

    /// Publishes the will after its delay, unless a new connection for the client id arrives first,
    /// which also covers a takeover of a still open connection.
    fn publish_will(&self, will: Will, session_expiry: Duration) {
        let delay = Duration::from_secs(will.properties.will_delay_interval.unwrap_or(0).into()).min(session_expiry);
        let mut properties = will.properties;
        properties.will_delay_interval = None;
        let publish = Publish {
            dup: false,
            qos: will.qos,
            retain: will.retain,
            topic: will.topic,
            packet_id: 0,
            payload: will.payload,
            properties,
        };
        let broker = self.broker.clone();
        let client_id = self.client.id.clone();
        let connection_id = self.id;

        tokio::spawn(async move {
            sleep(delay).await;
            let mut state = broker.lock();
            let resumed = state
                .sessions
                .get(&client_id)
                .is_some_and(|session| session.owner != connection_id);
            if !resumed {
                state.publish(publish, Some(&client_id), &broker.inner.config);
            }
        });
    }
}

/// Authorizes a message, hands it to the handler and routes it to the subscribers.
async fn accept<H: Handler>(broker: &Broker<H>, client: &ClientInfo, publish: Publish) -> ReasonCode {
    let handler = &broker.inner.handler;
    if publish.topic.starts_with('$') || !handler.can_publish(client, &publish.topic) {
        debug!(client = %client.id, topic = %publish.topic, "refused an unauthorized publish");
        return ReasonCode::NotAuthorized;
    }
    if let Err(reason) = handler.published(client, &publish).await {
        return reason;
    }

    broker.lock().publish(publish, Some(&client.id), &broker.inner.config);
    ReasonCode::Success
}

/// Accepts the credentials and the will topic.
async fn authorize<H: Handler>(broker: &Broker<H>, connect: &Connect, client: &ClientInfo) -> Result<(), ReasonCode> {
    let handler = &broker.inner.handler;
    let request = ConnectRequest {
        client_id: &client.id,
        username: connect.username.as_deref(),
        password: connect.password.as_deref(),
        protocol: connect.protocol,
        address: client.address,
    };
    handler.authenticate(&request).await?;

    if let Some(will) = &connect.will
        && (will.topic.starts_with('$') || !handler.can_publish(client, &will.topic))
    {
        return Err(ReasonCode::NotAuthorized);
    }
    Ok(())
}

/// The idle timeout to enforce, and the Server Keep Alive to send when the broker overrides the
/// keep alive an MQTT 5.0 client asked for.
fn keep_alive(connect: &Connect, max: Option<u16>) -> (Option<Duration>, Option<u16>) {
    let overridden = match max {
        Some(max)
            if connect.protocol == ProtocolVersion::V5 && (connect.keep_alive == 0 || connect.keep_alive > max) =>
        {
            Some(max)
        }
        _ => None,
    };
    let seconds = overridden.unwrap_or(connect.keep_alive);
    let idle_timeout = (seconds > 0).then(|| Duration::from_secs(seconds.into()) * 3 / 2);

    (idle_timeout, overridden)
}

fn found_or_not(found: bool) -> ReasonCode {
    match found {
        true => ReasonCode::Success,
        false => ReasonCode::PacketIdentifierNotFound,
    }
}
