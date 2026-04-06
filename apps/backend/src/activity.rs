use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

use base64::prelude::{Engine as _, BASE64_STANDARD};
use chrono::{DateTime, Datelike, Duration, Timelike, Utc};
use chrono_tz::Tz;
use image::imageops::FilterType;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{
    auth::{AuthContext, OrgRole},
    config::AppConfig,
    jobs,
    report_periods::{self, Period, ReportType},
    timeline::ParsedWindow,
};

const DEFAULT_DEEP_WORK_TARGET_MINUTES_PER_DAY: i64 = 6 * 60;
const DEFAULT_AVG_FOCUS_BLOCK_TARGET_MINUTES: i64 = 60;
const DEFAULT_CONTEXT_SWITCH_THRESHOLD_PER_DAY: i64 = 20;

#[derive(Debug, Clone)]
struct StoredFrame {
    id: Uuid,
    captured_at: DateTime<Utc>,
    bundle_id: String,
    app_name: String,
    window_title: Option<String>,
    category: String,
    subcategory: Option<String>,
    task_label: String,
    confidence: f64,
    continuity_flag: bool,
    is_productive: bool,
}

#[derive(Debug, Clone)]
struct StoredSession {
    id: Uuid,
    started_at: DateTime<Utc>,
    ended_at: DateTime<Utc>,
    duration_seconds: i64,
    bundle_id: String,
    app_name: String,
    window_title: Option<String>,
    category: String,
    subcategory: Option<String>,
    task_label: String,
    confidence: f64,
    deep_work_qualified: bool,
    flow_state: bool,
    context_switches: i32,
    frame_count: i32,
    screenshot_count: i32,
    key_count: i64,
}

#[derive(Debug, Clone)]
struct AssetVariant {
    id: Uuid,
    variant: &'static str,
    mime_type: String,
    storage_path: String,
    width: Option<i32>,
    height: Option<i32>,
    byte_size: i64,
    sha256: String,
}

#[derive(Debug, Clone)]
struct AssetBundle {
    original: AssetVariant,
    thumbnail: AssetVariant,
    blurred: AssetVariant,
}

#[derive(Debug, Clone, Default)]
struct MetricAggregate {
    tracked_minutes: i64,
    deep_work_minutes: i64,
    engineering_minutes: i64,
    design_minutes: i64,
    research_minutes: i64,
    communication_minutes: i64,
    meeting_minutes: i64,
    shallow_work_minutes: i64,
    idle_minutes: i64,
    blocked_minutes: i64,
    context_switches: i64,
    flow_state_count: i64,
    sessions_count: i64,
    avg_focus_block_minutes: i64,
    best_focus_block_minutes: i64,
    focused_session_count: i64,
    current_streak_days: i64,
}

#[derive(Debug, Serialize, Clone)]
pub struct PeriodScope {
    #[serde(rename = "type")]
    pub report_type: String,
    pub period_start: String,
    pub period_end: String,
    pub period_key: String,
    pub tz: String,
}

#[derive(Debug, Serialize, Clone)]
pub struct MetricSnapshot {
    pub focus_score: Option<f64>,
    pub tracked_minutes: i64,
    pub deep_work_minutes: i64,
    pub engineering_minutes: i64,
    pub design_minutes: i64,
    pub research_minutes: i64,
    pub communication_minutes: i64,
    pub meeting_minutes: i64,
    pub shallow_work_minutes: i64,
    pub idle_minutes: i64,
    pub blocked_minutes: i64,
    pub context_switches: i64,
    pub flow_state_count: i64,
    pub sessions_count: i64,
    pub avg_focus_block_minutes: i64,
    pub best_focus_block_minutes: i64,
    pub focused_session_count: i64,
    pub streak_days: i64,
    pub working_minutes: i64,
    pub productive_minutes: i64,
}

#[derive(Debug, Serialize)]
pub struct PulseOverview {
    pub scope: PeriodScope,
    pub metrics: MetricSnapshot,
    pub compare: Option<MetricSnapshot>,
    pub focus_delta: Option<f64>,
    pub intensity: String,
    pub bottleneck_hint: String,
}

#[derive(Debug, Serialize)]
pub struct PulseTimeline {
    pub scope: PeriodScope,
    pub current_time: String,
    pub sessions: Vec<SessionRow>,
    pub rows: i32,
}

#[derive(Debug, Serialize)]
pub struct SessionRow {
    pub id: String,
    pub started_at: String,
    pub ended_at: String,
    pub duration_minutes: i64,
    pub app_name: String,
    pub window_title: Option<String>,
    pub category: String,
    pub subcategory: Option<String>,
    pub task_label: String,
    pub confidence: f64,
    pub deep_work_qualified: bool,
    pub flow_state: bool,
    pub context_switches: i32,
    pub key_count: i64,
}

#[derive(Debug, Serialize)]
pub struct PulseLog {
    pub scope: PeriodScope,
    pub sessions: Vec<SessionRow>,
    pub total: usize,
}

#[derive(Debug, Serialize)]
pub struct BottleneckRow {
    pub id: String,
    #[serde(rename = "type")]
    pub bottleneck_type: String,
    pub severity: String,
    pub description: String,
    pub first_seen_at: String,
    pub last_seen_at: String,
    pub estimated_minutes_lost: i32,
    pub impact_score: f64,
    pub recommended_action: Option<String>,
    pub user_id: String,
}

#[derive(Debug, Serialize)]
pub struct PulseBottlenecks {
    pub scope: PeriodScope,
    pub items: Vec<BottleneckRow>,
}

#[derive(Debug, Serialize)]
pub struct KpiRow {
    pub id: String,
    pub label: String,
    pub current: f64,
    pub target: f64,
    pub unit: String,
    pub status: String,
    pub progress: f64,
}

#[derive(Debug, Serialize)]
pub struct PulseKpis {
    pub scope: PeriodScope,
    pub items: Vec<KpiRow>,
}

#[derive(Debug, Serialize)]
pub struct ScreenshotRow {
    pub frame_id: String,
    pub captured_at: String,
    pub app_name: String,
    pub category: String,
    pub task_label: String,
    pub thumbnail_asset_id: Option<String>,
    pub blurred_asset_id: Option<String>,
    pub original_asset_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PulseScreenshots {
    pub scope: PeriodScope,
    pub items: Vec<ScreenshotRow>,
}

#[derive(Debug, Serialize)]
pub struct SignalOverview {
    pub scope: PeriodScope,
    pub team: MetricSnapshot,
    pub active_member_count: i64,
    pub focused_percent: f64,
    pub meeting_percent: f64,
    pub blocked_count: i64,
    pub sprint_progress_percent: f64,
}

#[derive(Debug, Serialize)]
pub struct SignalMemberCard {
    pub user_id: String,
    pub status: String,
    pub current_activity: String,
    pub focus_score: Option<f64>,
    pub deep_work_minutes: i64,
    pub tracked_minutes: i64,
    pub progress_ratio: f64,
    pub last_seen_at: Option<String>,
    pub primary_category: String,
}

#[derive(Debug, Serialize)]
pub struct SignalMembers {
    pub scope: PeriodScope,
    pub members: Vec<SignalMemberCard>,
}

#[derive(Debug, Serialize)]
pub struct HeatmapBucket {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Serialize)]
pub struct HeatmapCell {
    pub user_id: String,
    pub bucket_key: String,
    pub focus_score: Option<f64>,
    pub primary_category: String,
}

#[derive(Debug, Serialize)]
pub struct SignalHeatmap {
    pub scope: PeriodScope,
    pub buckets: Vec<HeatmapBucket>,
    pub cells: Vec<HeatmapCell>,
}

#[derive(Debug, Serialize)]
pub struct ManagerAlertRow {
    pub id: String,
    pub user_id: String,
    pub severity: String,
    #[serde(rename = "type")]
    pub alert_type: String,
    pub title: String,
    pub message: String,
    pub recommended_action: Option<String>,
    pub detected_at: String,
    pub last_seen_at: String,
}

#[derive(Debug, Serialize)]
pub struct SignalAlerts {
    pub scope: PeriodScope,
    pub items: Vec<ManagerAlertRow>,
}

#[derive(Debug, Serialize)]
pub struct VelocityPoint {
    pub key: String,
    pub label: String,
    pub focus_score: Option<f64>,
    pub tracked_minutes: i64,
}

#[derive(Debug, Serialize)]
pub struct SignalVelocity {
    pub scope: PeriodScope,
    pub points: Vec<VelocityPoint>,
}

#[derive(Debug, Serialize)]
pub struct SignalMemberView {
    pub user_id: String,
    pub overview: PulseOverview,
    pub timeline: PulseTimeline,
    pub bottlenecks: PulseBottlenecks,
    pub screenshots: PulseScreenshots,
}

#[derive(Debug, Serialize)]
pub struct SeedSampleResult {
    pub seeded_users: usize,
    pub anchor: String,
}

pub async fn seed_sample_activity(pool: &PgPool, cfg: &AppConfig, ctx: &AuthContext) -> anyhow::Result<SeedSampleResult> {
    let now = Utc::now();
    let sample_png = BASE64_STANDARD.decode(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/w8AAn8B9p8c0QAAAABJRU5ErkJggg==",
    )?;

    let mut plans = vec![SampleUserPlan {
        user_id: ctx.user_id.clone(),
        windows: vec![
            sample_window(
                now - Duration::hours(6),
                now - Duration::hours(4),
                "com.todesktop.230313mzl4w4u92",
                "Cursor",
                Some("activity.rs - Cursor"),
                "Shipped the new activity foundation and validated the ingestion pipeline.",
                320,
            ),
            sample_window(
                now - Duration::hours(3) - Duration::minutes(45),
                now - Duration::hours(3),
                "com.tinyspeck.slackmacgap",
                "Slack",
                Some("Engineering sync"),
                "Cleared unblockers and coordinated a handoff in Slack.",
                42,
            ),
            sample_window(
                now - Duration::hours(2) - Duration::minutes(30),
                now - Duration::hours(1),
                "com.google.Chrome",
                "GitHub",
                Some("PR review and deployment notes"),
                "Reviewed the PR trail and captured deployment notes for the release.",
                88,
            ),
        ],
    }];

    if ctx.org_role == OrgRole::Admin {
        plans.push(SampleUserPlan {
            user_id: "sample_engineer".to_string(),
            windows: vec![
                sample_window(
                    now - Duration::hours(7),
                    now - Duration::hours(4),
                    "us.zoom.xos",
                    "Zoom",
                    Some("Weekly planning"),
                    "Planning and coordination across the team.",
                    0,
                ),
                sample_window(
                    now - Duration::hours(3) - Duration::minutes(30),
                    now - Duration::hours(1),
                    "com.google.Chrome",
                    "GitHub",
                    Some("Waiting on review"),
                    "Blocked on an external review and waiting for feedback.",
                    18,
                ),
            ],
        });
        plans.push(SampleUserPlan {
            user_id: "sample_designer".to_string(),
            windows: vec![
                sample_window(
                    now - Duration::hours(5) - Duration::minutes(30),
                    now - Duration::hours(3) - Duration::minutes(30),
                    "com.figma.Desktop",
                    "Figma",
                    Some("Dashboard density pass"),
                    "Refined the dashboard density and layout rhythm in Figma.",
                    96,
                ),
                sample_window(
                    now - Duration::hours(2) - Duration::minutes(45),
                    now - Duration::hours(1) - Duration::minutes(45),
                    "com.apple.ScreenSaver.Engine",
                    "Screen Saver",
                    Some("Away from desk"),
                    "Away from the machine during a long idle stretch.",
                    0,
                ),
            ],
        });
    }

    let recommended_anchor = plans
        .iter()
        .flat_map(|plan| plan.windows.iter().map(|window| window.end))
        .max()
        .unwrap_or(now);
    for plan in &plans {
        for window in &plan.windows {
            let job = sample_job(ctx, &plan.user_id, window.start, window.end);
            clear_existing_window(pool, &job).await?;

            let parsed = parsed_window_from_sample(window);
            let mut frames = Vec::with_capacity(parsed.screenshots.len());
            let mut frame_assets = HashMap::new();
            let task_label = derive_task_label(&window.summary);
            let mut previous: Option<(&str, &str, Option<&str>)> = None;

            for screenshot in &parsed.screenshots {
                let classification =
                    classify_frame(&screenshot.bundle_id, &screenshot.app_name, screenshot.window_title.as_deref());
                let continuity_flag = previous
                    .map(|(bundle_id, app_name, window_title)| {
                        bundle_id == screenshot.bundle_id
                            && app_name == screenshot.app_name
                            && window_title == screenshot.window_title.as_deref()
                    })
                    .unwrap_or(false);
                let frame_id = Uuid::new_v4();
                let assets = persist_assets(cfg, &job, &screenshot.id, &sample_png, "image/png").await?;
                frame_assets.insert(frame_id, assets);
                frames.push(StoredFrame {
                    id: frame_id,
                    captured_at: screenshot.ts,
                    bundle_id: screenshot.bundle_id.clone(),
                    app_name: screenshot.app_name.clone(),
                    window_title: screenshot.window_title.clone(),
                    category: classification.category.to_string(),
                    subcategory: classification.subcategory.map(ToString::to_string),
                    task_label: task_label.clone(),
                    confidence: classification.confidence,
                    continuity_flag,
                    is_productive: classification.is_productive,
                });
                previous = Some((
                    screenshot.bundle_id.as_str(),
                    screenshot.app_name.as_str(),
                    screenshot.window_title.as_deref(),
                ));
            }

            insert_assets_and_frames(pool, &job, &frames, &frame_assets).await?;
            let sessions = build_sessions(&parsed, &frames, job.window_end);
            insert_sessions(pool, &job, &sessions).await?;
        }

        let latest_anchor = plan.windows.iter().map(|window| window.end).max().unwrap_or(now);
        recompute_user_metrics(pool, &ctx.org_id, &plan.user_id, latest_anchor).await?;
        rebuild_daily_bottlenecks(pool, &ctx.org_id, &plan.user_id, latest_anchor).await?;
    }

    recompute_org_metrics(pool, &ctx.org_id, now).await?;
    Ok(SeedSampleResult {
        seeded_users: plans.len(),
        anchor: recommended_anchor.to_rfc3339(),
    })
}

