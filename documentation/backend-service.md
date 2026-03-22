# Backend Service

The backend sits outside the desktop collector and is responsible for turning uploaded payloads into summarized log entries. It consists of two Rust binaries in `apps/backend/src/bin`: `locked-in-api` (Axum HTTP server) and `locked-in-worker` (async job processor). The API handles uploads and authentication, while the worker claims queued jobs, builds timelines, calls OpenRouter, and persists summaries.

## Runtime Components

### `locked-in-api`
- Entry point: `apps/backend/src/bin/api.rs`.
- Starts an Axum router with `TraceLayer`, a request-body limit (default 200 MiB), and Clerk/JWT authentication via `apps/backend/src/auth.rs`.
- `POST /report/log` accepts `multipart/form-data` with the required fields below and enqueues a `log_ingest_jobs` row:
  | Field | Type | Description |
  | --- | --- | --- |
  | `window_start` | RFC3339 string | Start of the 15-minute window being reported. |
  | `window_end` | RFC3339 string | End of the window; must be after `window_start`. |
  | `events_jsonl` | file | JSONL exported by `crates/export-jsonl`. |
  | `screenshots_zip` | file | ZIP of `<screenshot_id>.png|jpg|jpeg` produced by the collector. |
- Responds `202` with `{ "job_id": "...", "status": "queued" }` upon success.
- `GET /report/log/jobs/{job_id}` returns the job status plus `log_entry_id` when done.
- `GET /logs/me` lists the authenticated user’s summaries with optional `from`, `to`, and `limit` filters.
- `GET /health` is a simple liveness endpoint.

### `locked-in-worker`
- Entry point: `apps/backend/src/bin/worker.rs`.
- Claims the oldest queued job (`FOR UPDATE SKIP LOCKED`) and marks it `running` (`jobs::claim_next_job`).
- Processing steps:
  1. Read `events.jsonl` and `screenshots.zip` from the job directory created by `apps/backend/src/uploads.rs`.
  2. Parse screenshots and typing segments into a `Timeline` (`apps/backend/src/timeline.rs`) that clusters activity by bundle/app/window and counts keys + screenshots.
  3. Build OpenRouter prompts (`apps/backend/src/openrouter.rs`) by converting screenshots to data URLs and inserting timeline metadata.
  4. Summarize each screenshot batch (limited to `OPENROUTER_MAX_IMAGES_PER_REQUEST`) with images plus text, falling back to text-only on API errors.
  5. If multiple batches were necessary, merge the partial summaries back into a single one.
  6. Insert a new row into `log_entries`, mark the job succeeded, and delete the upload payloads while flagging `payload_deleted`.
- Runs a cleanup loop before each poll to delete stale upload directories older than `UPLOAD_TTL_SECONDS` and mark those jobs as payload-deleted.
- Failures during processing set the job status to `failed` along with the error message (`jobs::mark_job_failed`).

## Data Model & Tables

### Tables (`apps/backend/migrations/0001_init.sql`)
- `log_ingest_jobs` keeps the job status, upload directory (`uploads/job/<job_id>`), timestamps, and link to `log_entries`.
- `log_entries` stores the summarized window, the final text, the serialized timeline JSON, the OpenRouter model, and prompt version.
- Indexes on org/user/status/created_at accelerate queries from the API.

### Job lifecycle
| Status | Meaning |
| --- | --- |
| `queued` | Awaiting worker pickup. |
| `running` | Currently being processed; `started_at` is set. |
| `succeeded` | Summary inserted; `log_entry_id` and `finished_at` populated. |
| `failed` | Worker hit an error; `error` and `finished_at` populated for investigation. |

### Upload layout
- Uploads are staged under `<UPLOADS_DIR>/job/<job_id>/` with two files: `events.jsonl` and `screenshots.zip`.
- The API writes these files via `apps/backend/src/uploads.rs::write_stream_to_file` and keeps the directory path in the job row.
- The worker deletes the directory and optionally re-creates `<UPLOADS_DIR>/job` as a safety measure to avoid orphaned parents.

