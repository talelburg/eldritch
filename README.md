# Eldritch

Digital simulator for the Arkham Horror Living Card Game. Lets a small group play through campaigns and scenarios in the browser, with a full rules engine that knows the cards.

> **Unofficial fan tool. Not affiliated with Fantasy Flight Games or Asmodee. Arkham Horror is a trademark of Fantasy Flight Games.**

## Status

In development. The Gathering is playable by one to four investigators with the five Core Set investigators, solo or with friends on a hosted server ([`docs/deploy.md`](docs/deploy.md)). Campaign play and deck import come next; [`docs/phases/`](docs/phases/README.md) has the plan.

## Quick start

Requires Rust stable (pinned via `rust-toolchain.toml`) and the `wasm32-unknown-unknown` target. The `rust-toolchain.toml` will set both up automatically on `cargo` invocation.

Install the dev-loop tool (CI pins `trunk@0.21.14`; match it to avoid behavior drift):

```sh
cargo install --locked trunk --version 0.21.14
```

Run the server:

```sh
cargo run -p server -- accounts add --name Me me@example.com   # once: someone to sign in as
cargo run -p server -- --dev-auth
# → Axum on http://localhost:8000, signing in through the dev picker
```

Run the web dev server (in another terminal):

```sh
cd crates/web
trunk serve
# → http://localhost:3000 (REST + WS proxy config lives in crates/web/Trunk.toml —
#   don't pass --proxy-backend: a root proxy panics on trunk 0.21.x)
```

To try a campaign without playing up to it, open http://localhost:3000/auth/dev/campaign. It
creates one from JSON, with the finished scenarios, trauma, notes, earned cards and basic
weaknesses you give it, and is there only with `--dev-auth`.

Run the test suite:

```sh
cargo test --all
```

## Repo layout

```
crates/
├── card-dsl/            # effect DSL + static card metadata types (pure data)
├── game-core/           # rules engine, no I/O
├── cards/               # card definitions (DSL + Rust)
├── scenarios/           # scenario modules + campaign orchestrators
├── protocol/            # client↔server wire messages, the live game, the lobby
├── server/              # Axum binary: sign-in, websocket hub, persistence
├── web/                 # Leptos WASM client
└── card-data-pipeline/  # CLI for ingesting ArkhamDB metadata
data/
└── arkhamdb-snapshot/   # pinned card data, manually updated
```

## License

MIT. See `LICENSE`.