pub async fn persist_activity_window(
    pool: &PgPool,
    cfg: &AppConfig,
    job: &jobs::Job,
    parsed: &ParsedWindow,
    zip_path: &Path,
    window_summary: &str,
) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(&cfg.activity_assets_dir).await?;

    clear_existing_window(pool, job).await?;

    let mut archive = ActivityZipArchive::open(zip_path)?;
    let mut frames: Vec<StoredFrame> = Vec::new();
    let mut frame_assets: HashMap<Uuid, AssetBundle> = HashMap::new();
    let task_label = derive_task_label(window_summary);

    let mut previous: Option<(&str, &str, Option<&str>)> = None;
    for screenshot in &parsed.screenshots {
        let classification =
            classify_frame(&screenshot.bundle_id, &screenshot.app_name, screenshot.window_title.as_deref());
        let continuity_flag = previous
            .map(|(bundle_id, app_name, window_title)| {
                bundle_id == screenshot.bundle_id
                    && app_name == screenshot.app_name
                    && window_title == screenshot.window_title.as_deref()
            })
            .unwrap_or(false);

        let frame_id = Uuid::new_v4();
        let assets = if let Some((bytes, mime)) = archive.read_bytes(&screenshot.id)? {
            Some(persist_assets(cfg, job, &screenshot.id, &bytes, &mime).await?)
        } else {
            None
        };

        if let Some(bundle) = assets.clone() {
            frame_assets.insert(frame_id, bundle);
        }

        frames.push(StoredFrame {
            id: frame_id,
            captured_at: screenshot.ts,
            bundle_id: screenshot.bundle_id.clone(),
            app_name: screenshot.app_name.clone(),
            window_title: screenshot.window_title.clone(),
            category: classification.category.to_string(),
            subcategory: classification.subcategory.map(ToString::to_string),
            task_label: task_label.clone(),
            confidence: classification.confidence,
            continuity_flag,
            is_productive: classification.is_productive,
        });

        previous = Some((
            screenshot.bundle_id.as_str(),
            screenshot.app_name.as_str(),
            screenshot.window_title.as_deref(),
        ));
    }

    insert_assets_and_frames(pool, job, &frames, &frame_assets).await?;

    let sessions = build_sessions(parsed, &frames, job.window_end);
    insert_sessions(pool, job, &sessions).await?;

    recompute_user_metrics(pool, &job.org_id, &job.user_id, job.window_start).await?;
    recompute_org_metrics(pool, &job.org_id, job.window_start).await?;
    rebuild_daily_bottlenecks(pool, &job.org_id, &job.user_id, job.window_start).await?;

    Ok(())
}

pub async fn cleanup_expired_assets(pool: &PgPool, cfg: &AppConfig) -> anyhow::Result<()> {
    let cutoff = Utc::now() - Duration::days(cfg.screenshot_retention_days.max(1));
    let rows = sqlx::query(
        r#"
        SELECT id, storage_path
        FROM screenshot_assets
        WHERE created_at < $1
        ORDER BY created_at ASC
        LIMIT 200
        "#,
    )
    .bind(cutoff)
    .fetch_all(pool)
    .await?;

    for row in rows {
        let asset_id: Uuid = row.try_get("id")?;
        let storage_path: String = row.try_get("storage_path")?;

        sqlx::query(
            r#"
            UPDATE activity_frames
            SET
              original_asset_id = CASE WHEN original_asset_id = $1 THEN NULL ELSE original_asset_id END,
              thumbnail_asset_id = CASE WHEN thumbnail_asset_id = $1 THEN NULL ELSE thumbnail_asset_id END,
              blurred_asset_id = CASE WHEN blurred_asset_id = $1 THEN NULL ELSE blurred_asset_id END
            WHERE original_asset_id = $1 OR thumbnail_asset_id = $1 OR blurred_asset_id = $1
            "#,
        )
        .bind(asset_id)
        .execute(pool)
        .await?;

        sqlx::query("DELETE FROM screenshot_assets WHERE id = $1")
            .bind(asset_id)
            .execute(pool)
            .await?;

        let _ = tokio::fs::remove_file(storage_path).await;
    }

    Ok(())
}

pub async fn get_pulse_overview(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    report_type: ReportType,
    anchor_utc: DateTime<Utc>,
    include_compare: bool,
) -> anyhow::Result<PulseOverview> {
    let tz = report_periods::get_user_tz(pool, org_id, user_id).await;
    let scope = period_scope(report_type, anchor_utc, tz);
    let metrics = get_or_compute_user_snapshot(pool, org_id, user_id, report_type, &scope.period).await?;
    let compare = if include_compare {
        let prev = previous_period(report_type, &scope.period, tz);
        Some(get_or_compute_user_snapshot(pool, org_id, user_id, report_type, &prev).await?)
    } else {
        None
    };
    let focus_delta = compare
        .as_ref()
        .and_then(|left| metrics.focus_score.zip(left.focus_score))
        .map(|(current, previous)| current - previous);

    Ok(PulseOverview {
        scope: scope.serializable,
        intensity: intensity_label(&metrics).to_string(),
        bottleneck_hint: bottleneck_hint(&metrics).to_string(),
        metrics,
        compare,
        focus_delta,
    })
}

pub async fn get_pulse_timeline(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    anchor_utc: DateTime<Utc>,
) -> anyhow::Result<PulseTimeline> {
    let tz = report_periods::get_user_tz(pool, org_id, user_id).await;
    let scope = period_scope(ReportType::Daily, anchor_utc, tz);
    let sessions = fetch_sessions(pool, org_id, user_id, scope.period.start_utc, scope.period.end_utc, None, None)
        .await?;
    let rows = sessions.len().clamp(1, 3) as i32;
    Ok(PulseTimeline {
        scope: scope.serializable,
        current_time: Utc::now().to_rfc3339(),
        sessions: sessions
            .into_iter()
            .map(row_to_session)
            .collect(),
        rows,
    })
}

pub async fn get_pulse_log(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    report_type: ReportType,
    anchor_utc: DateTime<Utc>,
    category: Option<&str>,
    search: Option<&str>,
) -> anyhow::Result<PulseLog> {
    let tz = report_periods::get_user_tz(pool, org_id, user_id).await;
    let scope = period_scope(report_type, anchor_utc, tz);
    let sessions = fetch_sessions(
        pool,
        org_id,
        user_id,
        scope.period.start_utc,
        scope.period.end_utc,
        category,
        search,
    )
    .await?;
    Ok(PulseLog {
        scope: scope.serializable,
        total: sessions.len(),
        sessions: sessions.into_iter().map(row_to_session).collect(),
    })
}

pub async fn get_pulse_bottlenecks(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    report_type: ReportType,
    anchor_utc: DateTime<Utc>,
) -> anyhow::Result<PulseBottlenecks> {
    let tz = report_periods::get_user_tz(pool, org_id, user_id).await;
    let scope = period_scope(report_type, anchor_utc, tz);
    let items = fetch_bottlenecks(pool, org_id, Some(user_id), scope.period.start_utc, scope.period.end_utc).await?;
    Ok(PulseBottlenecks {
        scope: scope.serializable,
        items,
    })
}

pub async fn get_pulse_kpis(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    report_type: ReportType,
    anchor_utc: DateTime<Utc>,
) -> anyhow::Result<PulseKpis> {
    let tz = report_periods::get_user_tz(pool, org_id, user_id).await;
    let scope = period_scope(report_type, anchor_utc, tz);
    let metrics = get_or_compute_user_snapshot(pool, org_id, user_id, report_type, &scope.period).await?;
    Ok(PulseKpis {
        scope: scope.serializable,
        items: build_user_kpis(report_type, &scope.period, &metrics),
    })
}

