# WireFleet

An open-source, self-hosted IoT platform. Connect your devices, collect telemetry,
and control them from a modern web dashboard — on your own infrastructure.

> **Status:** early development. Nothing here is stable yet.

## Goals

- **Self-hosted first** — runs on your own server, no vendor cloud required.
- **Devices & things** — register devices, define their variables (sensors and actuators), and sync state.
- **Telemetry** — store and visualise time-series data from your devices.
- **Dashboards** — build live dashboards with widgets bound to device variables.
- **Secure by default** — per-device credentials, nothing secret in the repository.

## Tech stack

- Backend: [Laravel for Rust](https://laravel.com/rust/docs) on PostgreSQL
- Frontend: Inertia + React + TypeScript + Tailwind

## Getting started

Requirements: a recent stable Rust toolchain, Node.js 24+, and PostgreSQL.

```sh
cargo run -- key:generate   # creates .env from .env.example with a fresh APP_KEY
# set DATABASE_URL in .env
npm install
cargo run -- migrate
npm run dev                 # web server, queue worker and Vite together
```

Then open `http://localhost:8000` and register. For a test user and a sample device, run
`cargo run -- migrate --seed` instead; [CONTRIBUTING.md](CONTRIBUTING.md) has the details.

## Devices over MQTT

Devices can talk to WireFleet over MQTT 3.1.1 or 5.0 as well as HTTP. WireFleet has its own
broker, built on the reusable [`wirefleet-mqtt`](crates/mqtt) crate, and it runs inside the
application: starting WireFleet (`cargo run`, or the binary in production) serves the dashboard and
accepts devices on port 1883 at once. Console commands and queue workers don't start it.

| | |
| --- | --- |
| Client ID and user name | The device ID |
| Password | The device token |
| Values | Publish a JSON object such as `{"temperature": 21.5}` to `devices/{id}/values`, QoS 0 or 1 |
| Commands | Subscribe to `devices/{id}/commands`. Desired values of read & write variables arrive as JSON such as `{"relay": true}`, and pending ones right after subscribing |

A device may only use its own two topics. MQTT 5.0 devices learn why values were refused from the
PUBACK reason code (`0x99` invalid payload, `0x87` not authorized). The device page shows
ready-to-use Mosquitto, Arduino and Pico W (C SDK) examples.

To try it without hardware, use the Mosquitto clients:

```sh
mosquitto_pub -h localhost -i DEVICE_ID -u DEVICE_ID -P DEVICE_TOKEN \
  -t devices/DEVICE_ID/values -q 1 -m '{"temperature": 21.5}'
```

### TLS and certificates

Plain MQTT is for development. In production, keep it on loopback and give devices the TLS
listener, so the server needs ports 443 (HTTPS, through your proxy) and 8883 open:

```ini
MQTT_SERVER_HOST=127.0.0.1
MQTT_SERVER_TLS_PORT=8883
MQTT_SERVER_TLS_CERT=storage/mqtt/server.pem
MQTT_SERVER_TLS_KEY=storage/mqtt/server.key
```

- The broker offers TLS 1.3 and TLS 1.2 with forward-secret AEAD cipher suites only.
- Prefer an ECDSA P-256 certificate: `ECDHE-ECDSA-AES128-GCM-SHA256` is the lightest suite for
  microcontrollers, and Mbed TLS on the Pico W supports it out of the box.
- The certificate must name the host devices connect to, as a DNS name or an IP address.
- A publicly trusted certificate (such as Let's Encrypt) works with boards whose Wi-Fi module ships
  root certificates, like Arduino's NINA modules. Other devices embed the CA certificate, such as
  ISRG Root X1 or the CA of your lab.
- On the Pico W, set `ALTCP_MBEDTLS_AUTHMODE` to `MBEDTLS_SSL_VERIFY_REQUIRED` and call
  `mbedtls_ssl_set_hostname`; without them, lwIP accepts any certificate.

For a lab, create your own certificate authority and a broker certificate for the names your
devices use. Keep `ca.key` offline and never commit any of these files:

```sh
mkdir -p storage/mqtt && cd storage/mqtt
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 1825 \
  -keyout ca.key -out ca.pem -subj "/CN=WireFleet Lab CA" \
  -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign"
openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes \
  -keyout server.key -out server.csr -subj "/CN=wirefleet.local"
printf "subjectAltName=DNS:wirefleet.local,IP:192.168.1.50\nextendedKeyUsage=serverAuth\n" > server.ext
openssl x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 397 \
  -extfile server.ext -out server.pem
```

### Device certificates

Instead of a token, a device can prove who it is with its own certificate (mutual TLS), the way
Arduino Cloud devices do. WireFleet runs the certificate authority for that:

```sh
cargo run -- mqtt:device-ca     # once: storage/mqtt/device-ca.pem and .key, then set the two lines it prints
```

```ini
MQTT_DEVICE_CA_CERT=storage/mqtt/device-ca.pem
MQTT_DEVICE_CA_KEY=storage/mqtt/device-ca.key
```

Then issue a certificate on the device's page, or from the command line, such as when provisioning
a fleet:

```sh
cargo run -- mqtt:certificate DEVICE_ID --out certs/           # WireFleet generates the key pair
cargo run -- mqtt:certificate DEVICE_ID --csr device.csr --out certs/   # the key stays on the device
```

- The device connects over TLS with its certificate and key, its ID as client ID, and no password.
- Once a device has a certificate, it can't connect over MQTT with its token alone. The token still
  works for the HTTP API.
- The broker knows a device by its certificate's SHA-256 fingerprint: replacing or removing the
  certificate stops the old one at once and closes the device's connection.
- Certificates last five years. Devices that can't tell the date don't check that; the broker
  refuses an expired certificate.
- Keep `device-ca.key` off repositories and backups you share: whoever has it can make devices.

### Firmware updates

Devices update their firmware over the air through their own MQTT connection, with the same TLS
and credentials, so an update needs no other port or protocol. Upload an image on the Firmware page
(the `.bin` of a build, up to 1984 KB), then pick it on a device's page:

1. WireFleet announces the image on `devices/{id}/firmware` with its version, size and SHA-256.
2. The device asks for it one 4 KB chunk at a time on `devices/{id}/firmware/requests` and gets
   each chunk on `devices/{id}/firmware/chunks`. It subscribes to both topics by name, not with a
   wildcard, which would bring back its own requests.
3. It checks the whole image against the SHA-256, then restarts into it.
4. It reports `downloading`, `installing` and the version it runs on `devices/{id}/firmware/status`.
   A device that comes back on its old version failed to update, and the page says so.

A device that's offline gets the announcement when it connects. The Pico 2 W firmware writes the
image into the half of its flash it isn't running from, and the RP2350 boots the new image on
trial: unless the new firmware reaches WireFleet within 16.7 seconds, the chip goes back to the
previous one.

## Templates

A template holds the variables of a kind of device, such as a greenhouse sensor, so every board of a
fleet gets them. Start one from a device you already set up, or add its variables yourself, then
pick it when you add a device. Each device still gets its own ID and token.

- A variable added to a template is added to every device made from it, unless the device already
  has a variable with that key.
- A variable removed from a template, or a deleted template, leaves the devices' variables and
  readings in place.

## Triggers

A trigger alerts by email, by webhook, or both, when a variable's value is above, below or equal to
a value you choose, or when a device sends nothing for some minutes. It alerts once when its
condition starts to hold, and again only after the condition stopped holding in between, so a
device reporting every few seconds doesn't flood anyone.

- A trigger may also alert when its condition stops holding: a value back to normal, or a device
  back online. A paused trigger neither watches nor alerts; resumed, it checks its condition anew.
- Email goes through the configured mailer (`MAIL_MAILER`); with `log`, alerts appear in the logs.
- A webhook receives a JSON `POST` with the event (`trigger.fired` or `trigger.cleared`), the
  trigger, device, variable, value, a title and a link to the device. Pages show only the
  webhook's host, since its URL often holds a secret.
- Alerts go out from the web server in the background, without a queue worker, and aren't retried.

### Verifying webhooks

Each webhook has a signing secret (`wfw_…`), shown to the workspace's owners and admins, and
replaced whenever the webhook's URL changes. Every request carries:

| Header | Value |
| --- | --- |
| `X-WireFleet-Event` | `trigger.fired` or `trigger.cleared` |
| `X-WireFleet-Timestamp` | Unix time of the request, in seconds |
| `X-WireFleet-Signature` | `sha256=` and the hex HMAC-SHA256 of `{timestamp}.{body}`, keyed with the secret |

Compute the signature over the raw body, compare it in constant time, and refuse old timestamps so
a captured request can't be replayed:

```python
import hashlib, hmac, time

def is_from_wirefleet(secret: str, headers, body: bytes) -> bool:
    timestamp = headers["X-WireFleet-Timestamp"]
    expected = "sha256=" + hmac.new(secret.encode(), f"{timestamp}.".encode() + body, hashlib.sha256).hexdigest()
    fresh = abs(time.time() - int(timestamp)) < 300
    return fresh and hmac.compare_digest(expected, headers["X-WireFleet-Signature"])
```

## Schedules

A schedule sets a read & write variable at a time of day, on the days of the week you choose, such
as switching a relay on at 08:00 on weekdays. It works like switching the variable from a
dashboard: the device gets the command right away when it's connected, or when it connects next.

- Times follow the timezone of the browser that created the schedule, daylight saving included.
- The web server checks schedules every minute, so a command goes out within a minute of its time.
- After the server was down, a missed command still goes out when it's less than an hour late.
- A paused schedule sends nothing; resumed, it waits for its next time.

## Readings

Every value a device sends is kept as a reading, which dashboards chart. A device reporting every
10 seconds adds over 8,000 readings a day for each of its variables, so a workspace's owners and
admins can limit how long it keeps them on its Settings page: 7, 30 or 90 days, one or two years,
or forever, the default.

- The web server deletes readings past the limit every hour. Deleted readings can't be recovered.
- Anyone in the workspace can download a variable's readings as CSV from its device's page, oldest
  first, before they're deleted. The file is streamed, so even years of readings don't fill the
  server's memory.
- Text values that start like a spreadsheet formula (`=`, `+`, `-`, `@`) are exported with a
  leading `'`, so opening the file in a spreadsheet doesn't run what a device sent.

## Contributing

Contributions are welcome! Read [CONTRIBUTING.md](CONTRIBUTING.md) for the development setup, the
checks CI runs, and how to propose a change. Everyone taking part follows the
[Code of Conduct](CODE_OF_CONDUCT.md). Notable changes are listed in [CHANGELOG.md](CHANGELOG.md).

## Security

Never commit credentials, API keys, private keys/certificates or MQTT passwords.
Configuration belongs in your local `.env` (ignored by git); `.env.example` only
documents the variable names. See [SECURITY.md](SECURITY.md) for reporting vulnerabilities and
for running WireFleet securely.

## License

WireFleet is open-source software licensed under the [MIT license](LICENSE.md).
