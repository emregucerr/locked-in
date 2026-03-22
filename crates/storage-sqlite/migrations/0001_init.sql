PRAGMA journal_mode = WAL;

CREATE TABLE IF NOT EXISTS contexts (
  id TEXT PRIMARY KEY,
  ts TEXT NOT NULL,
  bundle_id TEXT NOT NULL,
  app_name TEXT NOT NULL,
  window_title TEXT,
  display_id INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS screenshots (
  id TEXT PRIMARY KEY,
  ts TEXT NOT NULL,
  display_id INTEGER NOT NULL,
  image_path TEXT NOT NULL,
  sha256 TEXT NOT NULL,
  width INTEGER NOT NULL,
  height INTEGER NOT NULL,
  bytes INTEGER NOT NULL,
  context_ref TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS typing_segments (
  id TEXT PRIMARY KEY,
  started_at TEXT NOT NULL,
  ended_at TEXT,
  start_click_id TEXT,
  end_click_id TEXT,
  context_ref TEXT NOT NULL,
  key_count INTEGER NOT NULL,
  close_reason TEXT
);

CREATE TABLE IF NOT EXISTS key_events (
  id TEXT PRIMARY KEY,
  segment_id TEXT NOT NULL,
  ts TEXT NOT NULL,
  key_code INTEGER NOT NULL,
  modifiers INTEGER NOT NULL,
  text_repr TEXT,
  is_repeat INTEGER NOT NULL,
  redacted INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS click_events (
  id TEXT PRIMARY KEY,
  ts TEXT NOT NULL,
  button INTEGER NOT NULL,
  x REAL NOT NULL,
  y REAL NOT NULL,
  context_ref TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS collector_state (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  running INTEGER NOT NULL,
  paused_reason TEXT,
  last_capture_at TEXT,
  queue_depth INTEGER NOT NULL,
  dropped_events INTEGER NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS dead_letters (
  id TEXT PRIMARY KEY,
  ts TEXT NOT NULL,
  kind TEXT NOT NULL,
  payload_json TEXT NOT NULL,
  error TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_screenshots_ts ON screenshots(ts);
CREATE INDEX IF NOT EXISTS idx_typing_segments_time ON typing_segments(started_at, ended_at);
CREATE INDEX IF NOT EXISTS idx_key_events_segment_ts ON key_events(segment_id, ts);
CREATE INDEX IF NOT EXISTS idx_contexts_ts_bundle ON contexts(ts, bundle_id);