pub async fn get_pulse_screenshots(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    report_type: ReportType,
    anchor_utc: DateTime<Utc>,
    manager_view: bool,
) -> anyhow::Result<PulseScreenshots> {
    let tz = report_periods::get_user_tz(pool, org_id, user_id).await;
    let scope = period_scope(report_type, anchor_utc, tz);
    let limit = if report_type == ReportType::Daily { 12 } else { 8 };
    let rows = sqlx::query(
        r#"
        SELECT id, captured_at, app_name, category, task_label, thumbnail_asset_id, blurred_asset_id, original_asset_id
        FROM activity_frames
        WHERE org_id = $1 AND user_id = $2
          AND captured_at >= $3 AND captured_at < $4
        ORDER BY captured_at DESC
        LIMIT $5
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(scope.period.start_utc)
    .bind(scope.period.end_utc)
    .bind(limit)
    .fetch_all(pool)
    .await?;

    let items = rows
        .into_iter()
        .map(|row| ScreenshotRow {
            frame_id: row.try_get::<Uuid, _>("id").unwrap().to_string(),
            captured_at: row
                .try_get::<DateTime<Utc>, _>("captured_at")
                .unwrap()
                .to_rfc3339(),
            app_name: row.try_get("app_name").unwrap_or_default(),
            category: row.try_get("category").unwrap_or_default(),
            task_label: row.try_get("task_label").unwrap_or_default(),
            thumbnail_asset_id: row.try_get::<Option<Uuid>, _>("thumbnail_asset_id").unwrap().map(|v| v.to_string()),
            blurred_asset_id: row.try_get::<Option<Uuid>, _>("blurred_asset_id").unwrap().map(|v| v.to_string()),
            original_asset_id: if manager_view {
                None
            } else {
                row.try_get::<Option<Uuid>, _>("original_asset_id").unwrap().map(|v| v.to_string())
            },
        })
        .collect();

    Ok(PulseScreenshots {
        scope: scope.serializable,
        items,
    })
}

pub async fn get_signal_overview(
    pool: &PgPool,
    org_id: &str,
    report_type: ReportType,
    anchor_utc: DateTime<Utc>,
    visible_users: Option<&[String]>,
) -> anyhow::Result<SignalOverview> {
    let tz = chrono_tz::UTC;
    let scope = period_scope(report_type, anchor_utc, tz);
    let vu: Option<Vec<&str>> = visible_users.map(|v| v.iter().map(|s| s.as_str()).collect());

    let team = if vu.is_some() {
        // Compute on-the-fly for filtered users instead of using cached org snapshot
        compute_filtered_org_snapshot(pool, org_id, &scope.period, vu.as_deref()).await?
    } else {
        get_or_compute_org_snapshot(pool, org_id, report_type, &scope.period).await?
    };

    let active_member_count = sqlx::query_scalar::<_, i64>(
        r#"
        SELECT COUNT(DISTINCT user_id)
        FROM activity_sessions
        WHERE org_id = $1 AND started_at >= $2 AND started_at < $3
          AND ($4::text[] IS NULL OR user_id = ANY($4))
        "#,
    )
    .bind(org_id)
    .bind(scope.period.start_utc)
    .bind(scope.period.end_utc)
    .bind(vu.as_deref())
    .fetch_one(pool)
    .await
    .unwrap_or(0);
    let blocked_count = sqlx::query_scalar::<_, i64>(
        r#"
        SELECT COUNT(*)
        FROM bottleneck_events
        WHERE org_id = $1
          AND period_start >= $2
          AND period_start < $3
          AND status = 'active'
          AND severity IN ('high', 'critical')
          AND ($4::text[] IS NULL OR user_id = ANY($4))
        "#,
    )
    .bind(org_id)
    .bind(scope.period.start_utc)
    .bind(scope.period.end_utc)
    .bind(vu.as_deref())
    .fetch_one(pool)
    .await
    .unwrap_or(0);

    let focused_percent = percentage(team.deep_work_minutes, team.working_minutes.max(1));
    let meeting_percent = percentage(team.meeting_minutes, team.tracked_minutes.max(1));
    let sprint_progress_percent = percentage(
        team.deep_work_minutes,
        (active_member_count.max(1) * DEFAULT_DEEP_WORK_TARGET_MINUTES_PER_DAY) as i64,
    );

    Ok(SignalOverview {
        scope: scope.serializable,
        team,
        active_member_count,
        focused_percent,
        meeting_percent,
        blocked_count,
        sprint_progress_percent,
    })
}

pub async fn get_signal_members(
    pool: &PgPool,
    org_id: &str,
    report_type: ReportType,
    anchor_utc: DateTime<Utc>,
    visible_users: Option<&[String]>,
) -> anyhow::Result<SignalMembers> {
    let tz = chrono_tz::UTC;
    let scope = period_scope(report_type, anchor_utc, tz);
    let vu: Option<Vec<&str>> = visible_users.map(|v| v.iter().map(|s| s.as_str()).collect());
    let rows = sqlx::query(
        r#"
        SELECT DISTINCT user_id
        FROM activity_sessions
        WHERE org_id = $1
          AND started_at >= $2 AND started_at < $3
          AND ($4::text[] IS NULL OR user_id = ANY($4))
        ORDER BY user_id ASC
        "#,
    )
    .bind(org_id)
    .bind(scope.period.start_utc)
    .bind(scope.period.end_utc)
    .bind(vu.as_deref())
    .fetch_all(pool)
    .await?;

    let mut members = Vec::new();
    for row in rows {
        let user_id: String = row.try_get("user_id")?;
        let metrics = get_or_compute_user_snapshot(pool, org_id, &user_id, report_type, &scope.period).await?;
        let latest = sqlx::query(
            r#"
            SELECT category, task_label, ended_at
            FROM activity_sessions
            WHERE org_id = $1 AND user_id = $2
              AND started_at >= $3 AND started_at < $4
            ORDER BY ended_at DESC
            LIMIT 1
            "#,
        )
        .bind(org_id)
        .bind(&user_id)
        .bind(scope.period.start_utc)
        .bind(scope.period.end_utc)
        .fetch_optional(pool)
        .await?;
        let (status, current_activity, last_seen_at, primary_category) = if let Some(row) = latest {
            let category: String = row.try_get("category")?;
            let task_label: String = row.try_get("task_label").unwrap_or_default();
            let ended_at: DateTime<Utc> = row.try_get("ended_at")?;
            (
                status_from_category(&category).to_string(),
                task_label,
                Some(ended_at.to_rfc3339()),
                category,
            )
        } else {
            ("Away".to_string(), "No recent activity".to_string(), None, "idle".to_string())
        };

        members.push(SignalMemberCard {
            user_id,
            status,
            current_activity,
            focus_score: metrics.focus_score,
            deep_work_minutes: metrics.deep_work_minutes,
            tracked_minutes: metrics.tracked_minutes,
            progress_ratio: progress_ratio(
                metrics.deep_work_minutes as f64,
                DEFAULT_DEEP_WORK_TARGET_MINUTES_PER_DAY as f64,
            ),
            last_seen_at,
            primary_category,
        });
    }

    Ok(SignalMembers {
        scope: scope.serializable,
        members,
    })
}

pub async fn get_signal_heatmap(
    pool: &PgPool,
    org_id: &str,
    report_type: ReportType,
    anchor_utc: DateTime<Utc>,
    visible_users: Option<&[String]>,
) -> anyhow::Result<SignalHeatmap> {
    let tz = chrono_tz::UTC;
    let scope = period_scope(report_type, anchor_utc, tz);
    let buckets = build_heatmap_buckets(report_type, &scope.period, tz);
    let vu: Option<Vec<&str>> = visible_users.map(|v| v.iter().map(|s| s.as_str()).collect());
    let rows = sqlx::query(
        r#"
        SELECT user_id, started_at, ended_at, category
        FROM activity_sessions
        WHERE org_id = $1
          AND started_at >= $2 AND started_at < $3
          AND ($4::text[] IS NULL OR user_id = ANY($4))
        ORDER BY user_id ASC, started_at ASC
        "#,
    )
    .bind(org_id)
    .bind(scope.period.start_utc)
    .bind(scope.period.end_utc)
    .bind(vu.as_deref())
    .fetch_all(pool)
    .await?;

    let mut by_cell: HashMap<(String, String), Vec<(String, i64)>> = HashMap::new();
    for row in rows {
        let user_id: String = row.try_get("user_id")?;
        let started_at: DateTime<Utc> = row.try_get("started_at")?;
        let ended_at: DateTime<Utc> = row.try_get("ended_at")?;
        let category: String = row.try_get("category")?;
        let key = bucket_key_for_time(report_type, started_at, tz);
        let minutes = (ended_at - started_at).num_minutes().max(1);
        by_cell.entry((user_id, key)).or_default().push((category, minutes));
    }

    let mut cells = Vec::new();
    for ((user_id, bucket_key), values) in by_cell {
        let tracked = values.iter().map(|(_, minutes)| *minutes).sum::<i64>().max(1);
        let focused = values
            .iter()
            .filter(|(category, _)| is_deep_work_category(category))
            .map(|(_, minutes)| *minutes)
            .sum::<i64>();
        let primary_category = values
            .iter()
            .max_by_key(|(_, minutes)| *minutes)
            .map(|(category, _)| category.clone())
            .unwrap_or_else(|| "idle".to_string());
        cells.push(HeatmapCell {
            user_id,
            bucket_key,
            focus_score: Some(percentage(focused, tracked)),
            primary_category,
        });
    }

    Ok(SignalHeatmap {
        scope: scope.serializable,
        buckets,
        cells,
    })
}

pub async fn get_signal_bottlenecks(
    pool: &PgPool,
    org_id: &str,
    report_type: ReportType,
    anchor_utc: DateTime<Utc>,
    visible_users: Option<&[String]>,
) -> anyhow::Result<PulseBottlenecks> {
    let tz = chrono_tz::UTC;
    let scope = period_scope(report_type, anchor_utc, tz);
    let items = fetch_bottlenecks_filtered(pool, org_id, visible_users, scope.period.start_utc, scope.period.end_utc).await?;
    Ok(PulseBottlenecks {
        scope: scope.serializable,
        items,
    })
}

pub async fn get_signal_alerts(
    pool: &PgPool,
    org_id: &str,
    report_type: ReportType,
    anchor_utc: DateTime<Utc>,
    visible_users: Option<&[String]>,
) -> anyhow::Result<SignalAlerts> {
    let tz = chrono_tz::UTC;
    let scope = period_scope(report_type, anchor_utc, tz);
    let vu: Option<Vec<&str>> = visible_users.map(|v| v.iter().map(|s| s.as_str()).collect());
    let rows = sqlx::query(
        r#"
        SELECT id, user_id, alert_type, severity, title, message, recommended_action, detected_at, last_seen_at
        FROM manager_alerts
        WHERE org_id = $1
          AND detected_at >= $2 AND detected_at < $3
          AND status = 'open'
          AND ($4::text[] IS NULL OR user_id = ANY($4))
        ORDER BY
          CASE severity
            WHEN 'critical' THEN 1
            WHEN 'high' THEN 2
            WHEN 'medium' THEN 3
            ELSE 4
          END,
          detected_at DESC
        LIMIT 50
        "#,
    )
    .bind(org_id)
    .bind(scope.period.start_utc)
    .bind(scope.period.end_utc)
    .bind(vu.as_deref())
    .fetch_all(pool)
    .await?;

    let items = rows
        .into_iter()
        .map(|row| ManagerAlertRow {
            id: row.try_get::<Uuid, _>("id").unwrap().to_string(),
            user_id: row.try_get("user_id").unwrap_or_default(),
            alert_type: row.try_get("alert_type").unwrap_or_default(),
            severity: row.try_get("severity").unwrap_or_default(),
            title: row.try_get("title").unwrap_or_default(),
            message: row.try_get("message").unwrap_or_default(),
            recommended_action: row.try_get("recommended_action").unwrap_or(None),
            detected_at: row
                .try_get::<DateTime<Utc>, _>("detected_at")
                .unwrap()
                .to_rfc3339(),
            last_seen_at: row
                .try_get::<DateTime<Utc>, _>("last_seen_at")
                .unwrap()
                .to_rfc3339(),
        })
        .collect();

    Ok(SignalAlerts {
        scope: scope.serializable,
        items,
    })
}

pub async fn get_signal_velocity(
    pool: &PgPool,
    org_id: &str,
    report_type: ReportType,
    anchor_utc: DateTime<Utc>,
    visible_users: Option<&[String]>,
) -> anyhow::Result<SignalVelocity> {
    let tz = chrono_tz::UTC;
    let scope = period_scope(report_type, anchor_utc, tz);
    let points = build_velocity_points(pool, org_id, report_type, &scope.period, tz, visible_users).await?;
    Ok(SignalVelocity {
        scope: scope.serializable,
        points,
    })
}

pub async fn get_signal_member_view(
    pool: &PgPool,
    org_id: &str,
    target_user_id: &str,
    report_type: ReportType,
    anchor_utc: DateTime<Utc>,
) -> anyhow::Result<SignalMemberView> {
    Ok(SignalMemberView {
        user_id: target_user_id.to_string(),
        overview: get_pulse_overview(pool, org_id, target_user_id, report_type, anchor_utc, true).await?,
        timeline: get_pulse_timeline(pool, org_id, target_user_id, anchor_utc).await?,
        bottlenecks: get_pulse_bottlenecks(pool, org_id, target_user_id, report_type, anchor_utc).await?,
        screenshots: get_pulse_screenshots(pool, org_id, target_user_id, report_type, anchor_utc, true).await?,
    })
}

pub async fn get_asset_bytes(
    pool: &PgPool,
    ctx: &AuthContext,
    asset_id: Uuid,
) -> anyhow::Result<Option<(String, Vec<u8>)>> {
    let row = sqlx::query(
        r#"
        SELECT user_id, mime_type, storage_path
        FROM screenshot_assets
        WHERE id = $1 AND org_id = $2
        "#,
    )
    .bind(asset_id)
    .bind(&ctx.org_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };
    let owner_user_id: String = row.try_get("user_id")?;
    if owner_user_id != ctx.user_id && !ctx.org_role.can_view_others() {
        return Ok(None);
    }
    let mime_type: String = row.try_get("mime_type")?;
    let storage_path: String = row.try_get("storage_path")?;
    let bytes = tokio::fs::read(storage_path).await?;
    Ok(Some((mime_type, bytes)))
}

pub async fn reveal_manager_screenshot(
    pool: &PgPool,
    ctx: &AuthContext,
    frame_id: Uuid,
) -> anyhow::Result<Option<Uuid>> {
    if !ctx.org_role.can_view_others() {
        return Ok(None);
    }
    let row = sqlx::query(
        r#"
        SELECT user_id, original_asset_id
        FROM activity_frames
        WHERE id = $1 AND org_id = $2
        "#,
    )
    .bind(frame_id)
    .bind(&ctx.org_id)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let target_user_id: String = row.try_get("user_id")?;
    let Some(asset_id) = row.try_get::<Option<Uuid>, _>("original_asset_id")? else {
        return Ok(None);
    };
    sqlx::query(
        r#"
        INSERT INTO screenshot_access_audit
          (id, org_id, viewer_user_id, target_user_id, frame_id, asset_id, reason)
        VALUES
          ($1, $2, $3, $4, $5, $6, 'manager_reveal')
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(&ctx.org_id)
    .bind(&ctx.user_id)
    .bind(target_user_id)
    .bind(frame_id)
    .bind(asset_id)
    .execute(pool)
    .await?;
    Ok(Some(asset_id))
}

async fn clear_existing_window(pool: &PgPool, job: &jobs::Job) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        DELETE FROM activity_sessions
        WHERE org_id = $1 AND user_id = $2
          AND source_window_start = $3 AND source_window_end = $4
        "#,
    )
    .bind(&job.org_id)
    .bind(&job.user_id)
    .bind(job.window_start)
    .bind(job.window_end)
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        DELETE FROM activity_frames
        WHERE org_id = $1 AND user_id = $2
          AND source_window_start = $3 AND source_window_end = $4
        "#,
    )
    .bind(&job.org_id)
    .bind(&job.user_id)
    .bind(job.window_start)
    .bind(job.window_end)
    .execute(pool)
    .await?;

    Ok(())
}

