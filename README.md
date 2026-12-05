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
cp .env.example .env      # then fill in your local values
npm install
cargo run -- migrate
cargo run -- serve
npm run dev               # in a second terminal
```

## Development

```sh
cargo test
cargo clippy --all-targets
cargo fmt
npm run types:check
npm run check
```

## Security

Never commit credentials, API keys, private keys/certificates or MQTT passwords.
Configuration belongs in your local `.env` (ignored by git); `.env.example` only
documents the variable names. See [SECURITY.md](SECURITY.md) for reporting vulnerabilities.

## License

WireFleet is open-source software licensed under the [MIT license](LICENSE.md).
