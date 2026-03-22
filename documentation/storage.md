# Storage (SQLite + Filesystem)

## Overview

The storage layer lives in:

- `/Users/ahmetemregucer/Documents/locked-in/crates/storage-sqlite/src/lib.rs`

It implements `collector_core::EventSink` and writes:

- Structured event rows to SQLite
- Screenshot bytes to `screenshots_dir` as files

SQLite is configured with:

- `create_if_missing(true)`
- WAL journal mode
- migrations via `sqlx::migrate!`

## Database Schema

Migrations are in:

- `/Users/ahmetemregucer/Documents/locked-in/crates/storage-sqlite/migrations/0001_init.sql`
- `/Users/ahmetemregucer/Documents/locked-in/crates/storage-sqlite/migrations/0002_add_app_fields_drop_clicks.sql`

Core tables:

- `contexts`
- `screenshots` (denormalized app fields)
- `typing_segments` (denormalized app fields)
- `key_events`
- `collector_state` (single-row status snapshot)
- `dead_letters` (failed writes)

## Screenshot Blob Persistence

On `write_screenshot`:

1. Write blob to disk as `<event.id>.jpg` under configured `screenshots_dir`.
2. Compute SHA-256 of bytes.
3. Insert the screenshot row with `image_path` and `sha256`.

Failure behavior:

- If blob write fails: attempt `dead_letters(kind='screenshot_blob')` and return error.
- If DB insert fails: attempt `dead_letters(kind='screenshot_event')` and return error.

## Typing Segment Persistence

`write_typing_segment` uses an UPSERT:

- inserts a new segment when first opened
- updates fields when the segment is later closed or key_count changes

This matches the runtime behavior where segments evolve over time.

## Dead Letters

Dead letters record:

- `kind`: string describing which operation failed
- `payload_json`: JSON of the domain object (or payload)
- `error`: error string

Intended usage:

- troubleshooting when something fails to persist (permissions, DB busy, disk full, etc.)

## Retention

`purge_older_than(cutoff)` deletes old rows by timestamp.

Important:

- Purge currently deletes SQLite rows only.
- Screenshot files on disk are not removed by the purge function as implemented today.

## Export

Export is implemented in:

- `/Users/ahmetemregucer/Documents/locked-in/crates/export-jsonl/src/lib.rs`

It reads within a `[from, to]` RFC3339 range and emits JSONL records ordered by time per table query.

Notes:

- Export includes `image_path` pointing at local files.
- If DB rows are present but files are missing, export will still output the record (no validation currently).