async fn insert_assets_and_frames(
    pool: &PgPool,
    job: &jobs::Job,
    frames: &[StoredFrame],
    frame_assets: &HashMap<Uuid, AssetBundle>,
) -> anyhow::Result<()> {
    for bundle in frame_assets.values() {
        for asset in [&bundle.original, &bundle.thumbnail, &bundle.blurred] {
            sqlx::query(
                r#"
                INSERT INTO screenshot_assets
                  (id, org_id, user_id, variant, mime_type, storage_path, width, height, byte_size, sha256)
                VALUES
                  ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                "#,
            )
            .bind(asset.id)
            .bind(&job.org_id)
            .bind(&job.user_id)
            .bind(asset.variant)
            .bind(&asset.mime_type)
            .bind(&asset.storage_path)
            .bind(asset.width)
            .bind(asset.height)
            .bind(asset.byte_size)
            .bind(&asset.sha256)
            .execute(pool)
            .await?;
        }
    }

    for frame in frames {
        let assets = frame_assets.get(&frame.id);
        sqlx::query(
            r#"
            INSERT INTO activity_frames
              (id, org_id, user_id, captured_at, bundle_id, app_name, window_title, category, subcategory,
               task_label, confidence, continuity_flag, is_productive, source_window_start, source_window_end,
               original_asset_id, thumbnail_asset_id, blurred_asset_id)
            VALUES
              ($1, $2, $3, $4, $5, $6, $7, $8, $9,
               $10, $11, $12, $13, $14, $15,
               $16, $17, $18)
            "#,
        )
        .bind(frame.id)
        .bind(&job.org_id)
        .bind(&job.user_id)
        .bind(frame.captured_at)
        .bind(&frame.bundle_id)
        .bind(&frame.app_name)
        .bind(&frame.window_title)
        .bind(&frame.category)
        .bind(&frame.subcategory)
        .bind(&frame.task_label)
        .bind(frame.confidence)
        .bind(frame.continuity_flag)
        .bind(frame.is_productive)
        .bind(job.window_start)
        .bind(job.window_end)
        .bind(assets.map(|item| item.original.id))
        .bind(assets.map(|item| item.thumbnail.id))
        .bind(assets.map(|item| item.blurred.id))
        .execute(pool)
        .await?;
    }
    Ok(())
}

async fn insert_sessions(pool: &PgPool, job: &jobs::Job, sessions: &[StoredSession]) -> anyhow::Result<()> {
    for session in sessions {
        sqlx::query(
            r#"
            INSERT INTO activity_sessions
              (id, org_id, user_id, started_at, ended_at, duration_seconds, bundle_id, app_name, window_title,
               category, subcategory, task_label, confidence, deep_work_qualified, flow_state, context_switches,
               frame_count, screenshot_count, key_count, source_window_start, source_window_end)
            VALUES
              ($1, $2, $3, $4, $5, $6, $7, $8, $9,
               $10, $11, $12, $13, $14, $15, $16,
               $17, $18, $19, $20, $21)
            "#,
        )
        .bind(session.id)
        .bind(&job.org_id)
        .bind(&job.user_id)
        .bind(session.started_at)
        .bind(session.ended_at)
        .bind(session.duration_seconds)
        .bind(&session.bundle_id)
        .bind(&session.app_name)
        .bind(&session.window_title)
        .bind(&session.category)
        .bind(&session.subcategory)
        .bind(&session.task_label)
        .bind(session.confidence)
        .bind(session.deep_work_qualified)
        .bind(session.flow_state)
        .bind(session.context_switches)
        .bind(session.frame_count)
        .bind(session.screenshot_count)
        .bind(session.key_count)
        .bind(job.window_start)
        .bind(job.window_end)
        .execute(pool)
        .await?;
    }
    Ok(())
}

fn build_sessions(parsed: &ParsedWindow, frames: &[StoredFrame], window_end: DateTime<Utc>) -> Vec<StoredSession> {
    if frames.is_empty() {
        return Vec::new();
    }

    let mut typing_by_context: HashMap<(String, String, Option<String>), i64> = HashMap::new();
    for segment in &parsed.typing_segments {
        *typing_by_context
            .entry((
                segment.bundle_id.clone(),
                segment.app_name.clone(),
                segment.window_title.clone(),
            ))
            .or_insert(0) += segment.key_count;
    }

    let mut out = Vec::new();
    let mut current = SessionBuilder::from_frame(&frames[0], frames.get(1), &typing_by_context, window_end);
    for idx in 1..frames.len() {
        let frame = &frames[idx];
        let next = frames.get(idx + 1);
        if current.can_merge(frame) {
            current.push(frame, next, &typing_by_context, window_end);
        } else {
            out.push(current.finish());
            current = SessionBuilder::from_frame(frame, next, &typing_by_context, window_end);
        }
    }
    out.push(current.finish());

    for idx in 0..out.len() {
        let context_switch = if idx == 0 { 0 } else { 1 };
        out[idx].context_switches = context_switch;
        out[idx].deep_work_qualified =
            is_deep_work_category(&out[idx].category) && out[idx].duration_seconds >= 20 * 60;
        out[idx].flow_state =
            is_deep_work_category(&out[idx].category) && out[idx].duration_seconds >= 45 * 60 && context_switch < 2;
    }

    out
}

struct SessionBuilder {
    id: Uuid,
    started_at: DateTime<Utc>,
    ended_at: DateTime<Utc>,
    duration_seconds: i64,
    bundle_id: String,
    app_name: String,
    window_title: Option<String>,
    category: String,
    subcategory: Option<String>,
    task_label: String,
    confidence_sum: f64,
    frame_count: i32,
    screenshot_count: i32,
    key_count: i64,
}

impl SessionBuilder {
    fn from_frame(
        frame: &StoredFrame,
        next: Option<&StoredFrame>,
        typing_by_context: &HashMap<(String, String, Option<String>), i64>,
        window_end: DateTime<Utc>,
    ) -> Self {
        let end = next.map(|item| item.captured_at).unwrap_or(window_end);
        let duration_seconds = (end - frame.captured_at).num_seconds().max(30);
        let key_count = typing_by_context
            .get(&(frame.bundle_id.clone(), frame.app_name.clone(), frame.window_title.clone()))
            .copied()
            .unwrap_or(0);
        Self {
            id: Uuid::new_v4(),
            started_at: frame.captured_at,
            ended_at: end,
            duration_seconds,
            bundle_id: frame.bundle_id.clone(),
            app_name: frame.app_name.clone(),
            window_title: frame.window_title.clone(),
            category: frame.category.clone(),
            subcategory: frame.subcategory.clone(),
            task_label: frame.task_label.clone(),
            confidence_sum: frame.confidence,
            frame_count: 1,
            screenshot_count: 1,
            key_count,
        }
    }

    fn can_merge(&self, frame: &StoredFrame) -> bool {
        self.bundle_id == frame.bundle_id
            && self.app_name == frame.app_name
            && self.window_title == frame.window_title
            && self.category == frame.category
            && frame.captured_at - self.ended_at <= Duration::minutes(3)
    }

    fn push(
        &mut self,
        frame: &StoredFrame,
        next: Option<&StoredFrame>,
        typing_by_context: &HashMap<(String, String, Option<String>), i64>,
        window_end: DateTime<Utc>,
    ) {
        let end = next.map(|item| item.captured_at).unwrap_or(window_end);
        self.ended_at = end;
        self.duration_seconds = (self.ended_at - self.started_at).num_seconds().max(30);
        self.confidence_sum += frame.confidence;
        self.frame_count += 1;
        self.screenshot_count += 1;
        self.key_count = typing_by_context
            .get(&(frame.bundle_id.clone(), frame.app_name.clone(), frame.window_title.clone()))
            .copied()
            .unwrap_or(self.key_count);
    }

    fn finish(self) -> StoredSession {
        StoredSession {
            id: self.id,
            started_at: self.started_at,
            ended_at: self.ended_at,
            duration_seconds: self.duration_seconds,
            bundle_id: self.bundle_id,
            app_name: self.app_name,
            window_title: self.window_title,
            category: self.category,
            subcategory: self.subcategory,
            task_label: self.task_label,
            confidence: (self.confidence_sum / self.frame_count.max(1) as f64 * 100.0).round() / 100.0,
            deep_work_qualified: false,
            flow_state: false,
            context_switches: 0,
            frame_count: self.frame_count,
            screenshot_count: self.screenshot_count,
            key_count: self.key_count,
        }
    }
}

async fn recompute_user_metrics(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    anchor_utc: DateTime<Utc>,
) -> anyhow::Result<()> {
    let tz = report_periods::get_user_tz(pool, org_id, user_id).await;
    for report_type in [
        ReportType::Daily,
        ReportType::Weekly,
        ReportType::Monthly,
        ReportType::Quarterly,
        ReportType::Yearly,
    ] {
        let period = period_bounds(report_type, anchor_utc, tz);
        let snapshot = compute_user_snapshot_from_sessions(pool, org_id, user_id, &period).await?;
        sqlx::query(
            r#"
            INSERT INTO user_period_metrics
              (org_id, user_id, period_type, period_start, period_end, focus_score, metrics_json, computed_at)
            VALUES
              ($1, $2, $3, $4, $5, $6, $7, now())
            ON CONFLICT (org_id, user_id, period_type, period_start)
            DO UPDATE SET
              period_end = excluded.period_end,
              focus_score = excluded.focus_score,
              metrics_json = excluded.metrics_json,
              computed_at = now()
            "#,
        )
        .bind(org_id)
        .bind(user_id)
        .bind(report_type.as_str())
        .bind(period.start_utc)
        .bind(period.end_utc)
        .bind(snapshot.focus_score)
        .bind(snapshot_to_json(&snapshot))
        .execute(pool)
        .await?;
    }
    Ok(())
}

async fn recompute_org_metrics(pool: &PgPool, org_id: &str, anchor_utc: DateTime<Utc>) -> anyhow::Result<()> {
    let tz = chrono_tz::UTC;
    for report_type in [
        ReportType::Daily,
        ReportType::Weekly,
        ReportType::Monthly,
        ReportType::Quarterly,
        ReportType::Yearly,
    ] {
        let period = period_bounds(report_type, anchor_utc, tz);
        let snapshot = compute_org_snapshot_from_sessions(pool, org_id, &period).await?;
        sqlx::query(
            r#"
            INSERT INTO org_period_metrics
              (org_id, period_type, period_start, period_end, focus_score, metrics_json, computed_at)
            VALUES
              ($1, $2, $3, $4, $5, $6, now())
            ON CONFLICT (org_id, period_type, period_start)
            DO UPDATE SET
              period_end = excluded.period_end,
              focus_score = excluded.focus_score,
              metrics_json = excluded.metrics_json,
              computed_at = now()
            "#,
        )
        .bind(org_id)
        .bind(report_type.as_str())
        .bind(period.start_utc)
        .bind(period.end_utc)
        .bind(snapshot.focus_score)
        .bind(snapshot_to_json(&snapshot))
        .execute(pool)
        .await?;
    }
    Ok(())
}

