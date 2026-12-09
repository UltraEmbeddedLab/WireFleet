# Security Policy

WireFleet is in early development; only the latest commit on `main` receives security fixes.

## Reporting a vulnerability

Please **do not open a public issue** for security problems. Instead, report them privately via
GitHub's [private vulnerability reporting](https://github.com/UltraEmbeddedLab/WireFleet/security/advisories/new)
for this repository. Include:

- what an attacker can do, and what they need first (an account, a device token, network access);
- steps or a script to reproduce it;
- the commit you tested.

You can expect an initial response within a few days. We'll keep you updated while we work on a
fix, and credit you in the advisory and the changelog unless you'd rather stay anonymous.

## Scope

In scope is everything in this repository: the web application, the HTTP device API, the MQTT
broker and the [`wirefleet-mqtt`](crates/mqtt) crate, and over-the-air firmware updates.

Out of scope: vulnerabilities in dependencies that WireFleet doesn't expose (report those
upstream), denial of service through sheer traffic volume, and issues that need an attacker to
already control the server or its `.env`.

## Running WireFleet securely

- Serve the web application over HTTPS only, behind a reverse proxy, with `APP_DEBUG=false` and
  `APP_ENV=production`.
- Keep plain MQTT (port 1883) on `127.0.0.1` and give devices the TLS listener (port 8883). Device
  tokens travel in the clear over plain MQTT.
- Keep `APP_KEY`, the device CA key (`MQTT_DEVICE_CA_KEY`) and the broker's TLS key out of
  repositories and shared backups. Whoever has the device CA key can create devices.
- Trigger webhooks are sent from the server. If WireFleet runs in a network with services that
  shouldn't be reachable from it, see `WEBHOOK_ALLOW_PRIVATE` in `.env.example`.
