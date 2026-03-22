# Tauri Host App

The desktop shell lives in:

- `/Users/ahmetemregucer/Documents/locked-in/apps/desktop-tauri/src-tauri/src/main.rs`

## Responsibilities

- Initialize telemetry
- Construct and validate configuration
- Initialize persistence (`SqliteEventSink`)
- Wire macOS adapters and the `Supervisor`
- Expose command handlers for external callers (frontend or tooling)
- Create tray menu for manual control

## Commands

Tauri commands exposed (see `#[tauri::command]`):

- `get_status() -> CollectorStatus`
- `pause_collection()`
- `resume_collection()`
- `export_jsonl(from, to, output_path) -> u64`

## Tray Menu

Tray menu items:

- Status: emits `collector://status` event with a pretty-printed JSON status payload
- Pause/Resume: calls supervisor pause/resume
- Quit: stops supervisor, then exits

## Run At Login (LaunchAgent)

Resources:

- `/Users/ahmetemregucer/Documents/locked-in/apps/desktop-tauri/src-tauri/resources/install_launch_agent.sh`
- `/Users/ahmetemregucer/Documents/locked-in/apps/desktop-tauri/src-tauri/resources/com.ahmetemre.productivitycollector.plist`

The installer copies the plist to:

- `~/Library/LaunchAgents/com.ahmetemre.productivitycollector.plist`

and loads it using `launchctl`.

The plist points at the app-bundled binary path:

- `/Applications/Productivity Collector.app/Contents/MacOS/desktop-tauri`

If you rename the app, bundle id, or binary name, update the plist accordingly.

