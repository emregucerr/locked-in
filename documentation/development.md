# Development Guide

## Prerequisites

- Rust toolchain (workspace edition is Rust 2021)
- Tauri v2 macOS prerequisites (Xcode Command Line Tools, etc.)

## Common Commands

From repo root (`/Users/ahmetemregucer/Documents/locked-in`):

```bash
cargo check
cargo test
cargo run -p desktop-tauri
```

## Configuration

Config defaults live in:

- `/Users/ahmetemregucer/Documents/locked-in/crates/config/src/lib.rs`

Defaults:

- Base dir: `~/Library/Application Support/productivity-collector`
- DB path: `<base>/collector.db`
- Screenshots dir: `<base>/screenshots`
- Screenshot interval: 1 minute
- Retention: 30 days
- Queue depth: 10,000

Validation rules:

- retention_days > 0
- screenshot_interval >= 10 seconds
- queue_max_depth > 0
- jpeg_quality in [1, 100] (note: jpeg_quality is currently not applied by macOS screenshot adapter)

## Logging

Logging uses `tracing_subscriber` and respects `RUST_LOG`.

Examples:

```bash
RUST_LOG=info cargo run -p desktop-tauri
RUST_LOG=collector_core=debug,storage_sqlite=debug cargo run -p desktop-tauri
```

## Tests

There are unit/integration-style tests inside crates:

- `collector-core`: segmenter behavior, pause/resume
- `storage-sqlite`: context insert + retention purge
- `export-jsonl`: export file contains at least one line

These tests use temp files in `std::env::temp_dir()`.

## Working On New Platforms

The intended pattern is:

1. Add a new crate `collector-<platform>` implementing the `collector-core` traits.
2. Keep `collector-core` platform-free.
3. Wire the platform crate in the Tauri host app under the appropriate target cfg.

## Backend service development

- The documentation in `backend-service.md` covers running the API and worker locally, fixture generation, and configuration needed to summarize uploads via OpenRouter.
