# Changelog

All notable changes to WireFleet are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and WireFleet
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Until 1.0, minor versions may
contain breaking changes; they are listed under **Changed** or **Removed** with upgrade notes.

## [Unreleased]

### Added

- **Create and delete workspaces:** any user can create more workspaces from the overview or the
  sidebar, and becomes their owner. Owners can delete a workspace from its settings by typing its
  name; its devices are disconnected and firmware images no other workspace uses are removed.
- **Members:** a Members page lists who is in a workspace. Owners and admins add people who
  have an account by email, change roles and remove members; admins can't make or touch owners.
  Anyone can leave, and a workspace always keeps at least one owner.
- **Assistant:** ask about a workspace's devices, their history, alarms and automations in plain language.
  It can prepare commands, which are sent only once an owner or admin approves them. It is off
  until the server has an AI provider (`AI_PROVIDER`, with a local Ollama model as an option) and
  the workspace turns it on in its settings. See [docs/assistant.md](docs/assistant.md).
- **History:** every variable has a history page with its average, lowest and highest value, a
  chart and its latest readings, over 1 hour, 24 hours, 7, 30 or 90 days. Dashboard charts choose
  among the same periods, and the CSV export can be limited to one.
- **Alarms:** every time a trigger's condition holds is now an alarm with its own history: the value
  that raised it, how long it lasted, and whether its alerts arrived. Owners and admins acknowledge
  the ones they take care of, and the navigation counts the rest. Triggers have a severity, may wait
  until their condition held for some minutes, and may keep an alarm until the value is clearly back
  to normal, so values around a limit don't raise one alarm after another. A trigger no longer needs
  an email address or webhook. See [docs/automations.md](docs/automations.md#alarms).
- **Find devices:** the list of devices searches by name or ID, filters by tag and by online or
  offline, and has pages. Owners and admins give devices tags, which the assistant knows too.
- **API for programs:** owners and admins create API keys that let programs read devices, histories
  and alarms, send commands, or manage devices, each within one workspace. See
  [docs/api.md](docs/api.md).
- **Values measured earlier:** a device that was offline sends its measurements afterwards, up to 500
  at once with their times, over HTTP or MQTT. They complete the charts, raise the alarms they would
  have on time, and may be sent twice without being stored twice. See
  [docs/devices.md](docs/devices.md#sending-values-measured-earlier).
- **Edit dashboards:** rename a dashboard, change what its widgets show, and move them around.
- **Triggers on templates:** a template's triggers are added to every device made from it, and changed or
  removed on all of them at once. See [docs/devices.md](docs/devices.md#templates).
- **Shared dashboards:** a link shows a dashboard to anyone, without an account and without controls.
  See [docs/workspaces.md](docs/workspaces.md#sharing-a-dashboard).
- **Invitations:** adding someone without an account to a workspace emails them a link to create one
  and join. `REGISTRATION_OPEN=false` lets only invited people register. See
  [docs/workspaces.md](docs/workspaces.md#members).
- **Firmware rollouts:** update every device, or those with a tag, a few at a time. One device goes
  first, and the rollout pauses when too many fail. See
  [docs/firmware-updates.md](docs/firmware-updates.md#rollouts).
- **Audit log:** owners and admins see who changed what in their workspace over the past year, and who
  sent which command, also through the assistant. See [docs/workspaces.md](docs/workspaces.md#audit-log).

### Changed

- The start page introduces WireFleet instead of showing the framework's demo. Pages have titles, error
  pages say what to do next, and the navigation on phones works with a keyboard and screen readers.
- Alerts are stored before they're sent and tried again for over eight hours, so neither a restart
  nor a mail server or webhook that is down loses them. Webhooks get an `X-WireFleet-Delivery`
  header with an ID that stays the same when an alert is sent again, and the alarm in their body.
- Charts draw every reading of their period: the average, over a band from the lowest to the
  highest value. Before, they silently showed only the newest 500 readings of the last 24 hours.
  The line now breaks where a device sent nothing.
- Dashboards refresh only when one of their own devices reports, charts at most every 10 seconds,
  and not while their tab is in the background.
- Triggers email someone only while they're still a member of the workspace, so people who
  left or were removed stop getting its alerts.
- Logging out ends only the current device's login. Other devices where someone chose "Remember
  me" stay logged in; resetting the password still logs them out.
- Too many logins for one account show how long to wait on the login form. Each address may send
  20 logins a minute, now counting successful ones too.
- Upgraded to Laravel for Rust 0.5. People who chose "Remember me" before have to log in again
  once their session expires.

### Fixed

- A command is forgotten once the device reports its value. Before, it was sent again after the
  value changed on the device itself, such as with a button, which could switch a relay back.
- Number commands no longer wait forever when the device writes the number differently, such as
  `21` for `21.0`, or `21.299999` for `21.3`.
- Values published over MQTT that WireFleet can't store, such as while its database is down, are no
  longer acknowledged, so devices send them again instead of losing them.
- A device's status turns to offline on an open page, even when nothing else changes.
- The copy buttons also work when WireFleet runs without HTTPS.
- Password reset emails are sent by the web server. Before, they were never sent on a server that
  ran only WireFleet, without a queue worker.
- Removing a firmware no longer leaves devices that waited for it shown as updating.
- A device's new token or certificate stays on the page when the device reports values meanwhile.
- Restarting WireFleet no longer alerts that devices are offline before they had time to report
  again.
- A problem with one trigger, such as a server error while it alerts, no longer keeps the device's
  other triggers from being checked.
- Text values with a NUL character are refused instead of causing a server error.
- Float values beyond ±1e300 are refused. The database couldn't return the largest ones, which broke
  every page that shows the device.

## [0.1.0] - 2026-12-09

The first public version of WireFleet. It's a work in progress: it works and is tested, but expect
rough edges and breaking changes until 1.0.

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
- Documentation in `docs/`: installation, devices, MQTT over TLS, firmware updates, triggers and
  schedules.
- CI: formatting, Clippy, tests on PostgreSQL, frontend checks, secret scanning, and dependency
  audits for Rust and npm.

### Security

- Trigger webhooks only reach public addresses and don't follow redirects, unless
  `WEBHOOK_ALLOW_PRIVATE` allows private networks.
- Trigger emails go only to members of the workspace, and a trigger sends at most 20 alerts an hour.
- Plain MQTT listens on `127.0.0.1` by default; devices on other machines use TLS.
- The MQTT broker limits connections per IP address (`MQTT_MAX_CONNECTIONS_PER_IP`), gives new
  connections one deadline for TLS and CONNECT, times out slow authentication, caps the filters of
  one SUBSCRIBE, and closes idle MQTT 3.1.1 clients too.
- Devices may publish 120 value messages a minute over MQTT, like over HTTP, and can't publish
  retained messages.
- A device with a certificate can no longer use its token for the HTTP API.
- Registration, password resets and logins from one address are rate limited.
- On Linux and macOS, private keys written by `mqtt:device-ca` and `mqtt:certificate` are readable
  by their owner only.

[Unreleased]: https://github.com/UltraEmbeddedLab/WireFleet/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/UltraEmbeddedLab/WireFleet/releases/tag/v0.1.0
