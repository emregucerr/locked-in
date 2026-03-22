CREATE TABLE IF NOT EXISTS log_entries (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  window_start TIMESTAMPTZ NOT NULL,
  window_end TIMESTAMPTZ NOT NULL,
  summary TEXT NOT NULL,
  timeline_json JSONB NOT NULL,
  model TEXT NOT NULL,
  prompt_version INT NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_log_entries_org_window_start
  ON log_entries (org_id, window_start DESC);
CREATE INDEX IF NOT EXISTS idx_log_entries_org_user_window_start
  ON log_entries (org_id, user_id, window_start DESC);

CREATE TABLE IF NOT EXISTS log_ingest_jobs (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  window_start TIMESTAMPTZ NOT NULL,
  window_end TIMESTAMPTZ NOT NULL,
  status TEXT NOT NULL,
  error TEXT,
  upload_dir TEXT,
  payload_deleted BOOLEAN NOT NULL DEFAULT FALSE,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  started_at TIMESTAMPTZ,
  finished_at TIMESTAMPTZ,
  log_entry_id UUID REFERENCES log_entries(id)
);

CREATE INDEX IF NOT EXISTS idx_log_ingest_jobs_status_created
  ON log_ingest_jobs (status, created_at);
CREATE INDEX IF NOT EXISTS idx_log_ingest_jobs_org_created
  ON log_ingest_jobs (org_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_log_ingest_jobs_user_created
  ON log_ingest_jobs (user_id, created_at DESC);

