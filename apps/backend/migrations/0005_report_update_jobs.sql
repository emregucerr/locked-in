CREATE TABLE IF NOT EXISTS report_update_jobs (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  report_type TEXT NOT NULL,
  period_start TIMESTAMPTZ NOT NULL,
  period_end TIMESTAMPTZ NOT NULL,
  status TEXT NOT NULL,
  error TEXT,
  run_after TIMESTAMPTZ NOT NULL DEFAULT now(),
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  started_at TIMESTAMPTZ,
  finished_at TIMESTAMPTZ,
  UNIQUE (org_id, user_id, report_type, period_start)
);

CREATE INDEX IF NOT EXISTS idx_report_update_jobs_status_run_after_created
  ON report_update_jobs (status, run_after, created_at);
CREATE INDEX IF NOT EXISTS idx_report_update_jobs_org_user_created
  ON report_update_jobs (org_id, user_id, created_at DESC);

