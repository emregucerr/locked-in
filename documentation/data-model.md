# Data Model

## Domain Types (collector-core)

Defined in `/Users/ahmetemregucer/Documents/locked-in/crates/collector-core/src/models.rs`.

### `ActivityContext`

Represents the current frontmost application/window at a point in time.

Fields:

- `id`: UUID (generated at capture time)
- `ts`: timestamp
- `bundle_id`, `app_name`
- `window_title`: optional
- `display_id`: currently `0` for macOS adapter (placeholder)

Notes:

- Context is persisted frequently (before screenshots; also on click boundaries).
- Context is also denormalized onto other records for export convenience.

### `ScreenshotEvent`

Represents a screenshot capture.

Fields include:

- `ts`, `display_id`, `width/height`, `bytes`
- `image_path`: populated by storage layer when the blob is persisted
- `sha256`: populated by storage layer after hashing blob
- `context_ref`: UUID of the `ActivityContext` row
- denormalized `bundle_id/app_name/window_title`

### `TypingSegment`

Represents a click-delimited typing session.

Fields:

- `started_at` (click timestamp)
- `ended_at` (set on next click/pause/shutdown/orphan close)
- `context_ref`
- `key_count` (updated in-memory and persisted with UPSERT)
- `close_reason` (strings like `next_click`, `pause`, `shutdown`, `ungraceful_shutdown`)
- denormalized `bundle_id/app_name/window_title`

Invariant:

- At most one “open” segment exists in memory per running supervisor instance.

### `KeyEvent`

Represents a key press within a typing segment.

Fields:

- `segment_id`: must reference the segment currently open at the time of the key
- `key_code`: derived via hashing the `rdev::Key` (not a stable OS keycode)
- `text_repr`: optional; set to `None` when `secure_input` is detected
- `redacted`: true when secure input is detected

### Status Types

- `CollectorStatus`: what the UI/commands expose (running, pause reason, last capture, queue depth, dropped)
- `PauseReason`: `Manual | Locked | Sleeping`
- `SessionState`: `AwakeUnlocked | Locked | Sleeping` (Sleeping is currently not detected by macOS provider; reserved)
- `HealthState`: unused plumbing for future health monitoring

## “Secure Input” and Redaction

The macOS adapter checks secure input by sampling `ioreg` and looking for `SecureInput`.

When enabled:

- key events are still persisted
- but `text_repr` is removed and `redacted=true`

This is a modeling choice: store activity volume but avoid capturing sensitive text.

