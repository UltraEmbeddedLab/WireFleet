# Contributing to WireFleet

Thanks for your interest in WireFleet! Bug reports, ideas, documentation fixes and code are all
welcome. WireFleet is in early development, so for anything bigger than a small fix, please open an
issue first and describe what you'd like to change. That saves you from writing code that goes in
a different direction than the project.

By taking part, you agree to follow our [Code of Conduct](CODE_OF_CONDUCT.md).

## Reporting bugs and security issues

- **Security problems:** please don't open a public issue. Follow [SECURITY.md](SECURITY.md).
- **Bugs:** open an issue with the steps to reproduce, what you expected, what happened, and your
  versions (WireFleet commit, OS, PostgreSQL, and the device or MQTT client if it's involved).

## Setting up a development environment

You need:

- Rust (stable, at least the `rust-version` in [`Cargo.toml`](Cargo.toml))
- Node.js 24 or newer
- PostgreSQL

```sh
git clone https://github.com/UltraEmbeddedLab/WireFleet.git
cd WireFleet
cargo run -- key:generate        # creates .env from .env.example with a fresh APP_KEY
# edit DATABASE_URL in .env to point at your PostgreSQL database
npm install
cargo run -- migrate --seed      # the seeders add a test user and a sample device
npm run dev                      # web server, queue worker and Vite together
```

Open `http://localhost:8000` and log in as `test@example.com` with the password `password`. The
seeders print the sample device's token. These accounts are for development only; never seed a
production database.

The MQTT broker starts with the web server on port 1883. See
[docs/mqtt-tls.md](docs/mqtt-tls.md) for TLS and device certificates.

## Project layout

| Path | What's there |
| --- | --- |
| `src/app.rs` | Application setup: routes, middleware, schedules, errors |
| `src/routes/` | Web and API routes |
| `src/http/handlers/` | Request handlers, one module per resource |
| `src/models/` | Models with their factories and policies |
| `src/mqtt/` | WireFleet's side of MQTT: device login, topics, firmware transfer |
| `crates/mqtt/` | The reusable MQTT broker and client (`wirefleet-mqtt`) |
| `database/migrations/` | Database migrations |
| `resources/js/pages/` | Inertia React pages |
| `tests/` | Feature tests |

WireFleet is built on [Laravel for Rust](https://laravel.com/rust/docs). Its documentation for
the installed version is in `~/.cargo/registry/src/*/laravel-rust-*/docs/`; please follow the
framework's conventions rather than patterns from other frameworks. If you work with an AI coding
agent, [`AGENTS.md`](AGENTS.md) and `.agents/skills/` describe the project's conventions for it.

## Making changes

- Keep handlers resource-oriented (`index`, `show`, `create`, `store`, `edit`, `update`,
  `destroy`). An action that doesn't fit gets its own small sub-resource handler.
- Check every new route for authorization: a user must only see and change what belongs to their
  workspaces, with the right role.
- Write feature tests for behavior changes (`tests/`). Bug fixes should come with a test that
  failed before the fix.
- Never commit secrets: `.env`, tokens, private keys or certificates. CI scans every push.
- Update the documentation in `docs/` when you change what users or devices see, and add a line to the
  `Unreleased` section of [CHANGELOG.md](CHANGELOG.md).

Before you open a pull request, run the same checks as CI:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
npm run types:check
npm run check
npm run build
```

Tests need a PostgreSQL server; they use `DATABASE_URL` from your `.env` and create their own
databases, so they don't touch your development data.

## Pull requests

- One topic per pull request, with a short description of what changes and why.
- Commit messages are short, lowercase and imperative, such as `add device templates flow` or
  `fix schedule catch-up after restart`.
- A maintainer reviews every pull request before it's merged. Be patient; this is a small project.

By contributing, you agree that your contributions are licensed under the project's
[MIT license](LICENSE.md).
