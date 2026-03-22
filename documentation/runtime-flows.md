# Runtime Flows

This doc describes the main end-to-end behaviors as they exist today.

## Startup

The Tauri app creates:

- `AppConfig::default()` and validates it
- `SqliteEventSink::connect(db_path, screenshots_dir)`
- macOS providers (`MacOsContextProvider`, `MacOsPowerSessionProvider`, `MacOsScreenshotSource`, `MacOsInputSource`)
- `Supervisor` with `SupervisorConfig` derived from `AppConfig`

Then it calls `supervisor.start()` before entering the Tauri run loop.

On `Supervisor::start()`:

- `sink.close_orphan_segments(Utc::now())` is called to close segments left open after an ungraceful shutdown
- Spawns:
  - screenshot loop
  - input loop
  - retention loop
- Persists initial collector status

## Screenshot Capture (Happy Path)

Location:

- `/Users/ahmetemregucer/Documents/locked-in/crates/collector-core/src/supervisor.rs`
- `/Users/ahmetemregucer/Documents/locked-in/crates/collector-macos/src/lib.rs`
- `/Users/ahmetemregucer/Documents/locked-in/crates/storage-sqlite/src/lib.rs`

Steps:

1. Supervisor checks manual pause state.
2. Supervisor checks session state:
   - Locked: set `paused_reason=Locked`
   - Sleeping: set `paused_reason=Sleeping`
   - AwakeUnlocked: proceed
3. Resolve and persist active context.
4. Capture screenshot bytes.
5. Create a `ScreenshotEvent` with metadata (including context-derived `bundle_id/app_name/window_title`).
6. Sink writes the screenshot blob to disk and stores:
   - `image_path`
   - `sha256`
   - database row in `screenshots`

## Input Segmentation (Click-Delimited)

Clicks are not persisted. They act as a boundary:

- On click:
  - Close any currently-open typing segment with `close_reason=next_click` and `ended_at=click_ts`
  - Open a new `TypingSegment` starting at click timestamp
  - Persist closed segment (if any), then persist opened segment

Keys are only persisted if a segment is open:

- On key:
  - Create `KeyEvent` linked to current `segment_id`
  - If secure input is enabled:
    - `redacted=true`
    - `text_repr=None`
  - Persist the key event
  - Increment the segmenter’s in-memory `key_count`

Important nuance:

- The persisted segment row is updated via UPSERT on conflict (so `key_count` changes over time).

## Pause/Resume

Manual pause is triggered by:

- tray menu action "Pause"
- Tauri command `pause_collection`

Effects:

- Sets `paused_reason=Manual`
- Force-closes the current segment (`close_reason=pause`)
- Persists updated status

Resume clears `paused_reason` and persists status.

## Shutdown

Triggered by tray "Quit":

- Calls `supervisor.stop()`
- Marks paused manual, closes current segment (`close_reason=shutdown`), aborts background tasks, persists status

## Retention

Periodically (every hour), the retention loop calls:

- `sink.purge_older_than(Utc::now() - retention_days)`

This deletes old rows from:

- `key_events`
- `typing_segments`
- `screenshots`
- `contexts`

Note:

- Screenshot blobs on disk are not currently deleted by retention purge (DB rows are deleted; files may remain unless separately cleaned).

## Backend ingestion

- Collector uploads (events JSONL + screenshots ZIP) are accepted via the new backend API and enqueued as ingestion jobs (`apps/backend`) before being summarized by the worker. See `backend-service.md` for the end-to-end backend flow.
