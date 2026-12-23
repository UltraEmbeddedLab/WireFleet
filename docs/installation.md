# Installation

> WireFleet is in early development. Expect breaking changes between versions, and keep backups of
> your database before you upgrade.

## Requirements

- Rust (stable, at least the `rust-version` in [`Cargo.toml`](../Cargo.toml))
- Node.js 24 or newer, to build the dashboard
- PostgreSQL

## Running WireFleet locally

```sh
git clone https://github.com/UltraEmbeddedLab/WireFleet.git
cd WireFleet
cargo run -- key:generate   # creates .env from .env.example with a fresh APP_KEY
# set DATABASE_URL in .env
npm install
cargo run -- migrate
npm run dev                 # web server, queue worker and Vite together
```

Open `http://localhost:8000` and register. The first account gets its own workspace, where you add
devices. To start with a test user (`test@example.com`, password `password`) and a sample device,
run `cargo run -- migrate --seed` instead of `migrate`.

Starting WireFleet also starts its MQTT broker on port 1883, inside the same process. Console
commands and queue workers don't start it.

## Running WireFleet on a server

WireFleet is one binary that serves the dashboard, the HTTP device API and the MQTT broker.

```sh
npm ci && npm run build
cargo build --release
./target/release/WireFleet migrate --force
./target/release/WireFleet          # HTTP on 127.0.0.1:8000, MQTT on 1883 and 8883
```

- Put WireFleet behind a reverse proxy that serves HTTPS, and set `APP_URL` to its public URL.
- Set `REGISTRATION_OPEN=false` unless everyone who reaches the server may create an account.
- Set `APP_ENV=production` and `APP_DEBUG=false`, and keep `.env` readable by WireFleet's user only.
- Run a single WireFleet process: live updates and the MQTT broker live in that process.
- Give devices the TLS listener on port 8883 and keep plain MQTT on `127.0.0.1` (the default). See
  [MQTT over TLS and device certificates](mqtt-tls.md).
- Back up the database and the `storage/` folder, which holds uploaded firmware and, unless you
  keep them elsewhere, your MQTT keys.

## Configuration

WireFleet reads its settings from `.env`. Besides Laravel for Rust's own settings (database, mail,
sessions, logging), these are WireFleet's:

| Variable | Default | What it does |
| --- | --- | --- |
| `MQTT_SERVER_HOST` | `127.0.0.1` | Where the broker accepts plain MQTT. Use `0.0.0.0` only on a trusted network: tokens travel in the clear. |
| `MQTT_SERVER_PORT` | `1883` | Port of plain MQTT. |
| `MQTT_SERVER_TLS_HOST` | `0.0.0.0` | Where the broker accepts MQTT over TLS. |
| `MQTT_SERVER_TLS_PORT` | `8883` | Port of MQTT over TLS. |
| `MQTT_SERVER_TLS_CERT`, `MQTT_SERVER_TLS_KEY` | | The broker's certificate chain and key (PEM). The TLS listener starts once both are set. |
| `MQTT_DEVICE_CA_CERT`, `MQTT_DEVICE_CA_KEY` | | The authority that issues device certificates, created with `mqtt:device-ca`. |
| `MQTT_MAX_CONNECTIONS_PER_IP` | `100` | Connections one IP address may have open. Raise it when more devices share one public address, such as behind a NAT router. |
| `WEBHOOK_ALLOW_PRIVATE` | `false` | Lets trigger webhooks reach loopback and private addresses, such as a home automation server on your network. Leave it off when people you don't trust can sign up. |
| `REGISTRATION_OPEN` | `true` | Whether everyone may create an account. With `false`, only people with an [invitation](workspaces.md#members) may, and whoever creates the first account. |
| `MAIL_MAILER` | `log` | How trigger alerts, invitations and password resets are sent. With `log`, emails appear in the logs. |
