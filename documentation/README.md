# Documentation Index

This folder is the starting point for developers and AI agents working on the codebase.

## What This Project Is

Productivity Collector is a local-first macOS desktop collector built with Rust and Tauri.
It runs primarily as a tray app and periodically collects:

- Active application/window context
- Screenshots of the active display
- Global keyboard/mouse input events (used to build click-delimited typing segments)

Data is stored locally in SQLite (WAL enabled) and screenshots are stored as JPEG files on disk.

## Docs Map

- `architecture.md`: high-level architecture and core runtime loops
- `components.md`: crate-by-crate/component responsibilities and boundaries
- `runtime-flows.md`: end-to-end flows (screenshot capture, input segmentation, pause/resume, retention)
- `data-model.md`: domain models (events, context, segments) and invariants
- `storage.md`: SQLite schema, persistence behaviors, dead letters, retention, export
- `tauri-app.md`: desktop host app, commands, tray wiring, LaunchAgent integration
- `development.md`: building, running, tests, local configuration knobs
- `troubleshooting.md`: common failure modes and where to look
- `glossary.md`: shared terms used throughout docs and code
- `backend-service.md`: API-worker architecture for ingesting collector payloads, calling OpenRouter, and storing summaries

## Code Landmarks (Absolute Paths)

- Workspace manifest: `/Users/ahmetemregucer/Documents/locked-in/Cargo.toml`
- Tauri host app: `/Users/ahmetemregucer/Documents/locked-in/apps/desktop-tauri/src-tauri/src/main.rs`
- Supervisor (runtime orchestration): `/Users/ahmetemregucer/Documents/locked-in/crates/collector-core/src/supervisor.rs`
- Domain models + traits: `/Users/ahmetemregucer/Documents/locked-in/crates/collector-core/src/models.rs` and `/Users/ahmetemregucer/Documents/locked-in/crates/collector-core/src/traits.rs`
- macOS adapters: `/Users/ahmetemregucer/Documents/locked-in/crates/collector-macos/src/lib.rs`
- SQLite sink + migrations: `/Users/ahmetemregucer/Documents/locked-in/crates/storage-sqlite/src/lib.rs` and `/Users/ahmetemregucer/Documents/locked-in/crates/storage-sqlite/migrations`
- JSONL export: `/Users/ahmetemregucer/Documents/locked-in/crates/export-jsonl/src/lib.rs`
