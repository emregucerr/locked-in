# locked-in backend

Rust (axum) API + worker that ingests 15-minute activity payloads and creates summary log entries via OpenRouter (Kimi K2.5).

## Local dev

- Start Postgres:

```bash
docker compose up -d postgres
```

- Run API + worker locally:

```bash
export DATABASE_URL="postgres://lockedin:lockedin@127.0.0.1:${LOCKEDIN_PG_PORT:-5433}/locked_in"
export OPENROUTER_API_KEY="..."
export CLERK_ISSUER="..."
export CLERK_JWKS_URL="..."
export CLERK_AUDIENCE="..."

cargo run -p locked-in-backend --bin locked-in-api
```

In a second terminal:

```bash
export DATABASE_URL="postgres://lockedin:lockedin@127.0.0.1:${LOCKEDIN_PG_PORT:-5433}/locked_in"
export OPENROUTER_API_KEY="..."

cargo run -p locked-in-backend --bin locked-in-worker
```

## Endpoint contract

`POST /report/log` expects `multipart/form-data` with:
- `window_start` RFC3339 string
- `window_end` RFC3339 string
- `events_jsonl` file: JSONL records matching the desktop exporter (`crates/export-jsonl`)
- `screenshots_zip` file: a zip with screenshot files named `<screenshot_id>.png|jpg|jpeg`

Response:
- `202` with `{ "job_id": "...", "status": "queued" }`

Check status:
- `GET /report/log/jobs/{job_id}`

## Desktop collector tokens

For the desktop app, the backend can mint a long-lived, revocable collector token:

- `POST /auth/collector-token` (requires Clerk JWT auth)
  - body: `{ "name": "optional label" }`
  - returns: `{ "token_id": "...", "token": "li_ct_..." }`

Collector tokens can be used as `Authorization: Bearer li_ct_...` for:
- `POST /report/log`
- `GET /report/log/jobs/{job_id}`

## Quick fixture (optional)

Generate a tiny local payload for manual testing:

```bash
./apps/backend/scripts/make_fixture.sh /tmp/locked_in_fixture
```

This prints `window_start/window_end` and writes:
- `/tmp/locked_in_fixture/events.jsonl`
- `/tmp/locked_in_fixture/screenshots.zip`

## Clerk integration notes

The API verifies a Clerk JWT using `CLERK_JWKS_URL` and expects the token to include:
- `sub` (user id)
- `org_id`
- `org_role` (`admin` or `member`)

If `org_id/org_role` are missing, configure a Clerk session token template to include organization claims.
