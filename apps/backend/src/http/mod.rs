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
use serde_json::json;
use sqlx::PgPool;
use sqlx::Row;
use tower_http::{limit::RequestBodyLimitLayer, trace::TraceLayer};
use tracing::{info, warn};
use uuid::Uuid;

use crate::{
    activity,
    auth::{auth_middleware, AuthContext, AuthKind, AuthMiddlewareState, AuthState, CollectorTokenMeta, OrgRole},
    chat,
    chat_reports,
    collector_tokens,
    config::AppConfig,
    jobs,
    report_periods::ReportType,
    teams,
    uploads,
};

#[derive(Clone)]
pub struct ApiState {
    pub cfg: Arc<AppConfig>,
    pub pool: PgPool,
    pub http: reqwest::Client,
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
        .route("/activity/assets/{asset_id}", get(get_activity_asset))
        .route("/pulse/overview", get(get_pulse_overview))
        .route("/pulse/timeline", get(get_pulse_timeline))
        .route("/pulse/log", get(get_pulse_log))
        .route("/pulse/bottlenecks", get(get_pulse_bottlenecks))
        .route("/pulse/kpis", get(get_pulse_kpis))
        .route("/pulse/screenshots", get(get_pulse_screenshots))
        .route("/signal/overview", get(get_signal_overview))
        .route("/signal/members", get(get_signal_members))
        .route("/signal/heatmap", get(get_signal_heatmap))
        .route("/signal/bottlenecks", get(get_signal_bottlenecks))
        .route("/signal/alerts", get(get_signal_alerts))
        .route("/signal/velocity", get(get_signal_velocity))
        .route("/signal/member/{user_id}", get(get_signal_member))
        .route("/signal/screenshot/{frame_id}/reveal", post(post_signal_screenshot_reveal))
        .route("/chat", post(post_chat))
        .route("/reports/query-logs", post(post_reports_query_logs))
        .route("/reports/query-llm", post(post_reports_query_llm))
        .route("/chat-reports", get(get_chat_reports))
        .route("/chat-reports/{report_id}", get(get_chat_report).delete(delete_chat_report))
        .route("/teams", get(get_teams).post(post_team))
        .route("/teams/{team_id}", axum::routing::delete(delete_team))
        .route("/teams/{team_id}/members", get(get_team_members).post(post_team_member))
        .route("/teams/{team_id}/members/{user_id}", axum::routing::put(put_team_member).delete(delete_team_member))
        .route("/dev/seed-sample", post(post_dev_seed_sample))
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
    if job.user_id != ctx.user_id && !ctx.org_role.can_view_others() {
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
struct PulseQuery {
    #[serde(rename = "type")]
    report_type: Option<String>,
    anchor: Option<String>,
    compare: Option<bool>,
    category: Option<String>,
    search: Option<String>,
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

async fn get_activity_asset(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Path(asset_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let asset_id = asset_id.parse::<Uuid>().map_err(bad_req_err)?;
    let Some((mime_type, bytes)) = activity::get_asset_bytes(&state.pool, &ctx, asset_id)
        .await
        .map_err(internal_err)? else {
        return Err((StatusCode::NOT_FOUND, "not found".to_string()));
    };
    Ok(([(axum::http::header::CONTENT_TYPE, mime_type)], bytes))
}

async fn get_pulse_overview(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<PulseQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let report_type = q.report_type.as_deref().map(parse_report_type).transpose()?.unwrap_or(ReportType::Daily);
    let anchor = q.anchor.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?.unwrap_or_else(Utc::now);
    let data = activity::get_pulse_overview(&state.pool, &ctx.org_id, &ctx.user_id, report_type, anchor, q.compare.unwrap_or(false))
        .await
        .map_err(internal_err)?;
    Ok(Json(data))
}

async fn get_pulse_timeline(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<PulseQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let anchor = q.anchor.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?.unwrap_or_else(Utc::now);
    let data = activity::get_pulse_timeline(&state.pool, &ctx.org_id, &ctx.user_id, anchor)
        .await
        .map_err(internal_err)?;
    Ok(Json(data))
}

async fn get_pulse_log(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<PulseQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let report_type = q.report_type.as_deref().map(parse_report_type).transpose()?.unwrap_or(ReportType::Daily);
    let anchor = q.anchor.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?.unwrap_or_else(Utc::now);
    let data = activity::get_pulse_log(
        &state.pool,
        &ctx.org_id,
        &ctx.user_id,
        report_type,
        anchor,
        q.category.as_deref(),
        q.search.as_deref(),
    )
    .await
    .map_err(internal_err)?;
    Ok(Json(data))
}

async fn get_pulse_bottlenecks(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<PulseQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let report_type = q.report_type.as_deref().map(parse_report_type).transpose()?.unwrap_or(ReportType::Daily);
    let anchor = q.anchor.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?.unwrap_or_else(Utc::now);
    let data = activity::get_pulse_bottlenecks(&state.pool, &ctx.org_id, &ctx.user_id, report_type, anchor)
        .await
        .map_err(internal_err)?;
    Ok(Json(data))
}

async fn get_pulse_kpis(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<PulseQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let report_type = q.report_type.as_deref().map(parse_report_type).transpose()?.unwrap_or(ReportType::Daily);
    let anchor = q.anchor.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?.unwrap_or_else(Utc::now);
    let data = activity::get_pulse_kpis(&state.pool, &ctx.org_id, &ctx.user_id, report_type, anchor)
        .await
        .map_err(internal_err)?;
    Ok(Json(data))
}

async fn get_pulse_screenshots(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<PulseQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let report_type = q.report_type.as_deref().map(parse_report_type).transpose()?.unwrap_or(ReportType::Daily);
    let anchor = q.anchor.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?.unwrap_or_else(Utc::now);
    let data = activity::get_pulse_screenshots(&state.pool, &ctx.org_id, &ctx.user_id, report_type, anchor, false)
        .await
        .map_err(internal_err)?;
    Ok(Json(data))
}

async fn get_signal_overview(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<PulseQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_signal_access(kind, &ctx)?;
    let visible = resolve_visible_users(&state.pool, &ctx).await?;
    let report_type = q.report_type.as_deref().map(parse_report_type).transpose()?.unwrap_or(ReportType::Daily);
    let anchor = q.anchor.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?.unwrap_or_else(Utc::now);
    let data = activity::get_signal_overview(&state.pool, &ctx.org_id, report_type, anchor, visible.as_deref())
        .await
        .map_err(internal_err)?;
    Ok(Json(data))
}

async fn get_signal_members(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<PulseQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_signal_access(kind, &ctx)?;
    let visible = resolve_visible_users(&state.pool, &ctx).await?;
    let report_type = q.report_type.as_deref().map(parse_report_type).transpose()?.unwrap_or(ReportType::Daily);
    let anchor = q.anchor.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?.unwrap_or_else(Utc::now);
    let data = activity::get_signal_members(&state.pool, &ctx.org_id, report_type, anchor, visible.as_deref())
        .await
        .map_err(internal_err)?;
    Ok(Json(data))
}

async fn get_signal_heatmap(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<PulseQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_signal_access(kind, &ctx)?;
    let visible = resolve_visible_users(&state.pool, &ctx).await?;
    let report_type = q.report_type.as_deref().map(parse_report_type).transpose()?.unwrap_or(ReportType::Daily);
    let anchor = q.anchor.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?.unwrap_or_else(Utc::now);
    let data = activity::get_signal_heatmap(&state.pool, &ctx.org_id, report_type, anchor, visible.as_deref())
        .await
        .map_err(internal_err)?;
    Ok(Json(data))
}

async fn get_signal_bottlenecks(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<PulseQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_signal_access(kind, &ctx)?;
    let visible = resolve_visible_users(&state.pool, &ctx).await?;
    let report_type = q.report_type.as_deref().map(parse_report_type).transpose()?.unwrap_or(ReportType::Daily);
    let anchor = q.anchor.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?.unwrap_or_else(Utc::now);
    let data = activity::get_signal_bottlenecks(&state.pool, &ctx.org_id, report_type, anchor, visible.as_deref())
        .await
        .map_err(internal_err)?;
    Ok(Json(data))
}

async fn get_signal_alerts(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<PulseQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_signal_access(kind, &ctx)?;
    let visible = resolve_visible_users(&state.pool, &ctx).await?;
    let report_type = q.report_type.as_deref().map(parse_report_type).transpose()?.unwrap_or(ReportType::Daily);
    let anchor = q.anchor.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?.unwrap_or_else(Utc::now);
    let data = activity::get_signal_alerts(&state.pool, &ctx.org_id, report_type, anchor, visible.as_deref())
        .await
        .map_err(internal_err)?;
    Ok(Json(data))
}

async fn get_signal_velocity(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(q): Query<PulseQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_signal_access(kind, &ctx)?;
    let visible = resolve_visible_users(&state.pool, &ctx).await?;
    let report_type = q.report_type.as_deref().map(parse_report_type).transpose()?.unwrap_or(ReportType::Daily);
    let anchor = q.anchor.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?.unwrap_or_else(Utc::now);
    let data = activity::get_signal_velocity(&state.pool, &ctx.org_id, report_type, anchor, visible.as_deref())
        .await
        .map_err(internal_err)?;
    Ok(Json(data))
}

async fn get_signal_member(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Path(target_user_id): Path<String>,
    Query(q): Query<PulseQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_signal_access(kind, &ctx)?;
    let visible = resolve_visible_users(&state.pool, &ctx).await?;
    // If visible is Some, check the target user is in the allowed list
    if let Some(ref ids) = visible {
        if !ids.contains(&target_user_id) {
            return Err((StatusCode::FORBIDDEN, "forbidden".to_string()));
        }
    }
    let report_type = q.report_type.as_deref().map(parse_report_type).transpose()?.unwrap_or(ReportType::Daily);
    let anchor = q.anchor.as_deref().map(parse_ts).transpose().map_err(bad_req_err)?.unwrap_or_else(Utc::now);
    let data = activity::get_signal_member_view(&state.pool, &ctx.org_id, &target_user_id, report_type, anchor)
        .await
        .map_err(internal_err)?;
    Ok(Json(data))
}

async fn post_signal_screenshot_reveal(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Path(frame_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_signal_access(kind, &ctx)?;
    let frame_id = frame_id.parse::<Uuid>().map_err(bad_req_err)?;
    let asset_id = activity::reveal_manager_screenshot(&state.pool, &ctx, frame_id)
        .await
        .map_err(internal_err)?;
    Ok(Json(json!({ "asset_id": asset_id.map(|id| id.to_string()) })))
}

async fn post_dev_seed_sample(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_admin(kind, &ctx)?;

    let result = activity::seed_sample_activity(&state.pool, &state.cfg, &ctx)
        .await
        .map_err(internal_err)?;
    Ok(Json(result))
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

// ── Team management endpoints ──────────────────────────────────────────

async fn get_teams(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let data = teams::list_teams(&state.pool, &ctx.org_id)
        .await
        .map_err(internal_err)?;
    Ok(Json(data))
}

async fn post_team(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Json(req): Json<teams::CreateTeamRequest>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_admin(kind, &ctx)?;
    let team = teams::create_team(&state.pool, &ctx.org_id, &req.name)
        .await
        .map_err(internal_err)?;
    Ok((StatusCode::CREATED, Json(team)))
}

async fn delete_team(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Path(team_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_admin(kind, &ctx)?;
    let team_id = team_id.parse::<Uuid>().map_err(bad_req_err)?;
    let deleted = teams::delete_team(&state.pool, &ctx.org_id, team_id)
        .await
        .map_err(internal_err)?;
    if !deleted {
        return Err((StatusCode::NOT_FOUND, "not found".to_string()));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn get_team_members(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Path(team_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let team_id = team_id.parse::<Uuid>().map_err(bad_req_err)?;
    let data = teams::list_team_members(&state.pool, &ctx.org_id, team_id)
        .await
        .map_err(internal_err)?;
    Ok(Json(data))
}

async fn post_team_member(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Path(team_id): Path<String>,
    Json(req): Json<teams::AddTeamMemberRequest>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_admin(kind, &ctx)?;
    let team_id = team_id.parse::<Uuid>().map_err(bad_req_err)?;
    let role = req.role.as_deref().unwrap_or("member");
    if role != "member" {
        return Err((StatusCode::BAD_REQUEST, "role must be 'member'".to_string()));
    }
    teams::add_team_member(&state.pool, &ctx.org_id, team_id, &req.user_id, role)
        .await
        .map_err(internal_err)?;
    Ok(StatusCode::CREATED)
}

async fn put_team_member(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Path((team_id, user_id)): Path<(String, String)>,
    Json(req): Json<teams::UpdateTeamMemberRequest>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_admin(kind, &ctx)?;
    let team_id = team_id.parse::<Uuid>().map_err(bad_req_err)?;
    if req.role != "member" {
        return Err((StatusCode::BAD_REQUEST, "role must be 'member'".to_string()));
    }
    let updated = teams::update_team_member_role(&state.pool, &ctx.org_id, team_id, &user_id, &req.role)
        .await
        .map_err(internal_err)?;
    if !updated {
        return Err((StatusCode::NOT_FOUND, "not found".to_string()));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_team_member(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Path((team_id, user_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_admin(kind, &ctx)?;
    let team_id = team_id.parse::<Uuid>().map_err(bad_req_err)?;
    let removed = teams::remove_team_member(&state.pool, &ctx.org_id, team_id, &user_id)
        .await
        .map_err(internal_err)?;
    if !removed {
        return Err((StatusCode::NOT_FOUND, "not found".to_string()));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn post_chat(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Json(body): Json<chat::ChatRequestBody>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;

    let (tx, mut rx) = tokio::sync::mpsc::channel::<chat::ChatEvent>(32);
    let pool = state.pool.clone();
    let cfg = state.cfg.openrouter.clone();
    let http = state.http.clone();
    let org_id = ctx.org_id.clone();
    let req = chat::ChatRequest {
        body,
        org_role: ctx.org_role,
        user_id: ctx.user_id.clone(),
    };

    tokio::spawn(async move {
        chat::handle_chat_stream(pool, cfg, http, org_id, req, tx).await;
    });

    let stream = async_stream::stream! {
        while let Some(event) = rx.recv().await {
            let mut line = serde_json::to_string(&event).unwrap_or_default();
            line.push('\n');
            yield Ok::<_, std::convert::Infallible>(line);
        }
    };

    let body = axum::body::Body::from_stream(stream);
    Ok(axum::response::Response::builder()
        .header("content-type", "application/x-ndjson")
        .header("cache-control", "no-cache")
        .body(body)
        .unwrap())
}

// ── Report data endpoints (for client-side report components) ──

#[derive(Debug, Deserialize, Default)]
struct ReportQueryLogsBody {
    member: Option<String>,
    from: Option<String>,
    to: Option<String>,
    limit: Option<i64>,
}

async fn post_reports_query_logs(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    body: Option<Json<ReportQueryLogsBody>>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;

    let body = body.map(|Json(b)| b).unwrap_or_default();
    let member = body.member.as_deref().unwrap_or("");

    let result = if member.is_empty() {
        // No member specified — fetch logs for the current user directly.
        chat::fetch_logs_for_user(
            &state.pool,
            &ctx.org_id,
            &ctx.user_id,
            body.from.as_deref(),
            body.to.as_deref(),
            body.limit,
        )
        .await
    } else {
        chat::fetch_logs_for_member(
            &state.pool,
            &ctx.org_id,
            member,
            body.from.as_deref(),
            body.to.as_deref(),
            body.limit,
        )
        .await
    };

    let val: serde_json::Value = serde_json::from_str(&result).unwrap_or(json!({"error": "parse error"}));
    Ok(Json(val))
}

#[derive(Debug, Deserialize)]
struct ReportQueryLlmBody {
    prompt: String,
    system: Option<String>,
    response_format: Option<serde_json::Value>,
}

async fn post_reports_query_llm(
    State(state): State<ApiState>,
    Extension(_ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Json(body): Json<ReportQueryLlmBody>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;

    let api_key = state
        .cfg
        .openrouter
        .api_key
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| (StatusCode::SERVICE_UNAVAILABLE, "LLM not configured".to_string()))?;

    let system = body.system.as_deref().unwrap_or("You are a helpful data analysis assistant. Be concise.");

    let mut or_body = json!({
        "model": state.cfg.openrouter.chat_model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": body.prompt},
        ],
        "temperature": 0.3,
        "max_tokens": 1024,
    });

    if let Some(rf) = body.response_format {
        or_body["response_format"] = rf;
    }

    let resp = state.http
        .post("https://openrouter.ai/api/v1/chat/completions")
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Content-Type", "application/json")
        .header("HTTP-Referer", &state.cfg.openrouter.referer)
        .header("X-Title", &state.cfg.openrouter.title)
        .json(&or_body)
        .send()
        .await
        .map_err(internal_err)?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        warn!("OpenRouter query-llm failed {status}: {text}");
        return Err((StatusCode::BAD_GATEWAY, "LLM request failed".to_string()));
    }

    let or_resp: serde_json::Value = resp.json().await.map_err(internal_err)?;
    let content = or_resp
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
        .unwrap_or("")
        .to_string();

    Ok(Json(json!({"content": content})))
}

// ── Chat reports endpoints ──

#[derive(Debug, Deserialize)]
struct ChatReportsQuery {
    limit: Option<i64>,
}

async fn get_chat_reports(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Query(query): Query<ChatReportsQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let reports = chat_reports::list_for_user(&state.pool, &ctx.org_id, &ctx.user_id, limit)
        .await
        .map_err(internal_err)?;
    Ok(Json(json!({"reports": reports})))
}

async fn get_chat_report(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Path(report_id): Path<Uuid>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    match chat_reports::get_by_id(&state.pool, report_id, &ctx.org_id)
        .await
        .map_err(internal_err)?
    {
        Some(report) => Ok(Json(json!(report))),
        None => Err((StatusCode::NOT_FOUND, "Report not found".to_string())),
    }
}

async fn delete_chat_report(
    State(state): State<ApiState>,
    Extension(ctx): Extension<AuthContext>,
    Extension(kind): Extension<AuthKind>,
    Path(report_id): Path<Uuid>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    require_clerk(kind)?;
    let deleted = chat_reports::delete(&state.pool, report_id, &ctx.org_id)
        .await
        .map_err(internal_err)?;
    if deleted {
        Ok(Json(json!({"status": "deleted"})))
    } else {
        Err((StatusCode::NOT_FOUND, "Report not found".to_string()))
    }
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

fn require_admin(kind: AuthKind, ctx: &AuthContext) -> Result<(), (StatusCode, String)> {
    require_clerk(kind)?;
    if ctx.org_role != OrgRole::Admin {
        return Err((StatusCode::FORBIDDEN, "forbidden".to_string()));
    }
    Ok(())
}

/// Require Admin role for signal (team-view) endpoints.
fn require_signal_access(kind: AuthKind, ctx: &AuthContext) -> Result<(), (StatusCode, String)> {
    require_clerk(kind)?;
    if !ctx.org_role.can_view_others() {
        return Err((StatusCode::FORBIDDEN, "forbidden".to_string()));
    }
    Ok(())
}

/// Resolve the set of user IDs the caller is allowed to see.
async fn resolve_visible_users(
    pool: &PgPool,
    ctx: &AuthContext,
) -> Result<Option<Vec<String>>, (StatusCode, String)> {
    teams::visible_user_ids(pool, ctx).await.map_err(internal_err)
}

fn bad_req_err<E: std::fmt::Display>(e: E) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, e.to_string())
}

fn internal_err<E: std::fmt::Display>(e: E) -> (StatusCode, String) {
    warn!("internal error: {e}");
    (StatusCode::INTERNAL_SERVER_ERROR, "internal error".to_string())
}
