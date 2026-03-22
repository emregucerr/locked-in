CREATE TABLE IF NOT EXISTS user_settings (
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  tz TEXT NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (org_id, user_id)
);

CREATE INDEX IF NOT EXISTS idx_user_settings_org_user
  ON user_settings (org_id, user_id);

