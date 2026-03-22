use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgPool, Row};
use uuid::Uuid;

#[derive(Debug)]
pub struct ExpiredPeriodError;

impl std::fmt::Display for ExpiredPeriodError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "period expired (hard-locked)")
    }
}

impl std::error::Error for ExpiredPeriodError {}

#[derive(Debug, Clone)]
pub struct ReportRow {
    pub id: Uuid,
    pub org_id: String,
    pub user_id: String,
    pub tz: String,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub period_key: String,
    pub static_json: Value,
    pub content_json: Value,
    pub markdown: String,
    pub cursor_ts: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn table_name(report_type: &str) -> &'static str {
    match report_type {
        "daily" => "daily_reports",
        "weekly" => "weekly_reports",
        "monthly" => "monthly_reports",
        "quarterly" => "quarterly_reports",
        "yearly" => "yearly_reports",
        _ => "daily_reports",
    }
}

pub async fn get_report_by_period_start(
    pool: &PgPool,
    report_type: &str,
    org_id: &str,
    user_id: &str,
    period_start: DateTime<Utc>,
) -> anyhow::Result<Option<ReportRow>> {
    let table = table_name(report_type);
    let q = format!(
        "SELECT id, org_id, user_id, tz, period_start, period_end, period_key, static_json, content_json, markdown, cursor_ts, updated_at \
         FROM {table} WHERE org_id=$1 AND user_id=$2 AND period_start=$3"
    );
    let row = sqlx::query(&q)
        .bind(org_id)
        .bind(user_id)
        .bind(period_start)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(row_to_report))
}

pub async fn upsert_report(
    pool: &PgPool,
    report_type: &str,
    org_id: &str,
    user_id: &str,
    tz: &str,
    period_start: DateTime<Utc>,
    period_end: DateTime<Utc>,
    period_key: &str,
    static_json: &Value,
    content_json: &Value,
    markdown: &str,
    cursor_ts: DateTime<Utc>,
) -> anyhow::Result<ReportRow> {
    upsert_report_inner(
        pool,
        report_type,
        org_id,
        user_id,
        tz,
        period_start,
        period_end,
        period_key,
        static_json,
        content_json,
        markdown,
        cursor_ts,
        false,
    )
    .await
}

pub async fn upsert_report_allow_expired(
    pool: &PgPool,
    report_type: &str,
    org_id: &str,
    user_id: &str,
    tz: &str,
    period_start: DateTime<Utc>,
    period_end: DateTime<Utc>,
    period_key: &str,
    static_json: &Value,
    content_json: &Value,
    markdown: &str,
    cursor_ts: DateTime<Utc>,
) -> anyhow::Result<ReportRow> {
    upsert_report_inner(
        pool,
        report_type,
        org_id,
        user_id,
        tz,
        period_start,
        period_end,
        period_key,
        static_json,
        content_json,
        markdown,
        cursor_ts,
        true,
    )
    .await
}

async fn upsert_report_inner(
    pool: &PgPool,
    report_type: &str,
    org_id: &str,
    user_id: &str,
    tz: &str,
    period_start: DateTime<Utc>,
    period_end: DateTime<Utc>,
    period_key: &str,
    static_json: &Value,
    content_json: &Value,
    markdown: &str,
    cursor_ts: DateTime<Utc>,
    allow_expired: bool,
) -> anyhow::Result<ReportRow> {
    // Hard lock by time: never write to a report whose window already ended.
    if !allow_expired && Utc::now() >= period_end {
        return Err(ExpiredPeriodError.into());
    }

    let table = table_name(report_type);
    let q = format!(
        r#"
        INSERT INTO {table}
          (id, org_id, user_id, tz, period_start, period_end, period_key, static_json, content_json, markdown, cursor_ts)
        VALUES
          ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)
        ON CONFLICT (org_id, user_id, period_start)
        DO UPDATE SET
          tz = excluded.tz,
          period_end = excluded.period_end,
          period_key = excluded.period_key,
          static_json = excluded.static_json,
          content_json = excluded.content_json,
          markdown = excluded.markdown,
          cursor_ts = excluded.cursor_ts,
          updated_at = now()
        RETURNING id, org_id, user_id, tz, period_start, period_end, period_key, static_json, content_json, markdown, cursor_ts, updated_at
        "#
    );

    let row = sqlx::query(&q)
        .bind(Uuid::new_v4())
        .bind(org_id)
        .bind(user_id)
        .bind(tz)
        .bind(period_start)
        .bind(period_end)
        .bind(period_key)
        .bind(static_json)
        .bind(content_json)
        .bind(markdown)
        .bind(cursor_ts)
        .fetch_one(pool)
        .await?;

    Ok(row_to_report(row))
}

fn row_to_report(row: sqlx::postgres::PgRow) -> ReportRow {
    ReportRow {
        id: row.try_get("id").unwrap(),
        org_id: row.try_get("org_id").unwrap(),
        user_id: row.try_get("user_id").unwrap(),
        tz: row.try_get("tz").unwrap(),
        period_start: row.try_get("period_start").unwrap(),
        period_end: row.try_get("period_end").unwrap(),
        period_key: row.try_get("period_key").unwrap(),
        static_json: row.try_get("static_json").unwrap(),
        content_json: row.try_get("content_json").unwrap(),
        markdown: row.try_get("markdown").unwrap(),
        cursor_ts: row.try_get("cursor_ts").unwrap(),
        updated_at: row.try_get("updated_at").unwrap(),
    }
}
