use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use bytes::BytesMut;
use tokio::sync::Notify;
use tokio::time::Instant;

use super::subscriptions::Subscriber;
use crate::packet::{Ack, Packet, ProtocolVersion, Publish, QoS};

/// What the broker keeps for a client id between and across its network connections.
#[derive(Default)]
pub(crate) struct Session {
    /// Wakes the connection that currently owns the session; `None` while the client is offline.
    pub(crate) wake: Option<Arc<Notify>>,
    /// The id of the connection that last owned the session.
    pub(crate) owner: u64,
    /// The id of the connection that started the session.
    pub(crate) incarnation: u64,
    /// The user name that owns the session; a client with another one cannot resume it.
    pub(crate) username: Option<String>,
    pub(crate) expiry: Duration,
    /// When the session ends while its client is offline.
    pub(crate) expires_at: Option<Instant>,
    /// A will waiting for its delay, dropped if the client comes back first.
    pub(crate) will: Option<PendingWill>,
    pub(crate) subscriptions: HashMap<String, Subscriber>,
    pub(crate) outbox: Outbox,
    /// Incoming QoS 2 messages that were accepted and wait for PUBREL.
    pub(crate) awaiting_release: HashSet<u16>,
}

pub(crate) struct PendingWill {
    pub(crate) publish: Publish,
    pub(crate) due: Instant,
}

impl Session {
    /// Queues a message for the client. Offline clients only keep QoS 1 and 2 messages.
    /// Returns `false` when the queue is full and the message was dropped.
    pub(crate) fn enqueue(&mut self, publish: Publish, queued_at: Instant, limit: usize) -> bool {
        if self.wake.is_none() && publish.qos == QoS::AtMostOnce {
            return true;
        }
        if !self.outbox.push(publish, queued_at, limit) {
            return false;
        }
        if let Some(wake) = &self.wake {
            wake.notify_one();
        }
        true
    }
}

/// The limits of the connection that drains an outbox.
pub(crate) struct Limits {
    pub(crate) version: ProtocolVersion,
    pub(crate) receive_maximum: usize,
    pub(crate) maximum_packet_size: usize,
}

/// Outgoing messages: queued ones, and QoS 1 and 2 ones the client has not acknowledged yet.
#[derive(Default)]
pub(crate) struct Outbox {
    queue: VecDeque<Queued>,
    inflight: VecDeque<Inflight>,
    last_packet_id: u16,
}

struct Queued {
    publish: Publish,
    queued_at: Instant,
}

struct Inflight {
    stage: Stage,
    /// Whether the current connection sent it. Deliveries an earlier connection started wait for
    /// room under the receive maximum to be sent again.
    sent: bool,
}

#[expect(
    clippy::large_enum_variant,
    reason = "most deliveries wait for PUBACK or PUBREC with their message"
)]
enum Stage {
    /// Sent and waiting for PUBACK (QoS 1) or PUBREC (QoS 2).
    Published(Publish),
    /// PUBREL sent and waiting for PUBCOMP.
    Released(u16),
}

impl Stage {
    fn packet_id(&self) -> u16 {
        match self {
            Stage::Published(publish) => publish.packet_id,
            Stage::Released(packet_id) => *packet_id,
        }
    }

    fn is_published(&self, packet_id: u16, qos: QoS) -> bool {
        matches!(self, Stage::Published(publish) if publish.packet_id == packet_id && publish.qos == qos)
    }
}

impl Outbox {
    fn push(&mut self, publish: Publish, queued_at: Instant, limit: usize) -> bool {
        if self.queue.len() >= limit {
            return false;
        }
        self.queue.push_back(Queued { publish, queued_at });
        true
    }

    /// Marks every unacknowledged delivery as unsent, for a client that resumed its session.
    pub(crate) fn resume(&mut self) {
        for inflight in &mut self.inflight {
            inflight.sent = false;
        }
    }

    /// Encodes what the client's receive maximum allows into `out`: first the deliveries an earlier
    /// connection left unacknowledged [MQTT-4.4.0-1], then queued messages.
    ///
    /// Expired messages are dropped, and so are packets larger than the client accepts, which then
    /// count as delivered [MQTT-3.1.2-25].
    pub(crate) fn drain(&mut self, out: &mut BytesMut, limits: &Limits) {
        let mut in_flight = self.inflight.iter().filter(|inflight| inflight.sent).count();
        self.resend(out, limits, &mut in_flight);

        while let Some(queued) = self.queue.front() {
            if queued.publish.qos != QoS::AtMostOnce && in_flight >= limits.receive_maximum {
                break;
            }
            let Some(Queued { mut publish, queued_at }) = self.queue.pop_front() else {
                break;
            };
            if !refresh_expiry(&mut publish, queued_at) {
                continue;
            }

            if publish.qos == QoS::AtMostOnce {
                encode(Packet::Publish(publish), out, limits);
                continue;
            }
            publish.packet_id = self.next_packet_id();
            if encode(Packet::Publish(publish.clone()), out, limits) {
                self.inflight.push_back(Inflight {
                    stage: Stage::Published(publish),
                    sent: true,
                });
                in_flight += 1;
            }
        }
    }

