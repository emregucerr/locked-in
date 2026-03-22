PRAGMA foreign_keys = OFF;

-- Screenshots: denormalize app context onto each screenshot record
CREATE TABLE IF NOT EXISTS screenshots_new (
  id TEXT PRIMARY KEY,
  ts TEXT NOT NULL,
  display_id INTEGER NOT NULL,
  image_path TEXT NOT NULL,
  sha256 TEXT NOT NULL,
  width INTEGER NOT NULL,
  height INTEGER NOT NULL,
  bytes INTEGER NOT NULL,
  context_ref TEXT NOT NULL,
  bundle_id TEXT NOT NULL,
  app_name TEXT NOT NULL,
  window_title TEXT
);

INSERT INTO screenshots_new (id, ts, display_id, image_path, sha256, width, height, bytes, context_ref, bundle_id, app_name, window_title)
SELECT s.id, s.ts, s.display_id, s.image_path, s.sha256, s.width, s.height, s.bytes, s.context_ref,
       COALESCE(c.bundle_id, ''), COALESCE(c.app_name, ''), c.window_title
FROM screenshots s
LEFT JOIN contexts c ON c.id = s.context_ref;

DROP TABLE screenshots;
ALTER TABLE screenshots_new RENAME TO screenshots;

-- Typing segments: denormalize app context and remove click ids from persistence
CREATE TABLE IF NOT EXISTS typing_segments_new (
  id TEXT PRIMARY KEY,
  started_at TEXT NOT NULL,
  ended_at TEXT,
  context_ref TEXT NOT NULL,
  key_count INTEGER NOT NULL,
  close_reason TEXT,
  bundle_id TEXT NOT NULL,
  app_name TEXT NOT NULL,
  window_title TEXT
);

INSERT INTO typing_segments_new (id, started_at, ended_at, context_ref, key_count, close_reason, bundle_id, app_name, window_title)
SELECT t.id, t.started_at, t.ended_at, t.context_ref, t.key_count, t.close_reason,
       COALESCE(c.bundle_id, ''), COALESCE(c.app_name, ''), c.window_title
FROM typing_segments t
LEFT JOIN contexts c ON c.id = t.context_ref;

DROP TABLE typing_segments;
ALTER TABLE typing_segments_new RENAME TO typing_segments;

-- No longer persist click events
DROP TABLE IF EXISTS click_events;

-- Recreate indexes (safe if already exist)
CREATE INDEX IF NOT EXISTS idx_screenshots_ts ON screenshots(ts);
CREATE INDEX IF NOT EXISTS idx_typing_segments_time ON typing_segments(started_at, ended_at);

PRAGMA foreign_keys = ON;
