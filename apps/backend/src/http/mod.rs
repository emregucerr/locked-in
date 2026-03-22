use std::sync::Arc;

use axum::{
    extract::{Multipart, Path, Query, State},
    extract::DefaultBodyLimit,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Extension, Json, Router,
};
use axum::extract::multipart::MultipartRejection;
use axum::http::HeaderMap;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use sqlx::Row;
use tower_http::{limit::RequestBodyLimitLayer, trace::TraceLayer};
use tracing::{info, warn};
use uuid::Uuid;

use crate::{
    auth::{auth_middleware, AuthContext, AuthKind, AuthMiddlewareState, AuthState, CollectorTokenMeta, OrgRole},
    collector_tokens,
    config::AppConfig,
    jobs,
    productivity,
    report_jobs::ReportType,
    uploads,
};

#[derive(Clone)]
pub struct ApiState {
    pub cfg: Arc<AppConfig>,
    pub pool: PgPool,
}

pub fn router(state: ApiState, auth_state: AuthState) -> Router {
    let middleware_state = AuthMiddlewareState {
        auth: auth_state,
        pool: state.pool.clone(),
    };

    let authed = Router::new()
        .route("/report/log", post(post_report_log))
        .route("/report/log/jobs/{job_id}", get(get_job))
        .route("/logs/me", get(get_logs_me))
        .route("/reports/overview", get(get_reports_overview))
        .route("/reports", get(get_reports))
        .route("/reports/{report_type}/{period_start}", get(get_report_detail))
        .route("/activity/summary", get(get_activity_summary))
        .route("/auth/collector-token", post(post_collector_token))
        // Axum has a small default body limit; override to allow screenshot zips.
        .layer(DefaultBodyLimit::max(state.cfg.max_upload_bytes))
        .layer(RequestBodyLimitLayer::new(state.cfg.max_upload_bytes))
        .layer(axum::middleware::from_fn_with_state(middleware_state, auth_middleware))
        .with_state(state.clone());

    Router::new()
        .route("/health", get(health))
        .merge(authed)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn health() -> impl IntoResponse {
    (StatusCode::OK, "ok")
}

#[derive(Debug, Serialize)]
struct JobAcceptedResponse {
    job_id: String,
    status: String,
}

async fn post_report_log(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    token_meta: Option<Extension<CollectorTokenMeta>>,
    headers: HeaderMap,
    multipart: Result<Multipart, MultipartRejection>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let ct = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("<missing>")
        .to_string();
    let cl = headers
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("<missing>")
        .to_string();

    let mut multipart = match multipart {
        Ok(v) => v,
        Err(e) => {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("multipart parse error (extractor): {e} (content-type={ct}, content-length={cl})"),
            ));
        }
    };

    if let (AuthKind::CollectorToken, Some(Extension(meta))) = (kind, token_meta) {
        // Best-effort; ignore errors.
        let _ = collector_tokens::touch_last_used(&state.pool, meta.id).await;
    }

    if ctx.org_role != OrgRole::Admin && ctx.org_role != OrgRole::Member {
        return Err((StatusCode::FORBIDDEN, "forbidden".to_string()));
    }

    let job_id = Uuid::new_v4();
    let paths = uploads::create_job_upload_dir(&state.cfg.uploads_dir, job_id)
        .await
        .map_err(internal_err)?;

    let mut window_start: Option<DateTime<Utc>> = None;
    let mut window_end: Option<DateTime<Utc>> = None;
    let mut got_events = false;
    let mut got_zip = false;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                format!(
                    "multipart parse error (next_field): {e} (content-type={ct}, content-length={cl})"
                ),
            )
        })?
    {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "window_start" => {
                let v = field.text().await.map_err(bad_req_err)?;
                window_start = Some(parse_ts(&v).map_err(bad_req_err)?);
            }
            "window_end" => {
                let v = field.text().await.map_err(bad_req_err)?;
                window_end = Some(parse_ts(&v).map_err(bad_req_err)?);
            }
            "events_jsonl" => {
                uploads::write_stream_to_file(field, &paths.events_jsonl, state.cfg.max_upload_bytes)
                    .await
                    .map_err(|e| {
                        (
                            StatusCode::BAD_REQUEST,
                            format!(
                                "failed reading multipart field events_jsonl: {e} (content-type={ct}, content-length={cl})"
                            ),
                        )
                    })?;
                got_events = true;
            }
            "screenshots_zip" => {
                uploads::write_stream_to_file(
                    field,
                    &paths.screenshots_zip,
                    state.cfg.max_upload_bytes,
                )
                .await
                .map_err(|e| {
                    (
                        StatusCode::BAD_REQUEST,
                        format!(
                            "failed reading multipart field screenshots_zip: {e} (content-type={ct}, content-length={cl})"
                        ),
                    )
                })?;
                got_zip = true;
            }
            _ => {
                // Ignore unknown fields for forward-compat.
            }
        }
    }

    let window_start = window_start.ok_or_else(|| (StatusCode::BAD_REQUEST, "missing window_start".to_string()))?;
    let window_end = window_end.ok_or_else(|| (StatusCode::BAD_REQUEST, "missing window_end".to_string()))?;
    if window_end <= window_start {
        return Err((StatusCode::BAD_REQUEST, "window_end must be after window_start".to_string()));
    }
    if !got_events {
        return Err((StatusCode::BAD_REQUEST, "missing events_jsonl".to_string()));
    }
    if !got_zip {
        return Err((StatusCode::BAD_REQUEST, "missing screenshots_zip".to_string()));
    }

    jobs::insert_job(
        &state.pool,
        job_id,
        &ctx.org_id,
        &ctx.user_id,
        window_start,
        window_end,
        paths.dir.to_string_lossy().as_ref(),
    )
    .await
    .map_err(internal_err)?;

    info!("queued job {job_id} org={} user={}", ctx.org_id, ctx.user_id);
    Ok((StatusCode::ACCEPTED, Json(JobAcceptedResponse { job_id: job_id.to_string(), status: "queued".to_string() })))
}

