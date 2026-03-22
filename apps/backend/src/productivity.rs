use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};

use crate::{
    report_jobs::ReportType,
    report_periods::{self, Period},
    report_storage::{self, ReportRow},
};

#[derive(Debug, Clone, Serialize)]
pub struct ReportListItem {
    #[serde(rename = "type")]
    pub report_type: String,
    pub period_start: String,
    pub period_end: String,
    pub period_key: String,
    pub updated_at: String,
    pub source: String,
}

#[derive(Debug, Serialize)]
pub struct ReportTypeOverview {
    #[serde(rename = "type")]
    pub report_type: String,
    pub count: i64,
    pub latest: Option<ReportListItem>,
}

#[derive(Debug, Serialize)]
pub struct RecentLogEntry {
    pub window_start: String,
    pub window_end: String,
    pub created_at: String,
    pub summary: String,
}

#[derive(Debug, Serialize)]
pub struct ReportsOverview {
    pub types: Vec<ReportTypeOverview>,
    pub latest_report: Option<ReportListItem>,
    pub recent_log: Option<RecentLogEntry>,
}

#[derive(Debug, Serialize)]
pub struct DerivedSection {
    pub title: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ReportDetail {
    #[serde(rename = "type")]
    pub report_type: String,
    pub org_id: String,
    pub user_id: String,
    pub tz: String,
    pub period_start: String,
    pub period_end: String,
    pub period_key: String,
    pub updated_at: String,
    pub source: String,
    pub format: String,
    pub static_json: Value,
    pub content_json: Value,
    pub markdown: String,
    pub sections: Vec<DerivedSection>,
}

#[derive(Debug, Serialize)]
pub struct ActivitySummary {
    #[serde(rename = "type")]
    pub report_type: String,
    pub period_start: String,
    pub period_end: String,
    pub period_key: String,
    pub tz: String,
    pub source: String,
    pub windows_logged: i64,
    pub recent_summaries: Vec<String>,
    pub static_json: Value,
}

pub async fn get_reports_overview(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
) -> anyhow::Result<ReportsOverview> {
    let report_types = [
        ReportType::Daily,
        ReportType::Weekly,
        ReportType::Monthly,
        ReportType::Quarterly,
        ReportType::Yearly,
    ];

    let mut types = Vec::with_capacity(report_types.len());
    let mut latest_report: Option<ReportListItem> = None;

    for report_type in report_types {
        let count = count_reports(pool, report_type, org_id, user_id).await?;
        let latest = latest_report_for_type(pool, report_type, org_id, user_id).await?;
        if latest_report.is_none() {
            latest_report = latest.clone();
        } else if let (Some(current_best), Some(candidate)) = (&latest_report, &latest) {
            if candidate.updated_at > current_best.updated_at {
                latest_report = Some(candidate.clone());
            }
        }
        types.push(ReportTypeOverview {
            report_type: report_type.as_str().to_string(),
            count,
            latest,
        });
    }

    let recent_log = sqlx::query(
        r#"
        SELECT window_start, window_end, created_at, summary
        FROM log_entries
        WHERE org_id = $1 AND user_id = $2
        ORDER BY window_start DESC
        LIMIT 1
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?
    .map(|row| RecentLogEntry {
        window_start: row
            .try_get::<DateTime<Utc>, _>("window_start")
            .unwrap()
            .to_rfc3339(),
        window_end: row
            .try_get::<DateTime<Utc>, _>("window_end")
            .unwrap()
            .to_rfc3339(),
        created_at: row
            .try_get::<DateTime<Utc>, _>("created_at")
            .unwrap()
            .to_rfc3339(),
        summary: row.try_get("summary").unwrap_or_default(),
    });

    Ok(ReportsOverview {
        types,
        latest_report,
        recent_log,
    })
}

pub async fn list_reports(
    pool: &PgPool,
    report_type: ReportType,
    org_id: &str,
    user_id: &str,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
    limit: i64,
) -> anyhow::Result<Vec<ReportListItem>> {
    let table = table_name(report_type);
    let q = format!(
        r#"
        SELECT period_start, period_end, period_key, updated_at
        FROM {table}
        WHERE org_id = $1 AND user_id = $2
          AND ($3::timestamptz IS NULL OR period_start >= $3)
          AND ($4::timestamptz IS NULL OR period_start <= $4)
        ORDER BY period_start DESC
        LIMIT $5
        "#
    );
    let rows = sqlx::query(&q)
        .bind(org_id)
        .bind(user_id)
        .bind(from)
        .bind(to)
        .bind(limit)
        .fetch_all(pool)
        .await?;

    Ok(rows
        .into_iter()
        .map(|row| ReportListItem {
            report_type: report_type.as_str().to_string(),
            period_start: row
                .try_get::<DateTime<Utc>, _>("period_start")
                .unwrap()
                .to_rfc3339(),
            period_end: row
                .try_get::<DateTime<Utc>, _>("period_end")
                .unwrap()
                .to_rfc3339(),
            period_key: row.try_get("period_key").unwrap_or_default(),
            updated_at: row
                .try_get::<DateTime<Utc>, _>("updated_at")
                .unwrap()
                .to_rfc3339(),
            source: "report".to_string(),
        })
        .collect())
}

pub async fn get_report_detail(
    pool: &PgPool,
    report_type: ReportType,
    org_id: &str,
    user_id: &str,
    period_start: DateTime<Utc>,
) -> anyhow::Result<Option<ReportDetail>> {
    let row =
        report_storage::get_report_by_period_start(pool, report_type.as_str(), org_id, user_id, period_start)
            .await?;

    Ok(row.map(|report| report_to_detail(report_type, report)))
}

pub async fn get_activity_summary(
    pool: &PgPool,
    report_type: ReportType,
    org_id: &str,
    user_id: &str,
    anchor_utc: DateTime<Utc>,
) -> anyhow::Result<ActivitySummary> {
    let tz = report_periods::get_user_tz(pool, org_id, user_id).await;
    let period = period_for_type(report_type, anchor_utc, tz);

    let rows = sqlx::query(
        r#"
        SELECT window_start, window_end, summary
        FROM log_entries
        WHERE org_id = $1 AND user_id = $2
          AND window_start >= $3 AND window_start < $4
        ORDER BY window_start ASC
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(period.start_utc)
    .bind(period.end_utc)
    .fetch_all(pool)
    .await?;

    let windows_logged = rows.len() as i64;
    let recent_summaries = rows
        .iter()
        .rev()
        .filter_map(|row| row.try_get::<String, _>("summary").ok())
        .filter(|summary| !summary.trim().is_empty())
        .take(5)
        .collect::<Vec<_>>();

    let static_json = match report_type {
        ReportType::Daily => compute_daily_static_json(rows, tz, &period)?,
        ReportType::Weekly => compute_day_series_static_json(rows, tz, &period, report_type)?,
        ReportType::Monthly => compute_day_series_static_json(rows, tz, &period, report_type)?,
        ReportType::Quarterly => compute_week_series_static_json(rows, tz, &period, report_type)?,
        ReportType::Yearly => compute_week_series_static_json(rows, tz, &period, report_type)?,
    };

    Ok(ActivitySummary {
        report_type: report_type.as_str().to_string(),
        period_start: period.start_utc.to_rfc3339(),
        period_end: period.end_utc.to_rfc3339(),
        period_key: period.key,
        tz: tz.name().to_string(),
        source: "logs".to_string(),
        windows_logged,
        recent_summaries,
        static_json,
    })
}

async fn count_reports(
    pool: &PgPool,
    report_type: ReportType,
    org_id: &str,
    user_id: &str,
) -> anyhow::Result<i64> {
    let table = table_name(report_type);
    let q = format!("SELECT count(*) AS count FROM {table} WHERE org_id = $1 AND user_id = $2");
    let row = sqlx::query(&q)
        .bind(org_id)
        .bind(user_id)
        .fetch_one(pool)
        .await?;
    Ok(row.try_get("count")?)
}

async fn latest_report_for_type(
    pool: &PgPool,
    report_type: ReportType,
    org_id: &str,
    user_id: &str,
) -> anyhow::Result<Option<ReportListItem>> {
    let mut reports = list_reports(pool, report_type, org_id, user_id, None, None, 1).await?;
    Ok(reports.pop())
}

fn report_to_detail(report_type: ReportType, report: ReportRow) -> ReportDetail {
    ReportDetail {
        report_type: report_type.as_str().to_string(),
        org_id: report.org_id,
        user_id: report.user_id,
        tz: report.tz,
        period_start: report.period_start.to_rfc3339(),
        period_end: report.period_end.to_rfc3339(),
        period_key: report.period_key,
        updated_at: report.updated_at.to_rfc3339(),
        source: "report".to_string(),
        format: if report.content_json != json!({}) {
            "structured_v2".to_string()
        } else {
            "markdown_v1".to_string()
        },
        static_json: report.static_json,
        content_json: report.content_json,
        sections: markdown_sections(&report.markdown),
        markdown: report.markdown,
    }
}

fn markdown_sections(markdown: &str) -> Vec<DerivedSection> {
    let mut sections = Vec::new();
    let mut current_title: Option<String> = None;
    let mut current_lines: Vec<String> = Vec::new();

    for raw_line in markdown.lines() {
        let line = raw_line.trim();
        if line.starts_with("<!--") || line.is_empty() {
            continue;
        }
        if line.starts_with("# ") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("## ") {
            if let Some(title) = current_title.take() {
                if !current_lines.is_empty() {
                    sections.push(DerivedSection {
                        title,
                        lines: std::mem::take(&mut current_lines),
                    });
                }
            }
            current_title = Some(rest.to_string());
            continue;
        }
        if line.contains("(LLM disabled)") {
            continue;
        }
        if current_title.is_none() {
            current_title = Some("Summary".to_string());
        }
        current_lines.push(line.trim_start_matches("- ").to_string());
    }

    if let Some(title) = current_title {
        if !current_lines.is_empty() {
            sections.push(DerivedSection {
                title,
                lines: current_lines,
            });
        }
    }

    sections
}

fn period_for_type(report_type: ReportType, anchor_utc: DateTime<Utc>, tz: Tz) -> Period {
    match report_type {
        ReportType::Daily => report_periods::period_bounds_daily(anchor_utc, tz),
        ReportType::Weekly => report_periods::period_bounds_weekly(anchor_utc, tz),
        ReportType::Monthly => report_periods::period_bounds_monthly(anchor_utc, tz),
        ReportType::Quarterly => report_periods::period_bounds_quarterly(anchor_utc, tz),
        ReportType::Yearly => report_periods::period_bounds_yearly(anchor_utc, tz),
    }
}

fn compute_daily_static_json(
    rows: Vec<sqlx::postgres::PgRow>,
    tz: Tz,
    period: &Period,
) -> anyhow::Result<Value> {
    let mut grid = vec![0u8; 96];
    let mut first: Option<DateTime<Utc>> = None;
    let mut last: Option<DateTime<Utc>> = None;

    for row in &rows {
        let window_start: DateTime<Utc> = row.try_get("window_start")?;
        if first.is_none() {
            first = Some(window_start);
        }
        last = Some(window_start);
        if let Some(idx) = report_periods::align_to_15m_slot_index(window_start, tz, period.start_utc) {
            grid[idx] = 1;
        }
    }

    let slots_logged: i64 = grid.iter().map(|slot| *slot as i64).sum();
    let tracked_minutes = slots_logged * 15;

    let mut longest_streak = 0_i64;
    let mut current_streak = 0_i64;
    let mut active_indices = Vec::new();
    for (index, slot) in grid.iter().enumerate() {
        if *slot == 1 {
            current_streak += 1;
            longest_streak = longest_streak.max(current_streak);
            active_indices.push(index as i64);
        } else {
            current_streak = 0;
        }
    }

    let mut largest_gap_slots = 0_i64;
    for window in active_indices.windows(2) {
        let gap = window[1] - window[0] - 1;
        if gap > largest_gap_slots {
            largest_gap_slots = gap;
        }
    }

    Ok(json!({
        "type": "daily",
        "period_start": period.start_utc.to_rfc3339(),
        "period_end": period.end_utc.to_rfc3339(),
        "slots_logged": slots_logged,
        "tracked_minutes": tracked_minutes,
        "first_window_start": first.map(|value| value.to_rfc3339()),
        "last_window_start": last.map(|value| value.to_rfc3339()),
        "largest_gap_minutes": largest_gap_slots * 15,
        "longest_streak_slots": longest_streak,
        "grid_15m": grid,
    }))
}

fn compute_day_series_static_json(
    rows: Vec<sqlx::postgres::PgRow>,
    tz: Tz,
    period: &Period,
    report_type: ReportType,
) -> anyhow::Result<Value> {
    let mut by_day: BTreeMap<String, i64> = BTreeMap::new();
    for row in rows {
        let window_start: DateTime<Utc> = row.try_get("window_start")?;
        let day = window_start.with_timezone(&tz).date_naive().to_string();
        *by_day.entry(day).or_insert(0) += 1;
    }
    let slots_by_day = by_day.into_iter().collect::<Vec<_>>();
    let slots_logged = slots_by_day.iter().map(|(_, value)| *value).sum::<i64>();

    Ok(json!({
        "type": report_type.as_str(),
        "period_start": period.start_utc.to_rfc3339(),
        "period_end": period.end_utc.to_rfc3339(),
        "slots_logged": slots_logged,
        "slots_by_day": slots_by_day,
    }))
}

fn compute_week_series_static_json(
    rows: Vec<sqlx::postgres::PgRow>,
    tz: Tz,
    period: &Period,
    report_type: ReportType,
) -> anyhow::Result<Value> {
    let mut by_week: BTreeMap<String, i64> = BTreeMap::new();
    for row in rows {
        let window_start: DateTime<Utc> = row.try_get("window_start")?;
        let local = window_start.with_timezone(&tz).date_naive().iso_week();
        let key = format!("{:04}-W{:02}", local.year(), local.week());
        *by_week.entry(key).or_insert(0) += 1;
    }
    let slots_by_week = by_week.into_iter().collect::<Vec<_>>();
    let slots_logged = slots_by_week.iter().map(|(_, value)| *value).sum::<i64>();

    Ok(json!({
        "type": report_type.as_str(),
        "period_start": period.start_utc.to_rfc3339(),
        "period_end": period.end_utc.to_rfc3339(),
        "slots_logged": slots_logged,
        "slots_by_week": slots_by_week,
    }))
}

fn table_name(report_type: ReportType) -> &'static str {
    match report_type {
        ReportType::Daily => "daily_reports",
        ReportType::Weekly => "weekly_reports",
        ReportType::Monthly => "monthly_reports",
        ReportType::Quarterly => "quarterly_reports",
        ReportType::Yearly => "yearly_reports",
    }
}
