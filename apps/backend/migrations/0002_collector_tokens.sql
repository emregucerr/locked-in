CREATE TABLE IF NOT EXISTS collector_tokens (
  id UUID PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  org_role TEXT NOT NULL,
  token_hash TEXT NOT NULL UNIQUE,
  name TEXT,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  last_used_at TIMESTAMPTZ,
  revoked_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_collector_tokens_org_user_created
  ON collector_tokens (org_id, user_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_collector_tokens_user_created
  ON collector_tokens (user_id, created_at DESC);

