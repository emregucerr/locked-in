CREATE TABLE IF NOT EXISTS screenshot_assets (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  variant TEXT NOT NULL,
  mime_type TEXT NOT NULL,
  storage_path TEXT NOT NULL,
  width INT,
  height INT,
  byte_size BIGINT NOT NULL DEFAULT 0,
  sha256 TEXT,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_screenshot_assets_scope_created
  ON screenshot_assets (org_id, user_id, created_at DESC);

CREATE TABLE IF NOT EXISTS activity_frames (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  captured_at TIMESTAMPTZ NOT NULL,
  bundle_id TEXT NOT NULL,
  app_name TEXT NOT NULL,
  window_title TEXT,
  category TEXT NOT NULL,
  subcategory TEXT,
  task_label TEXT,
  confidence DOUBLE PRECISION NOT NULL DEFAULT 0,
  continuity_flag BOOLEAN NOT NULL DEFAULT FALSE,
  is_productive BOOLEAN NOT NULL DEFAULT FALSE,
  source_window_start TIMESTAMPTZ NOT NULL,
  source_window_end TIMESTAMPTZ NOT NULL,
  original_asset_id UUID REFERENCES screenshot_assets(id),
  thumbnail_asset_id UUID REFERENCES screenshot_assets(id),
  blurred_asset_id UUID REFERENCES screenshot_assets(id),
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_activity_frames_scope_captured
  ON activity_frames (org_id, user_id, captured_at DESC);
CREATE INDEX IF NOT EXISTS idx_activity_frames_org_captured
  ON activity_frames (org_id, captured_at DESC);

CREATE TABLE IF NOT EXISTS activity_sessions (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  started_at TIMESTAMPTZ NOT NULL,
  ended_at TIMESTAMPTZ NOT NULL,
  duration_seconds BIGINT NOT NULL,
  bundle_id TEXT NOT NULL,
  app_name TEXT NOT NULL,
  window_title TEXT,
  category TEXT NOT NULL,
  subcategory TEXT,
  task_label TEXT,
  confidence DOUBLE PRECISION NOT NULL DEFAULT 0,
  deep_work_qualified BOOLEAN NOT NULL DEFAULT FALSE,
  flow_state BOOLEAN NOT NULL DEFAULT FALSE,
  context_switches INT NOT NULL DEFAULT 0,
  frame_count INT NOT NULL DEFAULT 0,
  screenshot_count INT NOT NULL DEFAULT 0,
  key_count BIGINT NOT NULL DEFAULT 0,
  source_window_start TIMESTAMPTZ NOT NULL,
  source_window_end TIMESTAMPTZ NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_activity_sessions_scope_started
  ON activity_sessions (org_id, user_id, started_at DESC);
CREATE INDEX IF NOT EXISTS idx_activity_sessions_org_started
  ON activity_sessions (org_id, started_at DESC);

CREATE TABLE IF NOT EXISTS user_period_metrics (
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  period_type TEXT NOT NULL,
  period_start TIMESTAMPTZ NOT NULL,
  period_end TIMESTAMPTZ NOT NULL,
  focus_score DOUBLE PRECISION,
  metrics_json JSONB NOT NULL DEFAULT '{}'::jsonb,
  computed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (org_id, user_id, period_type, period_start)
);

CREATE INDEX IF NOT EXISTS idx_user_period_metrics_scope
  ON user_period_metrics (org_id, user_id, period_type, period_start DESC);

CREATE TABLE IF NOT EXISTS org_period_metrics (
  org_id TEXT NOT NULL,
  period_type TEXT NOT NULL,
  period_start TIMESTAMPTZ NOT NULL,
  period_end TIMESTAMPTZ NOT NULL,
  focus_score DOUBLE PRECISION,
  metrics_json JSONB NOT NULL DEFAULT '{}'::jsonb,
  computed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (org_id, period_type, period_start)
);

CREATE INDEX IF NOT EXISTS idx_org_period_metrics_scope
  ON org_period_metrics (org_id, period_type, period_start DESC);

CREATE TABLE IF NOT EXISTS bottleneck_events (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  period_type TEXT NOT NULL,
  period_start TIMESTAMPTZ NOT NULL,
  period_end TIMESTAMPTZ NOT NULL,
  bottleneck_type TEXT NOT NULL,
  severity TEXT NOT NULL,
  description TEXT NOT NULL,
  first_seen_at TIMESTAMPTZ NOT NULL,
  last_seen_at TIMESTAMPTZ NOT NULL,
  estimated_minutes_lost INT NOT NULL DEFAULT 0,
  impact_score DOUBLE PRECISION NOT NULL DEFAULT 0,
  recommended_action TEXT,
  dedupe_key TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'active',
  details_json JSONB NOT NULL DEFAULT '{}'::jsonb,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_bottleneck_events_unique
  ON bottleneck_events (org_id, user_id, period_type, period_start, dedupe_key);
CREATE INDEX IF NOT EXISTS idx_bottleneck_events_scope
  ON bottleneck_events (org_id, user_id, period_start DESC, severity);

CREATE TABLE IF NOT EXISTS manager_alerts (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  alert_type TEXT NOT NULL,
  severity TEXT NOT NULL,
  title TEXT NOT NULL,
  message TEXT NOT NULL,
  recommended_action TEXT,
  status TEXT NOT NULL DEFAULT 'open',
  detected_at TIMESTAMPTZ NOT NULL,
  last_seen_at TIMESTAMPTZ NOT NULL,
  alert_json JSONB NOT NULL DEFAULT '{}'::jsonb,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_manager_alerts_scope
  ON manager_alerts (org_id, status, detected_at DESC);

CREATE TABLE IF NOT EXISTS screenshot_access_audit (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  viewer_user_id TEXT NOT NULL,
  target_user_id TEXT NOT NULL,
  frame_id UUID NOT NULL REFERENCES activity_frames(id),
  asset_id UUID NOT NULL REFERENCES screenshot_assets(id),
  reason TEXT NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_screenshot_access_audit_scope
  ON screenshot_access_audit (org_id, created_at DESC);