async fn rebuild_daily_bottlenecks(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    anchor_utc: DateTime<Utc>,
) -> anyhow::Result<()> {
    let tz = report_periods::get_user_tz(pool, org_id, user_id).await;
    let period = report_periods::period_bounds_daily(anchor_utc, tz);
    sqlx::query(
        r#"
        DELETE FROM bottleneck_events
        WHERE org_id = $1 AND user_id = $2 AND period_type = 'daily' AND period_start = $3
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(period.start_utc)
    .execute(pool)
    .await?;
    sqlx::query(
        r#"
        DELETE FROM manager_alerts
        WHERE org_id = $1 AND user_id = $2
          AND detected_at >= $3 AND detected_at < $4
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(period.start_utc)
    .bind(period.end_utc)
    .execute(pool)
    .await?;

    let sessions = fetch_sessions(pool, org_id, user_id, period.start_utc, period.end_utc, None, None).await?;
    let detected = detect_bottlenecks_from_rows(&sessions, &period);

    for item in detected {
        let bottleneck_id = Uuid::new_v4();
        sqlx::query(
            r#"
            INSERT INTO bottleneck_events
              (id, org_id, user_id, period_type, period_start, period_end, bottleneck_type, severity,
               description, first_seen_at, last_seen_at, estimated_minutes_lost, impact_score,
               recommended_action, dedupe_key, details_json)
            VALUES
              ($1, $2, $3, 'daily', $4, $5, $6, $7,
               $8, $9, $10, $11, $12,
               $13, $14, $15)
            ON CONFLICT (org_id, user_id, period_type, period_start, dedupe_key)
            DO UPDATE SET
              period_end = excluded.period_end,
              bottleneck_type = excluded.bottleneck_type,
              severity = excluded.severity,
              description = excluded.description,
              first_seen_at = excluded.first_seen_at,
              last_seen_at = excluded.last_seen_at,
              estimated_minutes_lost = excluded.estimated_minutes_lost,
              impact_score = excluded.impact_score,
              recommended_action = excluded.recommended_action,
              details_json = excluded.details_json
            "#,
        )
        .bind(bottleneck_id)
        .bind(org_id)
        .bind(user_id)
        .bind(period.start_utc)
        .bind(period.end_utc)
        .bind(&item.kind)
        .bind(&item.severity)
        .bind(&item.description)
        .bind(item.first_seen_at)
        .bind(item.last_seen_at)
        .bind(item.estimated_minutes_lost)
        .bind(item.impact_score)
        .bind(&item.recommended_action)
        .bind(&item.dedupe_key)
        .bind(item.details_json.clone())
        .execute(pool)
        .await?;

        sqlx::query(
            r#"
            INSERT INTO manager_alerts
              (id, org_id, user_id, alert_type, severity, title, message, recommended_action, detected_at, last_seen_at, alert_json)
            VALUES
              ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(org_id)
        .bind(user_id)
        .bind(&item.kind)
        .bind(&item.severity)
        .bind(format!("{} alert", item.kind.replace('_', " ")))
        .bind(&item.description)
        .bind(&item.recommended_action)
        .bind(item.first_seen_at)
        .bind(item.last_seen_at)
        .bind(item.details_json)
        .execute(pool)
        .await?;
    }

    Ok(())
}

#[derive(Debug)]
struct DetectedBottleneck {
    kind: String,
    severity: String,
    description: String,
    first_seen_at: DateTime<Utc>,
    last_seen_at: DateTime<Utc>,
    estimated_minutes_lost: i32,
    impact_score: f64,
    recommended_action: Option<String>,
    dedupe_key: String,
    details_json: Value,
}

fn detect_bottlenecks_from_rows(rows: &[sqlx::postgres::PgRow], period: &Period) -> Vec<DetectedBottleneck> {
    if rows.is_empty() {
        return Vec::new();
    }

    let sessions = rows
        .iter()
        .map(|row| SessionRow {
            id: row.try_get::<Uuid, _>("id").unwrap().to_string(),
            started_at: row
                .try_get::<DateTime<Utc>, _>("started_at")
                .unwrap()
                .to_rfc3339(),
            ended_at: row
                .try_get::<DateTime<Utc>, _>("ended_at")
                .unwrap()
                .to_rfc3339(),
            duration_minutes: (row
                .try_get::<DateTime<Utc>, _>("ended_at")
                .unwrap()
                - row.try_get::<DateTime<Utc>, _>("started_at").unwrap())
                .num_minutes()
                .max(1),
            app_name: row.try_get("app_name").unwrap_or_default(),
            window_title: row.try_get("window_title").unwrap_or(None),
            category: row.try_get("category").unwrap_or_default(),
            subcategory: row.try_get("subcategory").unwrap_or(None),
            task_label: row.try_get("task_label").unwrap_or_default(),
            confidence: row.try_get("confidence").unwrap_or(0.0),
            deep_work_qualified: row.try_get("deep_work_qualified").unwrap_or(false),
            flow_state: row.try_get("flow_state").unwrap_or(false),
            context_switches: row.try_get("context_switches").unwrap_or(0),
            key_count: row.try_get("key_count").unwrap_or(0),
        })
        .collect::<Vec<_>>();

    detect_bottlenecks(&sessions, period)
}

fn detect_bottlenecks(sessions: &[SessionRow], period: &Period) -> Vec<DetectedBottleneck> {
    let mut out = Vec::new();

    let switches = sessions.len().saturating_sub(1) as i64;
    if switches > 15 {
        let first_seen_at = DateTime::parse_from_rfc3339(&sessions.first().unwrap().started_at)
            .unwrap()
            .with_timezone(&Utc);
        let last_seen_at = DateTime::parse_from_rfc3339(&sessions.last().unwrap().ended_at)
            .unwrap()
            .with_timezone(&Utc);
        out.push(DetectedBottleneck {
            kind: "context_switch_overload".to_string(),
            severity: if switches > 25 { "high" } else { "medium" }.to_string(),
            description: format!("{} context switches were detected during the day.", switches),
            first_seen_at,
            last_seen_at,
            estimated_minutes_lost: (switches as i32) * 3,
            impact_score: switches as f64,
            recommended_action: Some("Protect one uninterrupted block and reduce app hopping.".to_string()),
            dedupe_key: "context_switch_overload".to_string(),
            details_json: json!({ "switches": switches }),
        });
    }

    for session in sessions {
        let started_at = DateTime::parse_from_rfc3339(&session.started_at).unwrap().with_timezone(&Utc);
        let ended_at = DateTime::parse_from_rfc3339(&session.ended_at).unwrap().with_timezone(&Utc);
        if session.category == "idle" && session.duration_minutes >= 45 {
            out.push(DetectedBottleneck {
                kind: "extended_idle".to_string(),
                severity: "medium".to_string(),
                description: format!("Idle stretch lasted {} minutes.", session.duration_minutes),
                first_seen_at: started_at,
                last_seen_at: ended_at,
                estimated_minutes_lost: session.duration_minutes as i32,
                impact_score: session.duration_minutes as f64,
                recommended_action: Some("Check whether the user is blocked, away, or missing a clear next task.".to_string()),
                dedupe_key: format!("extended_idle:{}", session.id),
                details_json: json!({ "duration_minutes": session.duration_minutes }),
            });
        }
        if session.category == "meetings" && session.duration_minutes >= 180 {
            out.push(DetectedBottleneck {
                kind: "meeting_overload".to_string(),
                severity: "medium".to_string(),
                description: format!("Meeting stretch lasted {} minutes.", session.duration_minutes),
                first_seen_at: started_at,
                last_seen_at: ended_at,
                estimated_minutes_lost: (session.duration_minutes - 90).max(30) as i32,
                impact_score: session.duration_minutes as f64,
                recommended_action: Some("Break up the meeting block or protect focus time before/after it.".to_string()),
                dedupe_key: format!("meeting_overload:{}", session.id),
                details_json: json!({ "duration_minutes": session.duration_minutes }),
            });
        }
        if session.category == "blocked" && session.duration_minutes >= 120 {
            out.push(DetectedBottleneck {
                kind: "pr_blocked".to_string(),
                severity: "high".to_string(),
                description: "A blocked/waiting session persisted for more than two hours.".to_string(),
                first_seen_at: started_at,
                last_seen_at: ended_at,
                estimated_minutes_lost: session.duration_minutes as i32,
                impact_score: session.duration_minutes as f64 * 1.2,
                recommended_action: Some("Assign a reviewer or clarify the dependency owner.".to_string()),
                dedupe_key: format!("pr_blocked:{}", session.id),
                details_json: json!({ "duration_minutes": session.duration_minutes }),
            });
        }
    }

    let focus_minutes = sessions
        .iter()
        .filter(|session| is_deep_work_category(&session.category))
        .map(|session| session.duration_minutes)
        .sum::<i64>();
    if focus_minutes == 0 {
        out.push(DetectedBottleneck {
            kind: "focus_drought".to_string(),
            severity: "high".to_string(),
            description: "No qualifying deep work session was detected in the selected day.".to_string(),
            first_seen_at: period.start_utc,
            last_seen_at: period.end_utc,
            estimated_minutes_lost: 120,
            impact_score: 90.0,
            recommended_action: Some("Protect one 45-60 minute focus block before adding more tasks.".to_string()),
            dedupe_key: "focus_drought".to_string(),
            details_json: json!({}),
        });
    }

    let shallow_or_comm = sessions
        .iter()
        .filter(|session| matches!(session.category.as_str(), "communication" | "shallow_work"))
        .map(|session| session.duration_minutes)
        .sum::<i64>();
    if shallow_or_comm >= 60 && focus_minutes == 0 {
        out.push(DetectedBottleneck {
            kind: "task_queue_gap".to_string(),
            severity: "medium".to_string(),
            description: "The day stayed active but drifted without productive output.".to_string(),
            first_seen_at: period.start_utc,
            last_seen_at: period.end_utc,
            estimated_minutes_lost: shallow_or_comm as i32,
            impact_score: shallow_or_comm as f64,
            recommended_action: Some("Clarify the top task and remove low-value coordination work.".to_string()),
            dedupe_key: "task_queue_gap".to_string(),
            details_json: json!({ "minutes": shallow_or_comm }),
        });
    }

    out.sort_by(|left, right| severity_rank(&left.severity).cmp(&severity_rank(&right.severity)));
    out
}

async fn fetch_sessions(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    start_utc: DateTime<Utc>,
    end_utc: DateTime<Utc>,
    category: Option<&str>,
    search: Option<&str>,
) -> anyhow::Result<Vec<sqlx::postgres::PgRow>> {
    let rows = sqlx::query(
        r#"
        SELECT id, started_at, ended_at, app_name, window_title, category, subcategory, task_label,
               confidence, deep_work_qualified, flow_state, context_switches, key_count
        FROM activity_sessions
        WHERE org_id = $1 AND user_id = $2
          AND started_at >= $3 AND started_at < $4
          AND ($5::text IS NULL OR category = $5)
          AND ($6::text IS NULL OR task_label ILIKE $6 OR COALESCE(window_title, '') ILIKE $6)
        ORDER BY started_at DESC
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(start_utc)
    .bind(end_utc)
    .bind(category)
    .bind(search.map(|value| format!("%{}%", value)))
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

fn row_to_session(row: sqlx::postgres::PgRow) -> SessionRow {
    let started_at: DateTime<Utc> = row.try_get("started_at").unwrap();
    let ended_at: DateTime<Utc> = row.try_get("ended_at").unwrap();
    SessionRow {
        id: row.try_get::<Uuid, _>("id").unwrap().to_string(),
        started_at: started_at.to_rfc3339(),
        ended_at: ended_at.to_rfc3339(),
        duration_minutes: (ended_at - started_at).num_minutes().max(1),
        app_name: row.try_get("app_name").unwrap_or_default(),
        window_title: row.try_get("window_title").unwrap_or(None),
        category: row.try_get("category").unwrap_or_default(),
        subcategory: row.try_get("subcategory").unwrap_or(None),
        task_label: row.try_get("task_label").unwrap_or_default(),
        confidence: row.try_get("confidence").unwrap_or(0.0),
        deep_work_qualified: row.try_get("deep_work_qualified").unwrap_or(false),
        flow_state: row.try_get("flow_state").unwrap_or(false),
        context_switches: row.try_get("context_switches").unwrap_or(0),
        key_count: row.try_get("key_count").unwrap_or(0),
    }
}

async fn fetch_bottlenecks(
    pool: &PgPool,
    org_id: &str,
    user_id: Option<&str>,
    start_utc: DateTime<Utc>,
    end_utc: DateTime<Utc>,
) -> anyhow::Result<Vec<BottleneckRow>> {
    let rows = sqlx::query(
        r#"
        SELECT id, user_id, bottleneck_type, severity, description, first_seen_at, last_seen_at,
               estimated_minutes_lost, impact_score, recommended_action
        FROM bottleneck_events
        WHERE org_id = $1
          AND ($2::text IS NULL OR user_id = $2)
          AND period_start >= $3 AND period_start < $4
        ORDER BY
          CASE severity
            WHEN 'critical' THEN 1
            WHEN 'high' THEN 2
            WHEN 'medium' THEN 3
            ELSE 4
          END,
          estimated_minutes_lost DESC
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(start_utc)
    .bind(end_utc)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| BottleneckRow {
            id: row.try_get::<Uuid, _>("id").unwrap().to_string(),
            user_id: row.try_get("user_id").unwrap_or_default(),
            bottleneck_type: row.try_get("bottleneck_type").unwrap_or_default(),
            severity: row.try_get("severity").unwrap_or_default(),
            description: row.try_get("description").unwrap_or_default(),
            first_seen_at: row
                .try_get::<DateTime<Utc>, _>("first_seen_at")
                .unwrap()
                .to_rfc3339(),
            last_seen_at: row
                .try_get::<DateTime<Utc>, _>("last_seen_at")
                .unwrap()
                .to_rfc3339(),
            estimated_minutes_lost: row.try_get("estimated_minutes_lost").unwrap_or(0),
            impact_score: row.try_get("impact_score").unwrap_or(0.0),
            recommended_action: row.try_get("recommended_action").unwrap_or(None),
        })
        .collect())
}

async fn fetch_bottlenecks_filtered(
    pool: &PgPool,
    org_id: &str,
    visible_users: Option<&[String]>,
    start_utc: DateTime<Utc>,
    end_utc: DateTime<Utc>,
) -> anyhow::Result<Vec<BottleneckRow>> {
    let vu: Option<Vec<&str>> = visible_users.map(|v| v.iter().map(|s| s.as_str()).collect());
    let rows = sqlx::query(
        r#"
        SELECT id, user_id, bottleneck_type, severity, description, first_seen_at, last_seen_at,
               estimated_minutes_lost, impact_score, recommended_action
        FROM bottleneck_events
        WHERE org_id = $1
          AND ($2::text[] IS NULL OR user_id = ANY($2))
          AND period_start >= $3 AND period_start < $4
        ORDER BY
          CASE severity
            WHEN 'critical' THEN 1
            WHEN 'high' THEN 2
            WHEN 'medium' THEN 3
            ELSE 4
          END,
          estimated_minutes_lost DESC
        "#,
    )
    .bind(org_id)
    .bind(vu.as_deref())
    .bind(start_utc)
    .bind(end_utc)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| BottleneckRow {
            id: row.try_get::<Uuid, _>("id").unwrap().to_string(),
            user_id: row.try_get("user_id").unwrap_or_default(),
            bottleneck_type: row.try_get("bottleneck_type").unwrap_or_default(),
            severity: row.try_get("severity").unwrap_or_default(),
            description: row.try_get("description").unwrap_or_default(),
            first_seen_at: row
                .try_get::<DateTime<Utc>, _>("first_seen_at")
                .unwrap()
                .to_rfc3339(),
            last_seen_at: row
                .try_get::<DateTime<Utc>, _>("last_seen_at")
                .unwrap()
                .to_rfc3339(),
            estimated_minutes_lost: row.try_get("estimated_minutes_lost").unwrap_or(0),
            impact_score: row.try_get("impact_score").unwrap_or(0.0),
            recommended_action: row.try_get("recommended_action").unwrap_or(None),
        })
        .collect())
}

async fn get_or_compute_user_snapshot(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    report_type: ReportType,
    period: &Period,
) -> anyhow::Result<MetricSnapshot> {
    let row = sqlx::query(
        r#"
        SELECT focus_score, metrics_json
        FROM user_period_metrics
        WHERE org_id = $1 AND user_id = $2 AND period_type = $3 AND period_start = $4
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(report_type.as_str())
    .bind(period.start_utc)
    .fetch_optional(pool)
    .await?;

    if let Some(row) = row {
        let focus_score: Option<f64> = row.try_get("focus_score").unwrap_or(None);
        let mut snapshot = snapshot_from_json(row.try_get::<Value, _>("metrics_json").unwrap_or_else(|_| json!({})));
        snapshot.focus_score = focus_score;
        snapshot.streak_days = compute_streak_days(pool, org_id, user_id, period.end_utc).await.unwrap_or(0);
        return Ok(snapshot);
    }

    let mut snapshot = compute_user_snapshot_from_sessions(pool, org_id, user_id, period).await?;
    snapshot.streak_days = compute_streak_days(pool, org_id, user_id, period.end_utc).await.unwrap_or(0);
    Ok(snapshot)
}

async fn get_or_compute_org_snapshot(
    pool: &PgPool,
    org_id: &str,
    report_type: ReportType,
    period: &Period,
) -> anyhow::Result<MetricSnapshot> {
    let row = sqlx::query(
        r#"
        SELECT focus_score, metrics_json
        FROM org_period_metrics
        WHERE org_id = $1 AND period_type = $2 AND period_start = $3
        "#,
    )
    .bind(org_id)
    .bind(report_type.as_str())
    .bind(period.start_utc)
    .fetch_optional(pool)
    .await?;
    if let Some(row) = row {
        let focus_score: Option<f64> = row.try_get("focus_score").unwrap_or(None);
        let mut snapshot = snapshot_from_json(row.try_get::<Value, _>("metrics_json").unwrap_or_else(|_| json!({})));
        snapshot.focus_score = focus_score;
        return Ok(snapshot);
    }
    compute_org_snapshot_from_sessions(pool, org_id, period).await
}

async fn compute_filtered_org_snapshot(
    pool: &PgPool,
    org_id: &str,
    period: &Period,
    visible_users: Option<&[&str]>,
) -> anyhow::Result<MetricSnapshot> {
    let rows = sqlx::query(
        r#"
        SELECT started_at, ended_at, category, deep_work_qualified, flow_state
        FROM activity_sessions
        WHERE org_id = $1
          AND started_at >= $2 AND started_at < $3
          AND ($4::text[] IS NULL OR user_id = ANY($4))
        ORDER BY started_at ASC
        "#,
    )
    .bind(org_id)
    .bind(period.start_utc)
    .bind(period.end_utc)
    .bind(visible_users)
    .fetch_all(pool)
    .await?;
    let aggregate = aggregate_rows(&rows);
    Ok(snapshot_from_aggregate(aggregate))
}

async fn compute_user_snapshot_from_sessions(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    period: &Period,
) -> anyhow::Result<MetricSnapshot> {
    let rows = sqlx::query(
        r#"
        SELECT started_at, ended_at, category, deep_work_qualified, flow_state
        FROM activity_sessions
        WHERE org_id = $1 AND user_id = $2
          AND started_at >= $3 AND started_at < $4
        ORDER BY started_at ASC
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(period.start_utc)
    .bind(period.end_utc)
    .fetch_all(pool)
    .await?;
    let aggregate = aggregate_rows(&rows);
    Ok(snapshot_from_aggregate(aggregate))
}

async fn compute_org_snapshot_from_sessions(
    pool: &PgPool,
    org_id: &str,
    period: &Period,
) -> anyhow::Result<MetricSnapshot> {
    let rows = sqlx::query(
        r#"
        SELECT started_at, ended_at, category, deep_work_qualified, flow_state
        FROM activity_sessions
        WHERE org_id = $1
          AND started_at >= $2 AND started_at < $3
        ORDER BY started_at ASC
        "#,
    )
    .bind(org_id)
    .bind(period.start_utc)
    .bind(period.end_utc)
    .fetch_all(pool)
    .await?;
    let aggregate = aggregate_rows(&rows);
    Ok(snapshot_from_aggregate(aggregate))
}

fn aggregate_rows(rows: &[sqlx::postgres::PgRow]) -> MetricAggregate {
    let mut out = MetricAggregate::default();
    let mut best_focus_block_minutes = 0_i64;
    for row in rows {
        let started_at: DateTime<Utc> = row.try_get("started_at").unwrap();
        let ended_at: DateTime<Utc> = row.try_get("ended_at").unwrap();
        let category: String = row.try_get("category").unwrap_or_default();
        let flow_state: bool = row.try_get("flow_state").unwrap_or(false);
        let minutes = (ended_at - started_at).num_minutes().max(1);
        out.tracked_minutes += minutes;
        out.sessions_count += 1;
        match category.as_str() {
            "deep_work" => out.deep_work_minutes += minutes,
            "engineering" => {
                out.deep_work_minutes += minutes;
                out.engineering_minutes += minutes;
            }
            "design" => {
                out.deep_work_minutes += minutes;
                out.design_minutes += minutes;
            }
            "research" => out.research_minutes += minutes,
            "communication" => out.communication_minutes += minutes,
            "meetings" => out.meeting_minutes += minutes,
            "shallow_work" => out.shallow_work_minutes += minutes,
            "idle" => out.idle_minutes += minutes,
            "blocked" => out.blocked_minutes += minutes,
            _ => out.shallow_work_minutes += minutes,
        }
        if is_deep_work_category(&category) {
            out.focused_session_count += 1;
            best_focus_block_minutes = best_focus_block_minutes.max(minutes);
        }
        if flow_state {
            out.flow_state_count += 1;
        }
    }
    out.context_switches = (out.sessions_count - 1).max(0);
    out.best_focus_block_minutes = best_focus_block_minutes;
    out.avg_focus_block_minutes = if out.focused_session_count > 0 {
        out.deep_work_minutes / out.focused_session_count
    } else {
        0
    };
    out
}

async fn compute_streak_days(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    until_utc: DateTime<Utc>,
) -> anyhow::Result<i64> {
    let rows = sqlx::query(
        r#"
        SELECT period_start, focus_score
        FROM user_period_metrics
        WHERE org_id = $1 AND user_id = $2 AND period_type = 'daily'
          AND period_start < $3
        ORDER BY period_start DESC
        LIMIT 60
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(until_utc)
    .fetch_all(pool)
    .await?;
    let mut streak = 0_i64;
    for row in rows {
        let score: Option<f64> = row.try_get("focus_score").unwrap_or(None);
        if score.unwrap_or(0.0) >= 70.0 {
            streak += 1;
        } else {
            break;
        }
    }
    Ok(streak)
}

fn snapshot_from_aggregate(aggregate: MetricAggregate) -> MetricSnapshot {
    let working_minutes = aggregate.tracked_minutes - aggregate.idle_minutes;
    let productive_minutes =
        aggregate.deep_work_minutes + aggregate.research_minutes + aggregate.communication_minutes;

    let deep_work_pct = if working_minutes > 0 {
        percentage(aggregate.deep_work_minutes, working_minutes)
    } else {
        0.0
    };
    let avg_session_length_score = ((aggregate.avg_focus_block_minutes as f64 / 60.0).min(1.0)) * 100.0;
    let context_switch_score = ((1.0 - (aggregate.context_switches as f64 / 20.0)).max(0.0)) * 100.0;
    let meeting_load_score = ((1.0 - (aggregate.meeting_minutes as f64 / 180.0)).max(0.0)) * 100.0;
    let focus_score = if aggregate.tracked_minutes > 0 {
        Some(
            ((deep_work_pct * 0.40)
                + (avg_session_length_score * 0.25)
                + (context_switch_score * 0.20)
                + (meeting_load_score * 0.15))
                .round(),
        )
    } else {
        None
    };

    MetricSnapshot {
        focus_score,
        tracked_minutes: aggregate.tracked_minutes,
        deep_work_minutes: aggregate.deep_work_minutes,
        engineering_minutes: aggregate.engineering_minutes,
        design_minutes: aggregate.design_minutes,
        research_minutes: aggregate.research_minutes,
        communication_minutes: aggregate.communication_minutes,
        meeting_minutes: aggregate.meeting_minutes,
        shallow_work_minutes: aggregate.shallow_work_minutes,
        idle_minutes: aggregate.idle_minutes,
        blocked_minutes: aggregate.blocked_minutes,
        context_switches: aggregate.context_switches,
        flow_state_count: aggregate.flow_state_count,
        sessions_count: aggregate.sessions_count,
        avg_focus_block_minutes: aggregate.avg_focus_block_minutes,
        best_focus_block_minutes: aggregate.best_focus_block_minutes,
        focused_session_count: aggregate.focused_session_count,
        streak_days: aggregate.current_streak_days,
        working_minutes,
        productive_minutes,
    }
}

fn snapshot_to_json(snapshot: &MetricSnapshot) -> Value {
    json!({
        "tracked_minutes": snapshot.tracked_minutes,
        "deep_work_minutes": snapshot.deep_work_minutes,
        "engineering_minutes": snapshot.engineering_minutes,
        "design_minutes": snapshot.design_minutes,
        "research_minutes": snapshot.research_minutes,
        "communication_minutes": snapshot.communication_minutes,
        "meeting_minutes": snapshot.meeting_minutes,
        "shallow_work_minutes": snapshot.shallow_work_minutes,
        "idle_minutes": snapshot.idle_minutes,
        "blocked_minutes": snapshot.blocked_minutes,
        "context_switches": snapshot.context_switches,
        "flow_state_count": snapshot.flow_state_count,
        "sessions_count": snapshot.sessions_count,
        "avg_focus_block_minutes": snapshot.avg_focus_block_minutes,
        "best_focus_block_minutes": snapshot.best_focus_block_minutes,
        "focused_session_count": snapshot.focused_session_count,
        "streak_days": snapshot.streak_days,
        "working_minutes": snapshot.working_minutes,
        "productive_minutes": snapshot.productive_minutes,
    })
}

fn snapshot_from_json(value: Value) -> MetricSnapshot {
    MetricSnapshot {
        focus_score: None,
        tracked_minutes: value.get("tracked_minutes").and_then(Value::as_i64).unwrap_or(0),
        deep_work_minutes: value.get("deep_work_minutes").and_then(Value::as_i64).unwrap_or(0),
        engineering_minutes: value.get("engineering_minutes").and_then(Value::as_i64).unwrap_or(0),
        design_minutes: value.get("design_minutes").and_then(Value::as_i64).unwrap_or(0),
        research_minutes: value.get("research_minutes").and_then(Value::as_i64).unwrap_or(0),
        communication_minutes: value.get("communication_minutes").and_then(Value::as_i64).unwrap_or(0),
        meeting_minutes: value.get("meeting_minutes").and_then(Value::as_i64).unwrap_or(0),
        shallow_work_minutes: value.get("shallow_work_minutes").and_then(Value::as_i64).unwrap_or(0),
        idle_minutes: value.get("idle_minutes").and_then(Value::as_i64).unwrap_or(0),
        blocked_minutes: value.get("blocked_minutes").and_then(Value::as_i64).unwrap_or(0),
        context_switches: value.get("context_switches").and_then(Value::as_i64).unwrap_or(0),
        flow_state_count: value.get("flow_state_count").and_then(Value::as_i64).unwrap_or(0),
        sessions_count: value.get("sessions_count").and_then(Value::as_i64).unwrap_or(0),
        avg_focus_block_minutes: value.get("avg_focus_block_minutes").and_then(Value::as_i64).unwrap_or(0),
        best_focus_block_minutes: value.get("best_focus_block_minutes").and_then(Value::as_i64).unwrap_or(0),
        focused_session_count: value.get("focused_session_count").and_then(Value::as_i64).unwrap_or(0),
        streak_days: value.get("streak_days").and_then(Value::as_i64).unwrap_or(0),
        working_minutes: value.get("working_minutes").and_then(Value::as_i64).unwrap_or(0),
        productive_minutes: value.get("productive_minutes").and_then(Value::as_i64).unwrap_or(0),
    }
}

fn derive_task_label(window_summary: &str) -> String {
    window_summary
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.trim_start_matches("- ").trim())
        .filter(|line| !line.is_empty())
        .unwrap_or("Activity session")
        .chars()
        .take(120)
        .collect()
}

#[derive(Debug, Clone, Copy)]
struct FrameClassification {
    category: &'static str,
    subcategory: Option<&'static str>,
    confidence: f64,
    is_productive: bool,
}

fn classify_frame(bundle_id: &str, app_name: &str, window_title: Option<&str>) -> FrameClassification {
    let haystack = format!(
        "{} {} {}",
        bundle_id.to_ascii_lowercase(),
        app_name.to_ascii_lowercase(),
        window_title.unwrap_or("").to_ascii_lowercase()
    );

    let matches_any = |needles: &[&str]| needles.iter().any(|needle| haystack.contains(needle));

    if matches_any(&["zoom", "meet", "calendar", "teams meeting", "google meet", "slack huddle"]) {
        return FrameClassification {
            category: "meetings",
            subcategory: None,
            confidence: 0.92,
            is_productive: false,
        };
    }
    if matches_any(&["slack", "discord", "mail", "gmail", "outlook", "messages", "teams"]) {
        return FrameClassification {
            category: "communication",
            subcategory: None,
            confidence: 0.9,
            is_productive: false,
        };
    }
    if matches_any(&["cursor", "visual studio code", "vscode", "xcode", "terminal", "iterm", "warp", "jetbrains", "goland", "rustrover", "datagrip"]) {
        return FrameClassification {
            category: "engineering",
            subcategory: Some("deep_work"),
            confidence: 0.94,
            is_productive: true,
        };
    }
    if matches_any(&["figma", "sketch", "framer"]) {
        return FrameClassification {
            category: "design",
            subcategory: Some("deep_work"),
            confidence: 0.93,
            is_productive: true,
        };
    }
    if matches_any(&["github", "gitlab", "linear", "jira", "notion", "docs", "documentation", "stackoverflow", "readme"]) {
        return FrameClassification {
            category: "research",
            subcategory: None,
            confidence: 0.78,
            is_productive: true,
        };
    }
    if matches_any(&["waiting", "blocked", "review requested", "checking checks", "build failed"]) {
        return FrameClassification {
            category: "blocked",
            subcategory: None,
            confidence: 0.7,
            is_productive: false,
        };
    }
    if matches_any(&["screen saver", "lock screen", "screensaver"]) {
        return FrameClassification {
            category: "idle",
            subcategory: None,
            confidence: 0.95,
            is_productive: false,
        };
    }
    if matches_any(&["finder", "files", "settings", "system settings"]) {
        return FrameClassification {
            category: "shallow_work",
            subcategory: None,
            confidence: 0.72,
            is_productive: false,
        };
    }

    FrameClassification {
        category: "deep_work",
        subcategory: None,
        confidence: 0.58,
        is_productive: true,
    }
}

fn period_bounds(report_type: ReportType, anchor_utc: DateTime<Utc>, tz: Tz) -> Period {
    match report_type {
        ReportType::Daily => report_periods::period_bounds_daily(anchor_utc, tz),
        ReportType::Weekly => report_periods::period_bounds_weekly(anchor_utc, tz),
        ReportType::Monthly => report_periods::period_bounds_monthly(anchor_utc, tz),
        ReportType::Quarterly => report_periods::period_bounds_quarterly(anchor_utc, tz),
        ReportType::Yearly => report_periods::period_bounds_yearly(anchor_utc, tz),
    }
}

struct ScopeWithPeriod {
    period: Period,
    serializable: PeriodScope,
}

fn period_scope(report_type: ReportType, anchor_utc: DateTime<Utc>, tz: Tz) -> ScopeWithPeriod {
    let period = period_bounds(report_type, anchor_utc, tz);
    ScopeWithPeriod {
        serializable: PeriodScope {
            report_type: report_type.as_str().to_string(),
            period_start: period.start_utc.to_rfc3339(),
            period_end: period.end_utc.to_rfc3339(),
            period_key: period.key.clone(),
            tz: tz.name().to_string(),
        },
        period,
    }
}

fn previous_period(report_type: ReportType, current: &Period, tz: Tz) -> Period {
    let prev_anchor = current.start_utc - Duration::seconds(1);
    period_bounds(report_type, prev_anchor, tz)
}

fn is_deep_work_category(category: &str) -> bool {
    matches!(category, "deep_work" | "engineering" | "design")
}

fn intensity_label(snapshot: &MetricSnapshot) -> &'static str {
    match snapshot.focus_score.unwrap_or(0.0) as i64 {
        85..=100 => "Sustained",
        70..=84 => "On track",
        50..=69 => "Patchy",
        1..=49 => "Thin signal",
        _ => "No signal",
    }
}

fn bottleneck_hint(snapshot: &MetricSnapshot) -> &'static str {
    if snapshot.blocked_minutes >= 60 {
        "Blocked work is consuming the period."
    } else if snapshot.meeting_minutes >= 180 {
        "Meetings are compressing focus time."
    } else if snapshot.context_switches >= 15 {
        "Context switching is dragging the day."
    } else if snapshot.deep_work_minutes == 0 && snapshot.tracked_minutes > 0 {
        "There is activity, but not enough deep work."
    } else {
        "The work signal is comparatively clean."
    }
}

fn build_user_kpis(_report_type: ReportType, period: &Period, metrics: &MetricSnapshot) -> Vec<KpiRow> {
    let days = ((period.end_utc - period.start_utc).num_days()).max(1);
    let deep_work_target = (DEFAULT_DEEP_WORK_TARGET_MINUTES_PER_DAY * days) as f64;
    let context_switch_target = (DEFAULT_CONTEXT_SWITCH_THRESHOLD_PER_DAY * days) as f64;
    vec![
        build_kpi(
            "deep_work",
            "Deep work",
            metrics.deep_work_minutes as f64,
            deep_work_target,
            "min",
        ),
        build_kpi(
            "avg_focus_block",
            "Avg focus block",
            metrics.avg_focus_block_minutes as f64,
            DEFAULT_AVG_FOCUS_BLOCK_TARGET_MINUTES as f64,
            "min",
        ),
        build_inverse_kpi(
            "context_switches",
            "Context switches",
            metrics.context_switches as f64,
            context_switch_target,
            "switches",
        ),
        build_inverse_kpi(
            "meeting_load",
            "Meeting load",
            metrics.meeting_minutes as f64,
            (180 * days) as f64,
            "min",
        ),
    ]
}

fn build_kpi(id: &str, label: &str, current: f64, target: f64, unit: &str) -> KpiRow {
    let progress = progress_ratio(current, target);
    let status = if current >= target {
        "on_track"
    } else if current >= target * 0.75 {
        "at_risk"
    } else {
        "off_track"
    };
    KpiRow {
        id: id.to_string(),
        label: label.to_string(),
        current,
        target,
        unit: unit.to_string(),
        status: status.to_string(),
        progress,
    }
}

fn build_inverse_kpi(id: &str, label: &str, current: f64, target: f64, unit: &str) -> KpiRow {
    let safe_target = target.max(1.0);
    let progress = (1.0 - (current / safe_target)).clamp(0.0, 1.0);
    let status = if current <= target {
        "on_track"
    } else if current <= target * 1.25 {
        "at_risk"
    } else {
        "off_track"
    };
    KpiRow {
        id: id.to_string(),
        label: label.to_string(),
        current,
        target,
        unit: unit.to_string(),
        status: status.to_string(),
        progress,
    }
}

fn percentage(value: i64, total: i64) -> f64 {
    if total <= 0 {
        0.0
    } else {
        ((value as f64 / total as f64) * 1000.0).round() / 10.0
    }
}

fn progress_ratio(current: f64, target: f64) -> f64 {
    if target <= 0.0 {
        0.0
    } else {
        (current / target).clamp(0.0, 1.0)
    }
}

fn status_from_category(category: &str) -> &'static str {
    match category {
        "engineering" | "design" | "deep_work" => "Focused",
        "communication" | "shallow_work" | "research" => "Shallow Work",
        "meetings" => "Meeting",
        "blocked" => "Blocked",
        "idle" => "Idle",
        _ => "Away",
    }
}

fn build_heatmap_buckets(report_type: ReportType, period: &Period, tz: Tz) -> Vec<HeatmapBucket> {
    let mut out = Vec::new();
    match report_type {
        ReportType::Daily => {
            for hour in 0..24 {
                out.push(HeatmapBucket {
                    key: format!("{:02}", hour),
                    label: format!("{:02}:00", hour),
                });
            }
        }
        ReportType::Weekly | ReportType::Monthly => {
            let mut cursor = period.start_utc;
            while cursor < period.end_utc {
                let local = cursor.with_timezone(&tz).date_naive();
                out.push(HeatmapBucket {
                    key: local.to_string(),
                    label: local.format("%b %-d").to_string(),
                });
                cursor += Duration::days(1);
            }
        }
        ReportType::Quarterly | ReportType::Yearly => {
            let mut cursor = period.start_utc;
            while cursor < period.end_utc {
                let local = cursor.with_timezone(&tz);
                let key = format!("{:04}-{:02}", local.year(), local.month());
                if out.last().map(|bucket| bucket.key.as_str()) != Some(key.as_str()) {
                    out.push(HeatmapBucket {
                        key: key.clone(),
                        label: local.format("%b %Y").to_string(),
                    });
                }
                cursor += Duration::days(7);
            }
        }
    }
    out
}

fn bucket_key_for_time(report_type: ReportType, ts: DateTime<Utc>, tz: Tz) -> String {
    let local = ts.with_timezone(&tz);
    match report_type {
        ReportType::Daily => format!("{:02}", local.hour()),
        ReportType::Weekly | ReportType::Monthly => local.date_naive().to_string(),
        ReportType::Quarterly | ReportType::Yearly => format!("{:04}-{:02}", local.year(), local.month()),
    }
}

async fn build_velocity_points(
    pool: &PgPool,
    org_id: &str,
    report_type: ReportType,
    period: &Period,
    tz: Tz,
    visible_users: Option<&[String]>,
) -> anyhow::Result<Vec<VelocityPoint>> {
    let mut by_bucket: BTreeMap<String, MetricAggregate> = BTreeMap::new();
    let vu: Option<Vec<&str>> = visible_users.map(|v| v.iter().map(|s| s.as_str()).collect());
    let rows = sqlx::query(
        r#"
        SELECT started_at, ended_at, category, flow_state
        FROM activity_sessions
        WHERE org_id = $1
          AND started_at >= $2 AND started_at < $3
          AND ($4::text[] IS NULL OR user_id = ANY($4))
        ORDER BY started_at ASC
        "#,
    )
    .bind(org_id)
    .bind(period.start_utc)
    .bind(period.end_utc)
    .bind(vu.as_deref())
    .fetch_all(pool)
    .await?;
    for row in rows {
        let started_at: DateTime<Utc> = row.try_get("started_at")?;
        let ended_at: DateTime<Utc> = row.try_get("ended_at")?;
        let category: String = row.try_get("category")?;
        let flow_state: bool = row.try_get("flow_state").unwrap_or(false);
        let key = bucket_key_for_time(report_type, started_at, tz);
        let aggregate = by_bucket.entry(key).or_default();
        let minutes = (ended_at - started_at).num_minutes().max(1);
        aggregate.tracked_minutes += minutes;
        aggregate.sessions_count += 1;
        if is_deep_work_category(&category) {
            aggregate.deep_work_minutes += minutes;
        }
        if category == "meetings" {
            aggregate.meeting_minutes += minutes;
        }
        if category == "idle" {
            aggregate.idle_minutes += minutes;
        }
        if flow_state {
            aggregate.flow_state_count += 1;
        }
    }

    Ok(by_bucket
        .into_iter()
        .map(|(key, aggregate)| {
            let snapshot = snapshot_from_aggregate(aggregate);
            VelocityPoint {
                label: key.clone(),
                key,
                focus_score: snapshot.focus_score,
                tracked_minutes: snapshot.tracked_minutes,
            }
        })
        .collect())
}

fn severity_rank(value: &str) -> i32 {
    match value {
        "critical" => 1,
        "high" => 2,
        "medium" => 3,
        "low" => 4,
        _ => 5,
    }
}

async fn persist_assets(
    cfg: &AppConfig,
    job: &jobs::Job,
    _screenshot_id: &str,
    bytes: &[u8],
    mime_type: &str,
) -> anyhow::Result<AssetBundle> {
    let original_ext = extension_for_mime(mime_type);
    let base_dir = cfg
        .activity_assets_dir
        .join(&job.org_id)
        .join(&job.user_id)
        .join(job.window_start.format("%Y%m%d").to_string());
    tokio::fs::create_dir_all(&base_dir).await?;

    let original_id = Uuid::new_v4();
    let original_path = base_dir.join(format!("{}-original.{}", original_id, original_ext));
    tokio::fs::write(&original_path, bytes).await?;
    let original_hash = sha256_hex(bytes);

    let thumbnail_id = Uuid::new_v4();
    let blurred_id = Uuid::new_v4();
    let (thumbnail_bytes, blurred_bytes, derived_width, derived_height, derived_mime) =
        match image::load_from_memory(bytes) {
            Ok(image) => {
                let resized = image.resize(cfg.thumbnail_max_edge, cfg.thumbnail_max_edge, FilterType::Triangle);
                let blurred = resized.blur(cfg.thumbnail_blur_sigma);
                (
                    encode_jpeg(&resized)?,
                    encode_jpeg(&blurred)?,
                    Some(resized.width() as i32),
                    Some(resized.height() as i32),
                    "image/jpeg".to_string(),
                )
            }
            Err(_) => (
                bytes.to_vec(),
                bytes.to_vec(),
                None,
                None,
                mime_type.to_string(),
            ),
        };
    let thumbnail_ext = extension_for_mime(&derived_mime);
    let thumbnail_path = base_dir.join(format!("{}-thumb.{}", thumbnail_id, thumbnail_ext));
    tokio::fs::write(&thumbnail_path, &thumbnail_bytes).await?;

    let blurred_ext = extension_for_mime(&derived_mime);
    let blurred_path = base_dir.join(format!("{}-blur.{}", blurred_id, blurred_ext));
    tokio::fs::write(&blurred_path, &blurred_bytes).await?;

    Ok(AssetBundle {
        original: AssetVariant {
            id: original_id,
            variant: "original",
            mime_type: mime_type.to_string(),
            storage_path: original_path.to_string_lossy().into_owned(),
            width: None,
            height: None,
            byte_size: bytes.len() as i64,
            sha256: original_hash,
        },
        thumbnail: AssetVariant {
            id: thumbnail_id,
            variant: "thumbnail",
            mime_type: derived_mime.clone(),
            storage_path: thumbnail_path.to_string_lossy().into_owned(),
            width: derived_width,
            height: derived_height,
            byte_size: thumbnail_bytes.len() as i64,
            sha256: sha256_hex(&thumbnail_bytes),
        },
        blurred: AssetVariant {
            id: blurred_id,
            variant: "blurred",
            mime_type: derived_mime,
            storage_path: blurred_path.to_string_lossy().into_owned(),
            width: derived_width,
            height: derived_height,
            byte_size: blurred_bytes.len() as i64,
            sha256: sha256_hex(&blurred_bytes),
        },
    })
}

fn encode_jpeg(image: &image::DynamicImage) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 82);
    encoder.encode_image(image)?;
    Ok(bytes)
}

