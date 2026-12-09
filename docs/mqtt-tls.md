# MQTT over TLS and device certificates

Plain MQTT is for development: it listens on `127.0.0.1` by default, and tokens travel in the
clear. In production, give devices the TLS listener, so the server needs ports 443 (HTTPS, through
your proxy) and 8883 open:

```ini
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

## A certificate authority for your lab

Create your own certificate authority and a broker certificate for the names your devices use.
Keep `ca.key` offline and never commit any of these files:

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

## Device certificates

Instead of a token, a device can prove who it is with its own certificate (mutual TLS).
WireFleet runs the certificate authority for that:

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
cargo run -- mqtt:certificate DEVICE_ID --out certs/                    # WireFleet generates the key pair
cargo run -- mqtt:certificate DEVICE_ID --csr device.csr --out certs/   # the key stays on the device
```

- The device connects over TLS with its certificate and key, its ID as client ID, and no password.
- Once a device has a certificate, its token no longer works, neither over MQTT nor for the HTTP
  API.
- The broker knows a device by its certificate's SHA-256 fingerprint: replacing or removing the
  certificate stops the old one at once and closes the device's connection.
- Certificates last five years. Devices that can't tell the date don't check that; the broker
  refuses an expired certificate.
- On Linux and macOS, the commands write private keys readable by their owner only. Keep
  `device-ca.key` off repositories and backups you share: whoever has it can make devices.
