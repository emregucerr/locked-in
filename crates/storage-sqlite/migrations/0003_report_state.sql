-- Report upload watermark + per-window status tracking.
-- Windows are treated as half-open intervals: [window_start, window_end)

CREATE TABLE IF NOT EXISTS report_state (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  next_window_start TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS report_windows (
  window_start TEXT PRIMARY KEY,
  window_end TEXT NOT NULL,
  job_id TEXT,
  status TEXT NOT NULL,
  last_error TEXT,
  updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_report_windows_status ON report_windows(status);
