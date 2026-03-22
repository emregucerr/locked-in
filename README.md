# locked-in

Open-source monorepo for a local-first productivity collection stack:

- `apps/desktop-tauri`: macOS desktop collector built with Rust + Tauri
- `apps/backend`: Rust backend and worker for uploads, report generation, and storage
- `apps/web`: Next.js web client for authenticated flows and backend integration
- `crates/*`: shared Rust libraries for config, telemetry, collection, persistence, and export

## Monorepo layout

This repository uses a multi-app monorepo structure:

- `apps/*` contains deployable applications
- `crates/*` contains shared Rust packages
- `documentation/*` contains architecture and development notes
- `scripts/*` contains local utilities

The Rust side is managed from the root Cargo workspace in `Cargo.toml`.

## Build prerequisites

- Rust toolchain (`rustup`, `cargo`, `rustc`)
- Tauri prerequisites for macOS desktop builds
- Node.js and npm for `apps/web`
- Docker Desktop or compatible Docker engine for local Postgres via `docker compose`

## Common commands

From the repository root:

```bash
cargo check
cargo test
```

Backend:

```bash
cargo run -p locked-in-backend --bin locked-in-api
cargo run -p locked-in-backend --bin locked-in-worker
```

Web:

```bash
cd apps/web
npm install
npm run dev
```

Desktop:

```bash
cargo run -p desktop-tauri
```

## Open source

This repository is published under the MIT License. See `LICENSE`.
