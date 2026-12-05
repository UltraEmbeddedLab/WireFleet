use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bytes::BytesMut;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep_until};
use tracing::debug;

use super::Event;
use crate::Error;
use crate::packet::{
    Ack, ConnAck, Connect, Disconnect, Packet, Properties, Publish, QoS, ReasonCode, SubAck, Subscribe, Subscription,
    UnsubAck, Unsubscribe,
};
use crate::topic::{self, TopicAliases};
use crate::transport::PacketStream;

/// How many publishes may wait for the server's receive maximum before new requests wait too.
const MAX_WAITING_PUBLISHES: usize = 64;

type Respond<T> = oneshot::Sender<Result<T, Error>>;

#[expect(clippy::large_enum_variant, reason = "publishes are the common request")]
pub(super) enum Request {
    Publish(Publish, Respond<()>),
    Subscribe(Vec<Subscription>, Respond<SubAck>),
    Unsubscribe(Vec<String>, Respond<UnsubAck>),
    Disconnect(Respond<()>),
}

/// A request waiting for the server's acknowledgement.
enum Pending {
    /// Waits for PUBACK (QoS 1), or for PUBREC and then PUBCOMP (QoS 2).
    Publish {
        qos: QoS,
        released: bool,
        respond: Respond<()>,
    },
    Subscribe(Respond<SubAck>),
    Unsubscribe(Respond<UnsubAck>),
}

/// What the server allows, as announced in CONNACK.
struct ServerLimits {
    receive_maximum: usize,
    maximum_packet_size: usize,
    maximum_qos: QoS,
    retain_available: bool,
}

/// Why the connection ends.
enum Stop {
    /// The application asked to disconnect.
    Requested(Respond<()>),
    /// Every [`Client`](super::Client) was dropped.
    Abandoned,
    /// The connection broke or the server closed it, with the reason MQTT 5.0 servers give.
    Lost(Option<ReasonCode>),
}

