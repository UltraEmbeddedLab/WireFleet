<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.svg">
    <img src="docs/images/logo-light.svg" width="360" alt="WireFleet">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/UltraEmbeddedLab/WireFleet/actions/workflows/ci.yml"><img src="https://github.com/UltraEmbeddedLab/WireFleet/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE.md"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/status-work%20in%20progress-orange.svg" alt="Work in progress">
  <img src="https://img.shields.io/badge/MQTT-3.1.1%20%7C%205.0-660066.svg" alt="MQTT 3.1.1 and 5.0">
  <a href="https://x.com/gewaldbogdy"><img src="https://img.shields.io/badge/follow-%40gewaldbogdy-000000.svg?logo=x&logoColor=white" alt="Follow @gewaldbogdy on X"></a>
</p>

## About WireFleet

WireFleet is an open-source, self-hosted IoT platform. Connect your devices, collect their
telemetry, and control them from a live web dashboard, on your own infrastructure and without a
vendor cloud.

WireFleet runs as a single binary: the dashboard, the HTTP device API and its own MQTT broker start
together, backed by PostgreSQL.

- **Devices and variables:** sensors and actuators with per-device tokens or certificates.
- **HTTP and MQTT:** devices report over a simple HTTP API or MQTT 3.1.1 and 5.0, with TLS and
  mutual TLS, and send what they measured offline later.
- **Live dashboards:** values, charts, meters, switches and inputs that update as devices report, and
  a link to show a dashboard to anyone.
- **Commands:** switch a relay from the dashboard, and the device gets it right away.
- **Triggers and alarms:** email and signed webhook alerts when a value crosses a threshold or a
  device goes offline, sent again until they arrive, with a history of alarms to acknowledge.
- **Schedules:** set variables at a time of day, on the days you choose.
- **Fleets:** device templates with variables and triggers, and firmware updates over the air with rollback on the Pico 2 W.
- **Assistant:** ask about your devices in plain language, with the AI provider of your choice or a
  local model; commands it prepares wait for your approval.
- **Teams:** workspaces with owners, admins and members, invitations by email, and an audit log of who
  changed what.
- **Your data:** charts over an hour to 90 days, a retention period of your choice, and CSV export.

> [!WARNING]
> WireFleet is a **work in progress**. It works and is tested, but expect rough edges and breaking
> changes until 1.0. Feedback, bug reports and ideas are very welcome.

Follow [@gewaldbogdy](https://x.com/gewaldbogdy) on X for updates and new releases.

## Getting started

You need Rust, Node.js 24+ and PostgreSQL.

```sh
git clone https://github.com/UltraEmbeddedLab/WireFleet.git
cd WireFleet
cargo run -- key:generate   # creates .env with a fresh APP_KEY; then set DATABASE_URL in it
npm install
cargo run -- migrate --seed # a test user and a sample device, whose token it prints
npm run dev
```

Open `http://localhost:8000`, log in as `test@example.com` with the password `password`, and send
a value as the sample device:

```sh
mosquitto_pub -h localhost -i DEVICE_ID -u DEVICE_ID -P DEVICE_TOKEN \
  -t devices/DEVICE_ID/values -q 1 -m '{"temperature": 21.5}'
```

## Documentation

- [Installation and configuration](docs/installation.md)
- [Devices, HTTP API and MQTT](docs/devices.md)
- [API for programs](docs/api.md)
- [MQTT over TLS and device certificates](docs/mqtt-tls.md)
- [Firmware updates](docs/firmware-updates.md)
- [Triggers, alarms and schedules](docs/automations.md)
- [Workspaces, members and the audit log](docs/workspaces.md)
- [The assistant](docs/assistant.md)
- [The `wirefleet-mqtt` crate](crates/mqtt/README.md), a broker and client you can use on its own

WireFleet is built with [Laravel for Rust](https://laravel.com/rust/docs), Inertia, React and
Tailwind CSS.

## Contributing

Thank you for considering contributing to WireFleet! Read the [contribution guide](CONTRIBUTING.md)
to set up a development environment and learn how to propose a change. Notable changes are listed
in the [changelog](CHANGELOG.md).

## Code of Conduct

To keep WireFleet welcoming to everyone, please review and follow the
[Code of Conduct](CODE_OF_CONDUCT.md).

## Security Vulnerabilities

If you discover a security vulnerability in WireFleet, please report it privately as described in
the [security policy](SECURITY.md), and not in a public issue.

## License

WireFleet is open-source software licensed under the [MIT license](LICENSE.md).
