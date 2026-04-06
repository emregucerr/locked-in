-- Local cache of user display names (sourced from Clerk on login / chat).
CREATE TABLE IF NOT EXISTS user_profiles (
    org_id       TEXT NOT NULL,
    user_id      TEXT NOT NULL,
    display_name TEXT NOT NULL,
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (org_id, user_id)
);