/// The task that owns a client's connection.
pub(super) struct Driver<S> {
    stream: PacketStream<S>,
    requests: mpsc::Receiver<Request>,
    events: mpsc::Sender<Event>,
    connected: Arc<AtomicBool>,
    keep_alive: Option<Duration>,
    limits: ServerLimits,
    topic_alias_maximum: u16,
    topic_aliases: TopicAliases,
    pending: HashMap<u16, Pending>,
    /// QoS 1 and 2 publishes waiting for the server's receive maximum to allow them.
    waiting: VecDeque<(Publish, Respond<()>)>,
    publishes_in_flight: usize,
    /// Incoming QoS 2 messages that were delivered and wait for PUBREL.
    unreleased: HashSet<u16>,
    last_packet_id: u16,
    last_sent: Instant,
    ping_sent: Option<Instant>,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Driver<S> {
    pub(super) fn new(
        stream: PacketStream<S>,
        connect: &Connect,
        connack: &ConnAck,
        requests: mpsc::Receiver<Request>,
        events: mpsc::Sender<Event>,
        connected: Arc<AtomicBool>,
    ) -> Self {
        let server = &connack.properties;
        let keep_alive = server.server_keep_alive.unwrap_or(connect.keep_alive);

        Self {
            stream,
            requests,
            events,
            connected,
            keep_alive: (keep_alive > 0).then(|| Duration::from_secs(keep_alive.into())),
            limits: ServerLimits {
                receive_maximum: usize::from(server.receive_maximum.unwrap_or(u16::MAX)),
                maximum_packet_size: server.maximum_packet_size.map_or(usize::MAX, |size| size as usize),
                maximum_qos: server.maximum_qos.unwrap_or(QoS::ExactlyOnce),
                retain_available: server.retain_available.unwrap_or(true),
            },
            topic_alias_maximum: connect.properties.topic_alias_maximum.unwrap_or(0),
            topic_aliases: TopicAliases::default(),
            pending: HashMap::new(),
            waiting: VecDeque::new(),
            publishes_in_flight: 0,
            unreleased: HashSet::new(),
            last_packet_id: 0,
            last_sent: Instant::now(),
            ping_sent: None,
        }
    }

    pub(super) async fn run(mut self) {
        let stop = loop {
            let keep_alive = self.keep_alive.unwrap_or_default();
            let ping_deadline = self.ping_sent.unwrap_or(self.last_sent) + keep_alive;
            let result = tokio::select! {
                read = self.stream.read() => match read {
                    Ok(Some(packet)) => self.on_packet(packet).await,
                    Ok(None) => Err(Stop::Lost(None)),
                    Err(error) => {
                        debug!(%error, "the MQTT connection failed");
                        Err(Stop::Lost(None))
                    }
                },
                request = self.requests.recv(), if self.waiting.len() < MAX_WAITING_PUBLISHES => match request {
                    Some(request) => self.on_request(request).await,
                    None => Err(Stop::Abandoned),
                },
                () = sleep_until(ping_deadline), if self.keep_alive.is_some() => self.ping().await,
            };
            if let Err(stop) = result {
                break stop;
            }
        };
        self.stop(stop).await;
    }

    async fn on_packet(&mut self, packet: Packet) -> Result<(), Stop> {
        match packet {
            Packet::Publish(publish) => self.on_publish(publish).await,
            Packet::PubAck(ack) => {
                self.finish_publish(&ack, |qos, _| qos == QoS::AtLeastOnce);
                self.send_waiting().await
            }
            Packet::PubRec(ack) => self.on_pubrec(&ack).await,
            Packet::PubComp(ack) => {
                self.finish_publish(&ack, |qos, released| qos == QoS::ExactlyOnce && released);
                self.send_waiting().await
            }
            Packet::PubRel(ack) => {
                let found = self.unreleased.remove(&ack.packet_id);
                let pubcomp = Ack::with_reason(ack.packet_id, ReasonCode::found(found));
                self.send(&Packet::PubComp(pubcomp)).await
            }
            Packet::SubAck(suback) => {
                let pending = self.take_pending(suback.packet_id, |pending| matches!(pending, Pending::Subscribe(_)));
                if let Some(Pending::Subscribe(respond)) = pending {
                    let _ = respond.send(Ok(suback));
                }
                Ok(())
            }
            Packet::UnsubAck(unsuback) => {
                let pending =
                    self.take_pending(unsuback.packet_id, |pending| matches!(pending, Pending::Unsubscribe(_)));
                if let Some(Pending::Unsubscribe(respond)) = pending {
                    let _ = respond.send(Ok(unsuback));
                }
                Ok(())
            }
            Packet::PingResp => {
                self.ping_sent = None;
                Ok(())
            }
            Packet::Disconnect(disconnect) => Err(Stop::Lost(Some(disconnect.reason))),
            other => {
                debug!(packet = ?other, "the MQTT server sent an unexpected packet");
                Err(Stop::Lost(None))
            }
        }
    }

    async fn on_publish(&mut self, mut publish: Publish) -> Result<(), Stop> {
        if let Err(reason) = self.topic_aliases.resolve(&mut publish, self.topic_alias_maximum) {
            debug!(?reason, "the MQTT server sent an invalid topic alias");
            return Err(Stop::Lost(None));
        }

        let packet_id = publish.packet_id;
        match publish.qos {
            QoS::AtMostOnce => {
                self.deliver(publish).await;
                Ok(())
            }
            QoS::AtLeastOnce => {
                self.deliver(publish).await;
                self.send(&Packet::PubAck(Ack::new(packet_id))).await
            }
            QoS::ExactlyOnce => {
                if self.unreleased.insert(packet_id) {
                    self.deliver(publish).await;
                }
                self.send(&Packet::PubRec(Ack::new(packet_id))).await
            }
        }
    }

    async fn deliver(&mut self, publish: Publish) {
        let _ = self.events.send(Event::Message(publish)).await;
    }

    async fn on_pubrec(&mut self, ack: &Ack) -> Result<(), Stop> {
        if ack.reason.is_error() {
            self.finish_publish(ack, |qos, released| qos == QoS::ExactlyOnce && !released);
            return self.send_waiting().await;
        }

        let found = match self.pending.get_mut(&ack.packet_id) {
            Some(Pending::Publish {
                qos: QoS::ExactlyOnce,
                released,
                ..
            }) => {
                *released = true;
                true
            }
            _ => false,
        };
        let pubrel = Ack::with_reason(ack.packet_id, ReasonCode::found(found));
        self.send(&Packet::PubRel(pubrel)).await
    }

    /// Answers the publish `ack` acknowledges, if it waits for that acknowledgement at its stage.
    fn finish_publish(&mut self, ack: &Ack, expected: impl Fn(QoS, bool) -> bool) {
        let pending = self.take_pending(
            ack.packet_id,
            |pending| matches!(pending, Pending::Publish { qos, released, .. } if expected(*qos, *released)),
        );
        if let Some(Pending::Publish { respond, .. }) = pending {
            self.publishes_in_flight -= 1;
            let result = match ack.reason.is_error() {
                true => Err(Error::Rejected(ack.reason)),
                false => Ok(()),
            };
            let _ = respond.send(result);
        }
    }

    fn take_pending(&mut self, packet_id: u16, expected: impl Fn(&Pending) -> bool) -> Option<Pending> {
        if !self.pending.get(&packet_id).is_some_and(expected) {
            debug!(packet_id, "the MQTT server acknowledged a request it was not asked for");
            return None;
        }
        self.pending.remove(&packet_id)
    }

    async fn on_request(&mut self, request: Request) -> Result<(), Stop> {
        match request {
            Request::Publish(publish, respond) => self.publish(publish, respond).await,
            Request::Subscribe(subscriptions, respond) => {
                if subscriptions.is_empty() {
                    reject(respond, Error::InvalidRequest("subscribe to at least one topic filter"));
                    return Ok(());
                }
                let Some(packet_id) = self.next_packet_id() else {
                    reject(respond, Error::InvalidRequest("too many requests wait for the server"));
                    return Ok(());
                };
                let subscribe = Packet::Subscribe(Subscribe {
                    packet_id,
                    subscriptions,
                    properties: Properties::default(),
                });
                self.send_request(&subscribe, packet_id, Pending::Subscribe(respond))
                    .await
            }
            Request::Unsubscribe(filters, respond) => {
                if filters.is_empty() {
                    reject(
                        respond,
                        Error::InvalidRequest("unsubscribe from at least one topic filter"),
                    );
                    return Ok(());
                }
                let Some(packet_id) = self.next_packet_id() else {
                    reject(respond, Error::InvalidRequest("too many requests wait for the server"));
                    return Ok(());
                };
                let unsubscribe = Packet::Unsubscribe(Unsubscribe {
                    packet_id,
                    filters,
                    properties: Properties::default(),
                });
                self.send_request(&unsubscribe, packet_id, Pending::Unsubscribe(respond))
                    .await
            }
            Request::Disconnect(respond) => Err(Stop::Requested(respond)),
        }
    }

    async fn publish(&mut self, mut publish: Publish, respond: Respond<()>) -> Result<(), Stop> {
        if let Err(error) = self.check(&publish) {
            reject(respond, error);
            return Ok(());
        }
        if publish.qos == QoS::AtMostOnce {
            return match self.encode(&Packet::Publish(publish)) {
                Ok(frame) => {
                    self.write(&frame).await?;
                    let _ = respond.send(Ok(()));
                    Ok(())
                }
                Err(error) => {
                    reject(respond, error);
                    Ok(())
                }
            };
        }
        if self.publishes_in_flight >= self.limits.receive_maximum {
            self.waiting.push_back((publish, respond));
            return Ok(());
        }

        let Some(packet_id) = self.next_packet_id() else {
            reject(respond, Error::InvalidRequest("too many requests wait for the server"));
            return Ok(());
        };
        publish.packet_id = packet_id;
        let pending = Pending::Publish {
            qos: publish.qos,
            released: false,
            respond,
        };
        self.send_request(&Packet::Publish(publish), packet_id, pending).await
    }

    fn check(&self, publish: &Publish) -> Result<(), Error> {
        if !topic::is_valid_name(&publish.topic) {
            return Err(Error::InvalidTopic(publish.topic.clone()));
        }
        if publish.properties.topic_alias.is_some() {
            return Err(Error::Unsupported("topic aliases set by the application"));
        }
        if publish.qos > self.limits.maximum_qos {
            return Err(Error::Unsupported("this QoS"));
        }
        if publish.retain && !self.limits.retain_available {
            return Err(Error::Unsupported("retained messages"));
        }
        Ok(())
    }

    /// Sends the publishes the receive maximum held back, as far as it allows now. Publishes whose
    /// caller stopped waiting are dropped.
    async fn send_waiting(&mut self) -> Result<(), Stop> {
        while self.publishes_in_flight < self.limits.receive_maximum
            && let Some((publish, respond)) = self.waiting.pop_front()
        {
            if !respond.is_closed() {
                self.publish(publish, respond).await?;
            }
        }
        Ok(())
    }

    async fn send_request(&mut self, packet: &Packet, packet_id: u16, pending: Pending) -> Result<(), Stop> {
        let frame = match self.encode(packet) {
            Ok(frame) => frame,
            Err(error) => {
                pending.fail(error);
                return Ok(());
            }
        };
        if matches!(pending, Pending::Publish { .. }) {
            self.publishes_in_flight += 1;
        }
        self.pending.insert(packet_id, pending);
        self.write(&frame).await
    }

    /// Pings after a keep alive period without sending anything, and gives up on a server that
    /// does not answer the ping within another one.
    async fn ping(&mut self) -> Result<(), Stop> {
        if self.ping_sent.is_some() {
            debug!("the MQTT server did not answer a ping in time");
            return Err(Stop::Lost(None));
        }
        self.send(&Packet::PingReq).await?;
        self.ping_sent = Some(Instant::now());
        Ok(())
    }

    fn encode(&self, packet: &Packet) -> Result<BytesMut, Error> {
        let mut frame = BytesMut::new();
        packet.encode(self.stream.version, &mut frame)?;
        if frame.len() > self.limits.maximum_packet_size {
            return Err(Error::PacketTooLarge);
        }
        Ok(frame)
    }

    async fn send(&mut self, packet: &Packet) -> Result<(), Stop> {
        self.stream.write(packet).await.map_err(|_| Stop::Lost(None))?;
        self.last_sent = Instant::now();
        Ok(())
    }

    async fn write(&mut self, frame: &[u8]) -> Result<(), Stop> {
        self.stream.write_encoded(frame).await.map_err(|_| Stop::Lost(None))?;
        self.last_sent = Instant::now();
        Ok(())
    }

    /// A free packet identifier, unless all 65,535 wait for the server.
    fn next_packet_id(&mut self) -> Option<u16> {
        if self.pending.len() >= usize::from(u16::MAX) {
            return None;
        }
        loop {
            self.last_packet_id = self.last_packet_id.wrapping_add(1).max(1);
            if !self.pending.contains_key(&self.last_packet_id) {
                return Some(self.last_packet_id);
            }
        }
    }

    /// Requests still waiting for an answer fail with [`Error::Disconnected`] once they are dropped.
    async fn stop(mut self, stop: Stop) {
        self.connected.store(false, Ordering::Relaxed);
        self.requests.close();
        let disconnect = Packet::Disconnect(Disconnect::new(ReasonCode::Success));

        match stop {
            Stop::Requested(respond) => {
                let result = self.stream.write(&disconnect).await;
                self.stream.shutdown().await;
                let _ = respond.send(result);
            }
            Stop::Abandoned => {
                let _ = self.stream.write(&disconnect).await;
                self.stream.shutdown().await;
            }
            Stop::Lost(reason) => {
                self.pending.clear();
                self.waiting.clear();
                while self.requests.try_recv().is_ok() {}
                let _ = self.events.send(Event::Disconnected(reason)).await;
            }
        }
    }
}

impl Pending {
    fn fail(self, error: Error) {
        match self {
            Pending::Publish { respond, .. } => reject(respond, error),
            Pending::Subscribe(respond) => reject(respond, error),
            Pending::Unsubscribe(respond) => reject(respond, error),
        }
    }
}

fn reject<T>(respond: Respond<T>, error: Error) {
    let _ = respond.send(Err(error));
}