fn extension_for_mime(mime_type: &str) -> &'static str {
    match mime_type {
        "image/png" => "png",
        _ => "jpg",
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

struct ActivityZipArchive {
    archive: zip::ZipArchive<std::fs::File>,
    index: HashMap<String, (usize, String)>,
}

#[derive(Debug, Clone)]
struct SampleWindowPlan {
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    bundle_id: String,
    app_name: String,
    window_title: Option<String>,
    summary: String,
    key_count: i64,
}

#[derive(Debug, Clone)]
struct SampleUserPlan {
    user_id: String,
    windows: Vec<SampleWindowPlan>,
}

fn sample_window(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    bundle_id: &str,
    app_name: &str,
    window_title: Option<&str>,
    summary: &str,
    key_count: i64,
) -> SampleWindowPlan {
    SampleWindowPlan {
        start,
        end,
        bundle_id: bundle_id.to_string(),
        app_name: app_name.to_string(),
        window_title: window_title.map(ToString::to_string),
        summary: summary.to_string(),
        key_count,
    }
}

fn sample_job(ctx: &AuthContext, user_id: &str, window_start: DateTime<Utc>, window_end: DateTime<Utc>) -> jobs::Job {
    jobs::Job {
        id: Uuid::new_v4(),
        org_id: ctx.org_id.clone(),
        user_id: user_id.to_string(),
        window_start,
        window_end,
        status: jobs::JobStatus::Succeeded,
        error: None,
        upload_dir: None,
        payload_deleted: true,
        created_at: Utc::now(),
        started_at: Some(Utc::now()),
        finished_at: Some(Utc::now()),
        log_entry_id: None,
    }
}

fn parsed_window_from_sample(window: &SampleWindowPlan) -> ParsedWindow {
    let mut screenshots = Vec::new();
    let frame_count = (((window.end - window.start).num_minutes()).max(30) / 15).max(2);
    let step_seconds = ((window.end - window.start).num_seconds() / frame_count.max(1)).max(60);

    for idx in 0..frame_count {
        let ts = (window.start + Duration::seconds(step_seconds * idx)).min(window.end - Duration::seconds(30));
        screenshots.push(crate::timeline::ScreenshotRec {
            id: format!("sample-{}-{}", window.app_name.to_ascii_lowercase(), idx),
            ts,
            bundle_id: window.bundle_id.clone(),
            app_name: window.app_name.clone(),
            window_title: window.window_title.clone(),
        });
    }

    let typing_segments = if window.key_count > 0 {
        vec![crate::timeline::TypingRec {
            id: format!("typing-{}", window.app_name.to_ascii_lowercase()),
            started_at: window.start,
            ended_at: window.end,
            key_count: window.key_count,
            bundle_id: window.bundle_id.clone(),
            app_name: window.app_name.clone(),
            window_title: window.window_title.clone(),
        }]
    } else {
        Vec::new()
    };

    ParsedWindow {
        screenshots,
        typing_segments,
        key_events: Vec::new(),
    }
}

impl ActivityZipArchive {
    fn open(path: &Path) -> anyhow::Result<Self> {
        let file = std::fs::File::open(path)?;
        let mut archive = zip::ZipArchive::new(file)?;
        let mut index = HashMap::new();
        for i in 0..archive.len() {
            let file = archive.by_index(i)?;
            let name = file.name().to_string();
            let base = Path::new(&name)
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or_default();
            if let Some((id, mime)) = split_id_ext(base) {
                index.insert(id, (i, mime));
            }
        }
        let file = std::fs::File::open(path)?;
        let archive = zip::ZipArchive::new(file)?;
        Ok(Self { archive, index })
    }

    fn read_bytes(&mut self, screenshot_id: &str) -> anyhow::Result<Option<(Vec<u8>, String)>> {
        let Some((idx, mime)) = self.index.get(screenshot_id).cloned() else {
            return Ok(None);
        };
        let mut file = self.archive.by_index(idx)?;
        let mut bytes = Vec::new();
        use std::io::Read;
        file.read_to_end(&mut bytes)?;
        Ok(Some((bytes, mime)))
    }
}

fn split_id_ext(base: &str) -> Option<(String, String)> {
    let path = Path::new(base);
    let stem = path.file_stem()?.to_str()?.to_string();
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        _ => return None,
    };
    Some((stem, mime.to_string()))
}
