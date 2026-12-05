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
    pub(crate) expiry: Duration,
    pub(crate) subscriptions: HashMap<String, Subscriber>,
    pub(crate) outbox: Outbox,
    /// Incoming QoS 2 messages that were delivered and wait for PUBREL.
    pub(crate) awaiting_release: HashSet<u16>,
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

#[expect(
    clippy::large_enum_variant,
    reason = "most entries wait for PUBACK or PUBREC with their message"
)]
enum Inflight {
    /// Sent and waiting for PUBACK (QoS 1) or PUBREC (QoS 2).
    Published(Publish),
    /// PUBREL sent and waiting for PUBCOMP.
    Released(u16),
}

impl Inflight {
    fn packet_id(&self) -> u16 {
        match self {
            Inflight::Published(publish) => publish.packet_id,
            Inflight::Released(packet_id) => *packet_id,
        }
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

    /// Encodes queued messages into `out` while the client's receive maximum allows.
    ///
    /// Expired messages are dropped, and so are messages larger than the client accepts, which
    /// then count as delivered [MQTT-3.1.2-25].
    pub(crate) fn drain(&mut self, out: &mut BytesMut, limits: &Limits) {
        while let Some(queued) = self.queue.front() {
            if queued.publish.qos != QoS::AtMostOnce && self.inflight.len() >= limits.receive_maximum {
                break;
            }
            let Some(Queued { mut publish, queued_at }) = self.queue.pop_front() else {
                break;
            };
            if !refresh_expiry(&mut publish, queued_at) {
                continue;
            }

            let unacknowledged = if publish.qos == QoS::AtMostOnce {
                None
            } else {
                publish.packet_id = self.next_packet_id();
                Some(publish.clone())
            };
            let start = out.len();
            let encoded = Packet::Publish(publish).encode(limits.version, out);
            if encoded.is_err() || out.len() - start > limits.maximum_packet_size {
                out.truncate(start);
                continue;
            }
            if let Some(publish) = unacknowledged {
                self.inflight.push_back(Inflight::Published(publish));
            }
        }
    }

    /// Encodes every unacknowledged PUBLISH (as a duplicate) and PUBREL again, for a client that
    /// resumed its session [MQTT-4.4.0-1].
    pub(crate) fn resend(&self, out: &mut BytesMut, version: ProtocolVersion) {
        for inflight in &self.inflight {
            let packet = match inflight {
                Inflight::Published(publish) => Packet::Publish(Publish {
                    dup: true,
                    ..publish.clone()
                }),
                Inflight::Released(packet_id) => Packet::PubRel(Ack::new(*packet_id)),
            };
            let start = out.len();
            if packet.encode(version, out).is_err() {
                out.truncate(start);
            }
        }
    }

    /// PUBACK ends a QoS 1 delivery.
    pub(crate) fn acknowledge(&mut self, packet_id: u16) -> bool {
        self.remove(|inflight| {
            matches!(inflight, Inflight::Published(publish) if publish.packet_id == packet_id && publish.qos == QoS::AtLeastOnce)
        })
    }

    /// PUBREC moves a QoS 2 delivery to its second half.
    pub(crate) fn release(&mut self, packet_id: u16) -> bool {
        let delivery = self.inflight.iter_mut().find(|inflight| {
            matches!(inflight, Inflight::Published(publish) if publish.packet_id == packet_id && publish.qos == QoS::ExactlyOnce)
        });
        match delivery {
            Some(delivery) => {
                *delivery = Inflight::Released(packet_id);
                true
            }
            None => false,
        }
    }

    /// PUBCOMP, or a PUBREC with an error reason, ends a QoS 2 delivery.
    pub(crate) fn complete(&mut self, packet_id: u16) -> bool {
        self.remove(|inflight| inflight.packet_id() == packet_id)
    }

    fn remove(&mut self, predicate: impl Fn(&Inflight) -> bool) -> bool {
        match self.inflight.iter().position(predicate) {
            Some(index) => {
                self.inflight.remove(index);
                true
            }
            None => false,
        }
    }

    fn next_packet_id(&mut self) -> u16 {
        loop {
            self.last_packet_id = self.last_packet_id.wrapping_add(1).max(1);
            if !self
                .inflight
                .iter()
                .any(|inflight| inflight.packet_id() == self.last_packet_id)
            {
                return self.last_packet_id;
            }
        }
    }
}

/// Lowers the Message Expiry Interval by the time the message waited, or returns `false` once it
/// expired [MQTT-3.3.2-6].
fn refresh_expiry(publish: &mut Publish, since: Instant) -> bool {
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
        decode_all(out)
    }

    fn decode_all(mut out: BytesMut) -> Vec<Packet> {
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

    #[test]
    fn stops_at_the_receive_maximum_until_acknowledged() {
        let mut outbox = Outbox::default();
        for _ in 0..3 {
            outbox.push(message(QoS::AtLeastOnce), Instant::now(), 10);
        }

        assert_eq!(packet_ids(&drained(&mut outbox, &LIMITS)), [1, 2]);
        assert!(drained(&mut outbox, &LIMITS).is_empty());

        assert!(outbox.acknowledge(1));
        assert!(!outbox.acknowledge(1));
        assert_eq!(packet_ids(&drained(&mut outbox, &LIMITS)), [3]);
    }

    #[test]
    fn qos_0_messages_do_not_wait_for_the_receive_maximum() {
        let mut outbox = Outbox::default();
        outbox.push(message(QoS::AtLeastOnce), Instant::now(), 10);
        outbox.push(message(QoS::AtLeastOnce), Instant::now(), 10);
        outbox.push(message(QoS::AtMostOnce), Instant::now(), 10);

        assert_eq!(packet_ids(&drained(&mut outbox, &LIMITS)), [1, 2, 0]);
    }

    #[test]
    fn exactly_once_deliveries_go_through_release_and_completion() {
        let mut outbox = Outbox::default();
        outbox.push(message(QoS::ExactlyOnce), Instant::now(), 10);
        drained(&mut outbox, &LIMITS);

        assert!(!outbox.acknowledge(1));
        assert!(outbox.release(1));
        assert!(!outbox.release(1));

        let mut out = BytesMut::new();
        outbox.resend(&mut out, ProtocolVersion::V5);
        assert_eq!(decode_all(out), [Packet::PubRel(Ack::new(1))]);

        assert!(outbox.complete(1));
        assert!(!outbox.complete(1));
    }

    #[test]
    fn resends_unacknowledged_messages_as_duplicates() {
        let mut outbox = Outbox::default();
        outbox.push(message(QoS::AtLeastOnce), Instant::now(), 10);
        drained(&mut outbox, &LIMITS);

        let mut out = BytesMut::new();
        outbox.resend(&mut out, ProtocolVersion::V5);

        let [Packet::Publish(publish)] = &decode_all(out)[..] else {
            panic!("expected one PUBLISH");
        };
        assert!(publish.dup);
        assert_eq!(publish.packet_id, 1);
    }

    #[test]
    fn packet_ids_skip_ids_still_in_flight() {
        let mut outbox = Outbox {
            last_packet_id: u16::MAX - 1,
            ..Outbox::default()
        };
        for _ in 0..3 {
            outbox.push(message(QoS::AtLeastOnce), Instant::now(), 10);
        }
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
        outbox.push(
            Publish {
                qos: QoS::AtLeastOnce,
                ..Publish::new("a/b", vec![0; 2048])
            },
            Instant::now(),
            10,
        );
        outbox.push(message(QoS::AtLeastOnce), Instant::now(), 10);

        let packets = drained(&mut outbox, &LIMITS);

        assert_eq!(packets.len(), 1);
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
