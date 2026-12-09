# wirefleet-mqtt

MQTT 3.1.1 and 5.0 for Tokio, written from the OASIS specifications without other MQTT crates:

- `packet`: every control packet of both versions, with the validation the specifications require
- `topic`: topic name and filter rules and matching, `$` topics included
- `broker`: an in-memory broker for plain TCP and TLS listeners
- `client`: an async client
- `tls`: rustls configurations for both, including mutual TLS

It does not depend on WireFleet and can be used by any Tokio application.

## Broker

An application decides who may connect, publish and subscribe through a `Handler`. It also
receives every message before the broker routes it:

```rust
use tokio::net::TcpListener;
use wirefleet_mqtt::broker::{Broker, ClientInfo, Config, ConnectRequest, Handler};
use wirefleet_mqtt::packet::{Publish, ReasonCode};

struct Devices;

impl Handler for Devices {
    async fn authenticate(&self, request: &ConnectRequest<'_>) -> Result<(), ReasonCode> {
        match (request.username, request.password) {
            (Some(user), Some(b"secret")) if user == request.client_id => Ok(()),
            _ => Err(ReasonCode::BadUserNameOrPassword),
        }
    }

    fn can_publish(&self, client: &ClientInfo, topic: &str) -> bool {
        topic.starts_with(&format!("devices/{}/", client.id))
    }

    async fn published(&self, client: &ClientInfo, publish: &Publish) -> Result<(), ReasonCode> {
        // Store the message, or refuse it with a reason MQTT 5.0 clients receive...
        Ok(())
    }
}

let broker = Broker::new(Config::default(), Devices);
broker.serve(TcpListener::bind("0.0.0.0:1883").await?).await;
```

`serve_tls` takes a `tls::server_config(..)` instead, and `Broker::publish` sends messages as the
application, `disconnect` closes one client and ends its session (such as after its credentials were
revoked), and `shutdown` disconnects every client and makes `serve` return.

The broker supports QoS 0, 1 and 2, retained messages, wills with MQTT 5.0 will delays, persistent
sessions with session expiry, keep alive, subscription options and identifiers, overlapping
subscriptions, topic aliases from clients, message expiry, flow control through receive maximum,
maximum packet size, and session takeover. `Config` limits connections (in total and per IP
address), packet sizes, inflight and queued messages, subscriptions per client, retained messages
and session lifetimes, and closes clients that stall the connection.

Against floods, a connection has `connect_timeout` for the TLS handshake and CONNECT together, and
again for `Handler::authenticate`; packets before CONNECT completes may not exceed 64 KiB. A
SUBSCRIBE or UNSUBSCRIBE with more than `max_subscriptions` filters closes the connection
(`Quota exceeded` for MQTT 5.0 clients), and filters repeated in one SUBSCRIBE are subscribed and
passed to `Handler::subscribed` once. `max_keep_alive` caps the keep alive of every client, MQTT
3.1.1 included (keep alive 0 means the cap), and a client silent for 1.5 times it is closed. The
defaults leave `max_connections_per_ip` at 100 and `max_keep_alive` unset. Turning off
`retain_available` refuses retained messages and wills, for brokers whose clients have no use for
them.

It does not support shared subscriptions (announced to MQTT 5.0 clients), enhanced
authentication, MQTT 3.1, or keeping sessions across broker restarts.

## Client

```rust
use wirefleet_mqtt::client::{Client, Event};
use wirefleet_mqtt::packet::{Connect, ProtocolVersion, Publish, QoS, Subscription};

let (client, mut events) = Client::connect_tcp("localhost:1883", Connect::new(ProtocolVersion::V5, "sensor")).await?;
client.subscribe([Subscription::new("commands/#", QoS::AtLeastOnce)]).await?;
client.publish(Publish { qos: QoS::AtLeastOnce, ..Publish::new("values", "21.5") }).await?;

while let Some(Event::Message(message)) = events.next().await {
    // ...
}
```

The client tracks QoS 1 and 2 flows per connection and does not reconnect by itself.

## TLS

`tls::ClientAuth` decides whether clients present certificates: not at all, optionally (the
handler finds a verified chain in `ConnectRequest::peer_certificates` and decides about clients
without one), or always (mutual TLS).

Only TLS 1.3 and TLS 1.2 with forward-secret AEAD cipher suites are offered. The crate uses the
process-wide rustls crypto provider when the application installed one, such as aws-lc-rs for
post-quantum key exchange, and `ring` otherwise.

## Testing

```sh
cargo test -p wirefleet-mqtt
```

The client tests can also run against another broker:

```sh
docker run --rm -p 1884:1883 eclipse-mosquitto:2 mosquitto -c /mosquitto-no-auth.conf
MQTT_INTEROP_BROKER=127.0.0.1:1884 cargo test -p wirefleet-mqtt --test client -- --ignored
```

The [Eclipse Paho interoperability tests](https://github.com/eclipse/paho.mqtt.testing) exercise a
broker from outside. Start `cargo run -p wirefleet-mqtt --example broker` and run its
`client_test.py` and `client_test5.py` against port 1883.