## Timeline + OpenRouter Summarization
- Timeline parsing (`timeline::parse_events_jsonl`) normalizes timestamps, filters events outside the window, and keeps screenshot metadata plus typing segments.
- `timeline::build_timeline` groups consecutive screenshots within 3 minutes of each other and associates typing key counts per app/window.
- `timeline::timeline_to_prompt_text` emits the text prompt describing window bounds, stats, and a block-by-block app summary used by OpenRouter.
- `OpenRouterClient` builds chat requests (`apps/backend/src/openrouter.rs`), adds system/user messages, and retries with text-only requests if image submissions fail.
- Batched screenshot summaries are merged with `merge_batch_summaries` to keep the final log entry concise and avoid repeating image lists.

## Authentication & Security
- By default the API expects a Clerk JWT with `sub`, `org_id`, and `org_role` claims (configured via `CLERK_JWKS_URL`, `CLERK_ISSUER`, and optionally `CLERK_AUDIENCE`).
- `apps/backend/src/auth.rs` caches JWKS for 10 minutes and validates RS256 tokens.
- Request bodies are capped by `MAX_UPLOAD_BYTES` and uploads are isolated per job ID.

## Configuration
| Env var | Default | Notes |
| --- | --- | --- |
| `HTTP_ADDR` | `127.0.0.1:8080` | Address for the HTTP server (API only). |
| `DATABASE_URL` | *required* | Postgres DSN used by both binaries. |
| `UPLOADS_DIR` | `./.local/uploads` | Base directory for staging payloads. |
| `UPLOAD_TTL_SECONDS` | `3600` | Worker cleans directories older than this. |
| `JOB_POLL_INTERVAL_MS` | `500` | How frequently the worker checks for new jobs. |
| `MAX_UPLOAD_BYTES` | `209715200` | 200 MB limit for multipart uploads/h fields. |
| `OPENROUTER_API_KEY` | *required for worker* | Bearer credential for OpenRouter. |
| `OPENROUTER_MODEL` | `moonshotai/kimi-k2.5` | Model used for summaries. |
| `OPENROUTER_REFERER` | `http://localhost` | Header passed to OpenRouter. |
| `OPENROUTER_TITLE` | `locked-in-local` | Header passed to OpenRouter. |
| `OPENROUTER_MAX_IMAGES_PER_REQUEST` | `50` | Limits attachments per OpenRouter call. |
| `CLERK_ISSUER` / `CLERK_JWKS_URL` | none | Required. |
| `CLERK_AUDIENCE` | none | Optional; validated if provided. |
| `CLERK_SECRET_KEY` | none | Reserved for future use. |

## Local Development & Operations
- Start Postgres (e.g., `docker compose up -d postgres`) and ensure `DATABASE_URL` points to it.
- Build and run the API:
  ```bash
  export DATABASE_URL="postgres://lockedin:lockedin@localhost:5432/locked_in"
  export OPENROUTER_API_KEY="..."
  export CLERK_ISSUER="..."
  export CLERK_JWKS_URL="..."
  export CLERK_AUDIENCE="..."
  cargo run -p locked-in-backend --bin locked-in-api
  ```
- In a second shell run the worker:
  ```bash
  export DATABASE_URL="postgres://lockedin:lockedin@localhost:5432/locked_in"
  export OPENROUTER_API_KEY="..."
  cargo run -p locked-in-backend --bin locked-in-worker
  ```
- For manual testing create a fixture with `apps/backend/scripts/make_fixture.sh /tmp/locked_in_fixture` and upload the generated files to `/report/log`.
- The worker runs migrations at startup (`apps/backend/migrations`) so the database schema is ready after the first run.

## Operational Notes
- Job cleanup deletes payloads after success/failure and has a graceful `delete_dir_if_exists` that tolerates missing paths.
- The worker keeps a `payload_deleted` flag to avoid reprocessing the same files if something else observes the job row.
- OpenRouter summaries are cached only indirectly via the job state; the API stores the final summary plus serialized timeline for inspection via `/logs/me`.
- Because uploads live only briefly, the API is read-light and the Postgres tables can be vacuumed with standard practices.
