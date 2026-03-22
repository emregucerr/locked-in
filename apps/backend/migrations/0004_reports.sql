CREATE TABLE IF NOT EXISTS daily_reports (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  tz TEXT NOT NULL,
  period_start TIMESTAMPTZ NOT NULL,
  period_end TIMESTAMPTZ NOT NULL,
  period_key TEXT NOT NULL,
  static_json JSONB NOT NULL,
  markdown TEXT NOT NULL,
  cursor_ts TIMESTAMPTZ NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, user_id, period_start)
);

CREATE INDEX IF NOT EXISTS idx_daily_reports_org_user_period_start
  ON daily_reports (org_id, user_id, period_start DESC);
CREATE INDEX IF NOT EXISTS idx_daily_reports_org_user_updated_at
  ON daily_reports (org_id, user_id, updated_at DESC);

CREATE TABLE IF NOT EXISTS weekly_reports (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  tz TEXT NOT NULL,
  period_start TIMESTAMPTZ NOT NULL,
  period_end TIMESTAMPTZ NOT NULL,
  period_key TEXT NOT NULL,
  static_json JSONB NOT NULL,
  markdown TEXT NOT NULL,
  cursor_ts TIMESTAMPTZ NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, user_id, period_start)
);

CREATE INDEX IF NOT EXISTS idx_weekly_reports_org_user_period_start
  ON weekly_reports (org_id, user_id, period_start DESC);
CREATE INDEX IF NOT EXISTS idx_weekly_reports_org_user_updated_at
  ON weekly_reports (org_id, user_id, updated_at DESC);

CREATE TABLE IF NOT EXISTS monthly_reports (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  tz TEXT NOT NULL,
  period_start TIMESTAMPTZ NOT NULL,
  period_end TIMESTAMPTZ NOT NULL,
  period_key TEXT NOT NULL,
  static_json JSONB NOT NULL,
  markdown TEXT NOT NULL,
  cursor_ts TIMESTAMPTZ NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, user_id, period_start)
);

CREATE INDEX IF NOT EXISTS idx_monthly_reports_org_user_period_start
  ON monthly_reports (org_id, user_id, period_start DESC);
CREATE INDEX IF NOT EXISTS idx_monthly_reports_org_user_updated_at
  ON monthly_reports (org_id, user_id, updated_at DESC);

CREATE TABLE IF NOT EXISTS quarterly_reports (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  tz TEXT NOT NULL,
  period_start TIMESTAMPTZ NOT NULL,
  period_end TIMESTAMPTZ NOT NULL,
  period_key TEXT NOT NULL,
  static_json JSONB NOT NULL,
  markdown TEXT NOT NULL,
  cursor_ts TIMESTAMPTZ NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, user_id, period_start)
);

CREATE INDEX IF NOT EXISTS idx_quarterly_reports_org_user_period_start
  ON quarterly_reports (org_id, user_id, period_start DESC);
CREATE INDEX IF NOT EXISTS idx_quarterly_reports_org_user_updated_at
  ON quarterly_reports (org_id, user_id, updated_at DESC);

CREATE TABLE IF NOT EXISTS yearly_reports (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  tz TEXT NOT NULL,
  period_start TIMESTAMPTZ NOT NULL,
  period_end TIMESTAMPTZ NOT NULL,
  period_key TEXT NOT NULL,
  static_json JSONB NOT NULL,
  markdown TEXT NOT NULL,
  cursor_ts TIMESTAMPTZ NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, user_id, period_start)
);

CREATE INDEX IF NOT EXISTS idx_yearly_reports_org_user_period_start
  ON yearly_reports (org_id, user_id, period_start DESC);
CREATE INDEX IF NOT EXISTS idx_yearly_reports_org_user_updated_at
  ON yearly_reports (org_id, user_id, updated_at DESC);

