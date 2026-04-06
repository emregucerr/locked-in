-- Persistent storage for reports created by the chat assistant.
CREATE TABLE IF NOT EXISTS chat_reports (
    id          UUID PRIMARY KEY,
    org_id      TEXT NOT NULL,
    user_id     TEXT NOT NULL,
    title       TEXT NOT NULL,
    code        TEXT NOT NULL,
    duration    JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_chat_reports_org_user
    ON chat_reports (org_id, user_id, created_at DESC);
