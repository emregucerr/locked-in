# Components

## Workspace Layout

- `apps/desktop-tauri/src-tauri`
  - The Tauri host app (tray, commands, wiring).
- `crates/collector-core`
  - Core domain models, traits, segmentation logic, and the runtime supervisor.
- `crates/collector-macos`
  - macOS implementations of the `collector-core` traits.
- `crates/storage-sqlite`
  - SQLite-backed `EventSink` + migrations + screenshot blob persistence.
- `crates/export-jsonl`
  - JSONL exporter reading from SQLite.
- `crates/config`
  - Typed configuration defaults and validation.
- `crates/telemetry`
  - `tracing` initialization.
- `vendor/rdev_patched`
  - Vendored/patched `rdev` dependency used for global input.

- `apps/backend`
  - API + worker responsible for ingesting payloads, calling OpenRouter, and writing log entries (See `backend-service.md`).

## Crate Responsibilities

### `collector-core`

Primary files:

- `/Users/ahmetemregucer/Documents/locked-in/crates/collector-core/src/models.rs`
  - Defines the core data model and the status/health types.
- `/Users/ahmetemregucer/Documents/locked-in/crates/collector-core/src/traits.rs`
  - Defines “ports” that platform/persistence layers implement.
- `/Users/ahmetemregucer/Documents/locked-in/crates/collector-core/src/segmentation.rs`
  - Implements click-delimited typing segmentation.
- `/Users/ahmetemregucer/Documents/locked-in/crates/collector-core/src/supervisor.rs`
  - Runs the collection loops and exposes pause/resume/status.

### `collector-macos`

Primary file:

- `/Users/ahmetemregucer/Documents/locked-in/crates/collector-macos/src/lib.rs`

Implements:

- `ContextProvider` via AppleScript (`osascript`) querying the frontmost app/window.
- `PowerSessionProvider` via `CGSession -currentSession` (lock detection).
- `ScreenshotSource` via `screencapture` (JPEG bytes).
- `InputSource` via `rdev::listen` with a thread feeding a Tokio `mpsc` channel.

### `storage-sqlite`

Primary file:

- `/Users/ahmetemregucer/Documents/locked-in/crates/storage-sqlite/src/lib.rs`

Implements `EventSink` by:

- Writing structured rows into SQLite.
- Writing screenshot bytes to `screenshots_dir` as `<uuid>.jpg` and computing SHA-256.
- Writing dead letters on failure (payload JSON + error string).
- Purging by cutoff timestamp for retention.

Migrations live in:

- `/Users/ahmetemregucer/Documents/locked-in/crates/storage-sqlite/migrations`

### `export-jsonl`

Primary file:

- `/Users/ahmetemregucer/Documents/locked-in/crates/export-jsonl/src/lib.rs`

Reads from SQLite and writes a JSONL file containing typed records:

- `context`
- `screenshot`
- `typing_segment`
- `key_event`

### `config`

Primary file:

- `/Users/ahmetemregucer/Documents/locked-in/crates/config/src/lib.rs`

Defines:

- Default data location under `~/Library/Application Support/productivity-collector`
- Validation for retention, intervals, queue depth, JPEG quality

### `telemetry`

Primary file:

- `/Users/ahmetemregucer/Documents/locked-in/crates/telemetry/src/lib.rs`

Sets up `tracing` logging with `RUST_LOG` support.

## Boundaries and What Not To Do

- Do not embed platform calls in `collector-core`; keep it trait-driven.
- Do not make the Tauri layer own business logic; it should wire and expose commands only.
- Do not rely on click events being persisted; clicks are currently only segmentation boundaries.
