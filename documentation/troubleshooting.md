# Troubleshooting

## “No input events are collected”

Likely causes:

- macOS Accessibility permissions are missing for global input capture.
- `rdev` listener failed to start.

Where to look:

- Logs from `collector-macos` (look for `global input listener failed`)
- System Settings: Privacy & Security

## “Screenshots are blank / not captured”

Likely causes:

- Screen recording permissions missing for the app.
- `screencapture` invocation failing.

Where to look:

- Logs: `screenshot capture failed` (Supervisor) or `failed to launch screencapture` (macOS adapter).

## “Database is growing unexpectedly”

Likely causes:

- Retention purge running but screenshot files accumulating (purge does not delete blob files).
- Retention misconfigured (days too high).

Where to look:

- DB: `contexts`, `screenshots`, `typing_segments`, `key_events` row counts.
- Filesystem: configured screenshots directory.

## “Export output is empty”

Likely causes:

- Wrong `from/to` range (timestamps are UTC RFC3339).
- Collector did not persist data due to DB errors.

Where to look:

- `dead_letters` table for persistence failures.
- Ensure `from` <= `to`.

## “Segments exist but key_count is always 0”

Likely causes:

- Key events are being dropped because secure input is always detected (unlikely, but possible).
- Key events are not being received due to permission issues.

Where to look:

- `key_events` row counts.
- macOS secure input detection behavior in `/Users/ahmetemregucer/Documents/locked-in/crates/collector-macos/src/lib.rs`