    fn resend(&mut self, out: &mut BytesMut, limits: &Limits, in_flight: &mut usize) {
        let mut index = 0;
        while index < self.inflight.len() && *in_flight < limits.receive_maximum {
            let inflight = &mut self.inflight[index];
            if inflight.sent {
                index += 1;
                continue;
            }

            let packet = match &inflight.stage {
                Stage::Published(publish) => Packet::Publish(Publish {
                    dup: true,
                    ..publish.clone()
                }),
                Stage::Released(packet_id) => Packet::PubRel(Ack::new(*packet_id)),
            };
            if encode(packet, out, limits) {
                inflight.sent = true;
                *in_flight += 1;
                index += 1;
            } else {
                self.inflight.remove(index);
            }
        }
    }

    /// PUBACK ends a QoS 1 delivery.
    pub(crate) fn acknowledge(&mut self, packet_id: u16) -> bool {
        self.remove(|stage| stage.is_published(packet_id, QoS::AtLeastOnce))
    }

    /// PUBREC moves a QoS 2 delivery to its second half; the caller sends PUBREL.
    pub(crate) fn release(&mut self, packet_id: u16) -> bool {
        let delivery = self
            .inflight
            .iter_mut()
            .find(|inflight| inflight.stage.is_published(packet_id, QoS::ExactlyOnce));
        match delivery {
            Some(delivery) => {
                delivery.stage = Stage::Released(packet_id);
                delivery.sent = true;
                true
            }
            None => false,
        }
    }

    /// PUBCOMP ends a released QoS 2 delivery.
    pub(crate) fn complete(&mut self, packet_id: u16) -> bool {
        self.remove(|stage| matches!(stage, Stage::Released(released) if *released == packet_id))
    }

    /// A PUBREC with an error reason ends a QoS 2 delivery before its release.
    pub(crate) fn abandon(&mut self, packet_id: u16) -> bool {
        self.remove(|stage| stage.is_published(packet_id, QoS::ExactlyOnce))
    }

    fn remove(&mut self, predicate: impl Fn(&Stage) -> bool) -> bool {
        match self.inflight.iter().position(|inflight| predicate(&inflight.stage)) {
            Some(index) => {
                self.inflight.remove(index);
                true
            }
            None => false,
        }
    }

    /// The next free packet identifier. Deliveries never fill all 65,535 of them, because the
    /// receive maximum stops them earlier.
    fn next_packet_id(&mut self) -> u16 {
        loop {
            self.last_packet_id = self.last_packet_id.wrapping_add(1).max(1);
            if !self
                .inflight
                .iter()
                .any(|inflight| inflight.stage.packet_id() == self.last_packet_id)
            {
                return self.last_packet_id;
            }
        }
    }
}

/// Encodes `packet` into `out` unless it is larger than the client accepts.
fn encode(packet: Packet, out: &mut BytesMut, limits: &Limits) -> bool {
    let start = out.len();
    if packet.encode(limits.version, out).is_err() || out.len() - start > limits.maximum_packet_size {
        out.truncate(start);
        return false;
    }
    true
}