async fn get_job(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    token_meta: Option<Extension<CollectorTokenMeta>>,
    Path(job_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    if let (AuthKind::CollectorToken, Some(Extension(meta))) = (kind, token_meta) {
        let _ = collector_tokens::touch_last_used(&state.pool, meta.id).await;
    }

    let job_id = job_id.parse::<Uuid>().map_err(bad_req_err)?;
    let job = jobs::get_job(&state.pool, job_id).await.map_err(internal_err)?;
    let Some(job) = job else {
        return Err((StatusCode::NOT_FOUND, "not found".to_string()));
    };

    if job.org_id != ctx.org_id {
        return Err((StatusCode::NOT_FOUND, "not found".to_string()));
    }
    if job.user_id != ctx.user_id && ctx.org_role != OrgRole::Admin {
        return Err((StatusCode::FORBIDDEN, "forbidden".to_string()));
    }

    let resp = jobs::JobStatusResponse {
        job_id: job.id.to_string(),
        status: job.status.as_str().to_string(),
        error: job.error,
        log_entry_id: job.log_entry_id.map(|id| id.to_string()),
    };
    Ok(Json(resp))
}

#[derive(Debug, Deserialize)]
struct LogsMeQuery {
    from: Option<String>,
    to: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct ReportsQuery {
    #[serde(rename = "type")]
    report_type: String,
    from: Option<String>,
    to: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct ActivitySummaryQuery {
    #[serde(rename = "type")]
    report_type: String,
    anchor: Option<String>,
}

#[derive(Debug, Serialize)]
struct LogEntryResponse {
    id: String,
    window_start: String,
    window_end: String,
    summary: String,
    created_at: String,
}

async fn get_logs_me(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<LogsMeQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    if kind != AuthKind::ClerkJwt {
        return Err((StatusCode::FORBIDDEN, "forbidden".to_string()));
    }

    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let from = q
        .from
        .as_deref()
        .map(parse_ts)
        .transpose()
        .map_err(bad_req_err)?;
    let to = q
        .to
        .as_deref()
        .map(parse_ts)
        .transpose()
        .map_err(bad_req_err)?;

    let rows = sqlx::query(
        r#"
        SELECT id, window_start, window_end, summary, created_at
        FROM log_entries
        WHERE org_id = $1 AND user_id = $2
          AND ($3::timestamptz IS NULL OR window_start >= $3)
          AND ($4::timestamptz IS NULL OR window_end <= $4)
        ORDER BY window_start DESC
        LIMIT $5
        "#,
    )
    .bind(&ctx.org_id)
    .bind(&ctx.user_id)
    .bind(from)
    .bind(to)
    .bind(limit)
    .fetch_all(&state.pool)
    .await
    .map_err(internal_err)?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let id: Uuid = r.try_get("id").map_err(internal_err)?;
        let window_start: DateTime<Utc> = r.try_get("window_start").map_err(internal_err)?;
        let window_end: DateTime<Utc> = r.try_get("window_end").map_err(internal_err)?;
        let summary: String = r.try_get("summary").map_err(internal_err)?;
        let created_at: DateTime<Utc> = r.try_get("created_at").map_err(internal_err)?;
        out.push(LogEntryResponse {
            id: id.to_string(),
            window_start: window_start.to_rfc3339(),
            window_end: window_end.to_rfc3339(),
            summary,
            created_at: created_at.to_rfc3339(),
        });
    }

    Ok(Json(out))
}

async fn get_reports_overview(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let overview = productivity::get_reports_overview(&state.pool, &ctx.org_id, &ctx.user_id)
        .await
        .map_err(internal_err)?;
    Ok(Json(overview))
}

async fn get_reports(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<ReportsQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let report_type = parse_report_type(&q.report_type)?;
    let from = q.from.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?;
    let to = q.to.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?;
    let limit = q.limit.unwrap_or(24).clamp(1, 120);

    let reports = productivity::list_reports(
        &state.pool,
        report_type,
        &ctx.org_id,
        &ctx.user_id,
        from,
        to,
        limit,
    )
    .await
    .map_err(internal_err)?;

    Ok(Json(reports))
}

async fn get_report_detail(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Path((report_type_s, period_start_s)): Path<(String, String)>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let report_type = parse_report_type(&report_type_s)?;
    let period_start = parse_ts(&period_start_s).map_err(bad_req_err)?;

    let detail = productivity::get_report_detail(
        &state.pool,
        report_type,
        &ctx.org_id,
        &ctx.user_id,
        period_start,
    )
    .await
    .map_err(internal_err)?;

    let Some(detail) = detail else {
        return Err((StatusCode::NOT_FOUND, "not found".to_string()));
    };

    Ok(Json(detail))
}

async fn get_activity_summary(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<ActivitySummaryQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let report_type = parse_report_type(&q.report_type)?;
    let anchor = q
        .anchor
        .as_deref()
        .map(parse_ts)
        .transpose()
        .map_err(bad_req_err)?
        .unwrap_or_else(Utc::now);

    let summary = productivity::get_activity_summary(
        &state.pool,
        report_type,
        &ctx.org_id,
        &ctx.user_id,
        anchor,
    )
    .await
    .map_err(internal_err)?;

    Ok(Json(summary))
}

#[derive(Debug, Deserialize)]
struct MintCollectorTokenRequest {
    name: Option<String>,
}

#[derive(Debug, Serialize)]
struct MintCollectorTokenResponse {
    token_id: String,
    token: String,
}

async fn post_collector_token(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Json(req): Json<MintCollectorTokenRequest>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    if kind != AuthKind::ClerkJwt {
        return Err((StatusCode::FORBIDDEN, "forbidden".to_string()));
    }

    let inserted = collector_tokens::insert_collector_token(&state.pool, &ctx, req.name.as_deref())
        .await
        .map_err(internal_err)?;
    Ok(Json(MintCollectorTokenResponse {
        token_id: inserted.id.to_string(),
        token: inserted.raw_token,
    }))
}

fn parse_ts(s: &str) -> Result<DateTime<Utc>, String> {
    DateTime::parse_from_rfc3339(s)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|e| e.to_string())
}

fn parse_report_type(s: &str) -> Result<ReportType, (StatusCode, String)> {
    ReportType::parse(s)
        .ok_or_else(|| (StatusCode::BAD_REQUEST, format!("invalid report type: {s}")))
}

fn require_clerk(kind: AuthKind) -> Result<(), (StatusCode, String)> {
    if kind != AuthKind::ClerkJwt {
        return Err((StatusCode::FORBIDDEN, "forbidden".to_string()));
    }
    Ok(())
}

fn bad_req_err<E: std::fmt::Display>(e: E) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, e.to_string())
}

fn internal_err<E: std::fmt::Display>(e: E) -> (StatusCode, String) {
    warn!("internal error: {e}");
    (StatusCode::INTERNAL_SERVER_ERROR, "internal error".to_string())
}
