# Architecture

## Layering Model

The repo is intentionally split into three layers:

1. **Domain + orchestration (`collector-core`)**
   - Data model (`ActivityContext`, `ScreenshotEvent`, `TypingSegment`, `KeyEvent`)
   - Traits that define the runtime contract (`EventSink`, `ContextProvider`, `InputSource`, etc.)
   - `Supervisor`: the coordinator that runs loops and implements pause/resume/status
2. **Platform adapters (`collector-macos`)**
   - Implementations of the `collector-core` traits for macOS:
     - Active context via `osascript`
     - Screen lock detection via `CGSession`
     - Screenshot capture via `screencapture`
     - Global input via `rdev` (patched vendored crate)
3. **Persistence + export**
   - `storage-sqlite`: implements `EventSink` and writes to SQLite + filesystem
   - `export-jsonl`: reads SQLite and produces deterministic JSONL

The Tauri host app wires these pieces together and exposes commands/tray actions.

## Key Design Principles

- **Local-first by default**
  - No remote dependencies at runtime.
  - Primary output is SQLite + filesystem.
- **Ports and adapters**
  - `collector-core` defines traits (ports).
  - Platform-specific logic and storage are adapters.
- **Event-ish model with denormalized context**
  - Context is persisted explicitly and also denormalized onto screenshots and typing segments for simpler export/analysis.
- **Graceful handling of failures**
  - Persistence failures attempt to write a dead-letter record to preserve payload + error for debugging.
- **Minimal UI**
  - Tauri is used mainly as an app shell/tray and command surface.
- **Remote ingestion + summarization**
  - Background Postgres + Axum worker pair process collector uploads, call OpenRouter, and persist log entries (see `backend-service.md`).

## Runtime Topology

The `Supervisor` runs three long-lived loops/tasks:

- Screenshot loop
  - On each tick:
    - If paused manually: skip
    - If session locked/sleeping: mark paused_reason accordingly
    - If awake/unlocked:
      - resolve active context and persist it
      - capture screenshot bytes and persist screenshot event + blob
- Input loop
  - If paused manually or not awake/unlocked: sleep briefly and retry
  - Otherwise:
    - Click: treated as a segmentation boundary (click itself is not persisted)
      - resolves context
      - closes previous typing segment (if any), opens a new one, persists both
    - Key: if a segment is open, persists a key event linked to the segment
      - secure input is represented as `redacted=true` with `text_repr=None`
- Retention loop
  - Periodically purges rows older than `retention_days` cutoff

The `Supervisor` also:

- Closes orphan segments on startup (`close_orphan_segments`)
- Force-closes the current segment on pause/stop
- Maintains an in-memory `CollectorStatus` mirrored into the sink via `update_collector_status`

## Cross-Cutting Concerns

- **Time**
  - Uses `chrono::Utc` everywhere; persisted timestamps are RFC3339 strings.
- **Concurrency**
  - `tokio` runtime with spawned tasks.
  - `parking_lot::Mutex` for segmenter + handle list; `tokio::RwLock` for status state.
- **Logging**
  - `telemetry::init()` initializes `tracing_subscriber` with env-based filtering.