/// Lowers the Message Expiry Interval by the time the message waited, or returns `false` once it
/// expired [MQTT-3.3.2-6].
pub(crate) fn refresh_expiry(publish: &mut Publish, since: Instant) -> bool {
    let Some(interval) = publish.properties.message_expiry_interval else {
        return true;
    };
    match u64::from(interval).checked_sub(since.elapsed().as_secs()) {
        Some(remaining) if remaining > 0 => {
            publish.properties.message_expiry_interval = Some(remaining as u32);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        version: ProtocolVersion::V5,
        receive_maximum: 2,
        maximum_packet_size: 1024,
    };

    fn message(qos: QoS) -> Publish {
        Publish {
            qos,
            ..Publish::new("a/b", "payload")
        }
    }

    fn drained(outbox: &mut Outbox, limits: &Limits) -> Vec<Packet> {
        let mut out = BytesMut::new();
        outbox.drain(&mut out, limits);

        let mut packets = Vec::new();
        while let Some(packet) = Packet::decode(&mut out, ProtocolVersion::V5, usize::MAX).unwrap() {
            packets.push(packet);
        }
        packets
    }

    fn packet_ids(packets: &[Packet]) -> Vec<u16> {
        packets
            .iter()
            .map(|packet| match packet {
                Packet::Publish(publish) => publish.packet_id,
                Packet::PubRel(ack) => ack.packet_id,
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    }

    fn outbox_with(messages: &[QoS]) -> Outbox {
        let mut outbox = Outbox::default();
        for qos in messages {
            outbox.push(message(*qos), Instant::now(), 10);
        }
        outbox
    }

    #[test]
    fn stops_at_the_receive_maximum_until_acknowledged() {
        let mut outbox = outbox_with(&[QoS::AtLeastOnce; 3]);

        assert_eq!(packet_ids(&drained(&mut outbox, &LIMITS)), [1, 2]);
        assert!(drained(&mut outbox, &LIMITS).is_empty());

        assert!(outbox.acknowledge(1));
        assert!(!outbox.acknowledge(1));
        assert_eq!(packet_ids(&drained(&mut outbox, &LIMITS)), [3]);
    }

    #[test]
    fn qos_0_messages_do_not_wait_for_the_receive_maximum() {
        let mut outbox = outbox_with(&[QoS::AtLeastOnce, QoS::AtLeastOnce, QoS::AtMostOnce]);

        assert_eq!(packet_ids(&drained(&mut outbox, &LIMITS)), [1, 2, 0]);
    }

    #[test]
    fn exactly_once_deliveries_only_advance_through_their_stages() {
        let mut outbox = outbox_with(&[QoS::ExactlyOnce]);
        drained(&mut outbox, &LIMITS);

        assert!(!outbox.acknowledge(1));
        assert!(!outbox.complete(1));
        assert!(outbox.release(1));
        assert!(!outbox.release(1));
        assert!(!outbox.abandon(1));
        assert!(outbox.complete(1));
        assert!(!outbox.complete(1));
    }

    #[test]
    fn refused_exactly_once_deliveries_end_before_their_release() {
        let mut outbox = outbox_with(&[QoS::ExactlyOnce]);
        drained(&mut outbox, &LIMITS);

        assert!(outbox.abandon(1));
        assert!(!outbox.release(1));
    }

    #[test]
    fn resumed_sessions_resend_unacknowledged_deliveries_within_the_receive_maximum() {
        let mut outbox = outbox_with(&[QoS::AtLeastOnce, QoS::ExactlyOnce, QoS::AtLeastOnce]);
        let wide = Limits {
            receive_maximum: 3,
            ..LIMITS
        };
        drained(&mut outbox, &wide);
        outbox.release(2);

        outbox.resume();
        let narrow = Limits {
            receive_maximum: 2,
            ..LIMITS
        };
        let resent = drained(&mut outbox, &narrow);

        assert_eq!(packet_ids(&resent), [1, 2]);
        let Packet::Publish(first) = &resent[0] else {
            panic!("expected PUBLISH");
        };
        assert!(first.dup);
        assert!(matches!(resent[1], Packet::PubRel(_)));

        assert!(outbox.acknowledge(1));
        assert_eq!(packet_ids(&drained(&mut outbox, &narrow)), [3]);
    }

    #[test]
    fn packet_ids_skip_ids_still_in_flight() {
        let mut outbox = outbox_with(&[QoS::AtLeastOnce; 3]);
        outbox.last_packet_id = u16::MAX - 1;
        let limits = Limits {
            receive_maximum: 10,
            ..LIMITS
        };

        assert_eq!(packet_ids(&drained(&mut outbox, &limits)), [u16::MAX, 1, 2]);
    }

    #[test]
    fn full_queues_drop_new_messages() {
        let mut outbox = Outbox::default();

        assert!(outbox.push(message(QoS::AtLeastOnce), Instant::now(), 1));
        assert!(!outbox.push(message(QoS::AtLeastOnce), Instant::now(), 1));
    }

    #[test]
    fn drops_messages_larger_than_the_client_accepts() {
        let mut outbox = Outbox::default();
        let large = Publish {
            qos: QoS::AtLeastOnce,
            ..Publish::new("a/b", vec![0; 2048])
        };
        outbox.push(large, Instant::now(), 10);
        outbox.push(message(QoS::AtLeastOnce), Instant::now(), 10);

        assert_eq!(drained(&mut outbox, &LIMITS).len(), 1);
        assert!(!outbox.acknowledge(1));
        assert!(outbox.acknowledge(2));
    }

    #[tokio::test(start_paused = true)]
    async fn expired_messages_are_dropped_and_the_rest_count_down() {
        let mut outbox = Outbox::default();
        let mut short = message(QoS::AtLeastOnce);
        short.properties.message_expiry_interval = Some(5);
        let mut long = message(QoS::AtLeastOnce);
        long.properties.message_expiry_interval = Some(60);
        outbox.push(short, Instant::now(), 10);
        outbox.push(long, Instant::now(), 10);

        tokio::time::advance(Duration::from_secs(10)).await;

        let [Packet::Publish(publish)] = &drained(&mut outbox, &LIMITS)[..] else {
            panic!("expected one PUBLISH");
        };
        assert_eq!(publish.properties.message_expiry_interval, Some(50));
    }

    #[test]
    fn offline_sessions_only_keep_qos_1_and_2_messages() {
        let mut session = Session::default();
        session.enqueue(message(QoS::AtMostOnce), Instant::now(), 10);
        session.enqueue(message(QoS::AtLeastOnce), Instant::now(), 10);

        assert_eq!(packet_ids(&drained(&mut session.outbox, &LIMITS)), [1]);
    }
}
