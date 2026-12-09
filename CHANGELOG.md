# Changelog

All notable changes to WireFleet are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and WireFleet
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Until 1.0, minor versions may
contain breaking changes; they are listed under **Changed** or **Removed** with upgrade notes.

## [Unreleased]

The first public version of WireFleet.

### Added

- **Accounts and workspaces:** registration, login, password reset, and a personal workspace for
  every new user. Workspaces have members with the owner, admin and member roles.
- **Devices and variables:** devices with per-device tokens, and variables that are read only
  (sensors) or read & write (actuators), typed as boolean, integer, float or text. Owners
  and admins can rename devices, edit variables, replace tokens and delete devices.
- **HTTP device API:** devices send values to `POST /api/v1/values` and read their pending
  commands from `GET /api/v1/values`, authenticated with their token and rate limited.
- **MQTT broker:** a built-in MQTT 3.1.1 and 5.0 broker, the [`wirefleet-mqtt`](crates/mqtt)
  crate, that runs inside the web server. Devices publish to `devices/{id}/values` and receive
  commands on `devices/{id}/commands`, and may only use their own topics.
- **TLS and device certificates:** a TLS listener (TLS 1.3 and 1.2) and mutual TLS with
  per-device certificates issued by WireFleet's own device CA, from the device page or with
  `mqtt:device-ca` and `mqtt:certificate`.
- **Dashboards:** dashboards with widgets bound to variables (value, chart, meter, status, switch
  and input), updated live through server-sent events.
- **Commands:** switching a read & write variable from a dashboard sends its desired value to the
  device right away, or as soon as it connects.
- **Triggers:** email and signed webhook alerts when a value is above, below or equal to a
  threshold, or when a device goes offline, with optional alerts when the condition clears.
- **Schedules:** set a variable at a time of day on chosen weekdays, in the creator's timezone.
- **Templates:** device templates that give every device of a fleet the same variables.
- **Firmware updates:** over-the-air updates through the device's MQTT connection, in 4 KB chunks
  checked with SHA-256, with rollback on the Raspberry Pi Pico 2 W.
- **Readings retention and export:** a per-workspace retention period and streamed CSV export
  with spreadsheet formula escaping.
- Contribution guide, code of conduct, security policy, issue and pull request templates.
- CI: formatting, Clippy, tests on PostgreSQL, frontend checks, secret scanning, and dependency
  audits for Rust and npm.

### Changed

- Upgraded Laravel for Rust to 0.3, which replaces `sqlx` with its own database drivers.

[Unreleased]: https://github.com/UltraEmbeddedLab/WireFleet/commits/main
