use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::report_periods;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportType {
    Daily,
    Weekly,
    Monthly,
    Quarterly,
    Yearly,
}

impl ReportType {
    pub fn as_str(&self) -> &'static str {
        match self {
            ReportType::Daily => "daily",
            ReportType::Weekly => "weekly",
            ReportType::Monthly => "monthly",
            ReportType::Quarterly => "quarterly",
            ReportType::Yearly => "yearly",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "daily" => Some(Self::Daily),
            "weekly" => Some(Self::Weekly),
            "monthly" => Some(Self::Monthly),
            "quarterly" => Some(Self::Quarterly),
            "yearly" => Some(Self::Yearly),
            _ => None,
        }
    }

    pub fn priority(&self) -> i32 {
        match self {
            ReportType::Daily => 1,
            ReportType::Weekly => 2,
            ReportType::Monthly => 3,
            ReportType::Quarterly => 4,
            ReportType::Yearly => 5,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ReportJob {
    pub id: Uuid,
    pub org_id: String,
    pub user_id: String,
    pub report_type: ReportType,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub status: String,
    pub error: Option<String>,
    pub run_after: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

pub async fn enqueue_job(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    report_type: ReportType,
    period_start: DateTime<Utc>,
    period_end: DateTime<Utc>,
    run_after: DateTime<Utc>,
) -> anyhow::Result<()> {
    // If the period is already ended, don't enqueue work (hard-lock by time).
    if Utc::now() >= period_end {
        return Ok(());
    }

    sqlx::query(
        r#"
        INSERT INTO report_update_jobs
          (id, org_id, user_id, report_type, period_start, period_end, status, run_after)
        VALUES
          ($1, $2, $3, $4, $5, $6, 'queued', $7)
        ON CONFLICT (org_id, user_id, report_type, period_start)
        DO UPDATE SET
          status = CASE
            WHEN report_update_jobs.status = 'running' THEN report_update_jobs.status
            WHEN now() >= report_update_jobs.period_end THEN 'skipped_expired'
            ELSE 'queued'
          END,
          run_after = LEAST(report_update_jobs.run_after, excluded.run_after),
          error = NULL
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(org_id)
    .bind(user_id)
    .bind(report_type.as_str())
    .bind(period_start)
    .bind(period_end)
    .bind(run_after)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn enqueue_daily_for_log_entry(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    window_start_utc: DateTime<Utc>,
) -> anyhow::Result<()> {
    let tz = report_periods::get_user_tz(pool, org_id, user_id).await;
    let p = report_periods::period_bounds_daily(window_start_utc, tz);
    if report_periods::is_expired(Utc::now(), &p) {
        return Ok(());
    }
    enqueue_job(
        pool,
        org_id,
        user_id,
        ReportType::Daily,
        p.start_utc,
        p.end_utc,
        Utc::now(),
    )
    .await
}

pub async fn cleanup_expired_queued(pool: &PgPool) -> anyhow::Result<u64> {
    let res = sqlx::query(
        r#"
        UPDATE report_update_jobs
        SET status = 'skipped_expired', finished_at = now()
        WHERE status = 'queued'
          AND now() >= period_end
        "#,
    )
    .execute(pool)
    .await?;
    Ok(res.rows_affected())
}

pub async fn claim_next_job(pool: &PgPool) -> anyhow::Result<Option<ReportJob>> {
    let mut tx = pool.begin().await?;

    let row = sqlx::query(
        r#"
        SELECT id, org_id, user_id, report_type, period_start, period_end, status, error, run_after, created_at
        FROM report_update_jobs
        WHERE status = 'queued'
          AND run_after <= now()
        ORDER BY
          CASE report_type
            WHEN 'daily' THEN 1
            WHEN 'weekly' THEN 2
            WHEN 'monthly' THEN 3
            WHEN 'quarterly' THEN 4
            WHEN 'yearly' THEN 5
            ELSE 99
          END ASC,
          period_start ASC,
          created_at ASC
        FOR UPDATE SKIP LOCKED
        LIMIT 1
        "#,
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(row) = row else {
        tx.commit().await?;
        return Ok(None);
    };

    let id: Uuid = row.try_get("id")?;
    let period_end: DateTime<Utc> = row.try_get("period_end")?;
    if Utc::now() >= period_end {
        sqlx::query(
            r#"
            UPDATE report_update_jobs
            SET status = 'skipped_expired', finished_at = now()
            WHERE id = $1
            "#,
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(None);
    }

    sqlx::query(
        r#"
        UPDATE report_update_jobs
        SET status = 'running', started_at = now()
        WHERE id = $1
        "#,
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let report_type_s: String = row.try_get("report_type")?;
    let report_type = ReportType::parse(&report_type_s)
        .ok_or_else(|| anyhow::anyhow!("bad report_type {}", report_type_s))?;

    Ok(Some(ReportJob {
        id,
        org_id: row.try_get("org_id")?,
        user_id: row.try_get("user_id")?,
        report_type,
        period_start: row.try_get("period_start")?,
        period_end,
        status: row.try_get("status")?,
        error: row.try_get("error")?,
        run_after: row.try_get("run_after")?,
        created_at: row.try_get("created_at")?,
    }))
}

pub async fn mark_job_succeeded(pool: &PgPool, job_id: Uuid) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        UPDATE report_update_jobs
        SET status = 'succeeded', error = NULL, finished_at = now()
        WHERE id = $1
        "#,
    )
    .bind(job_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn mark_job_failed(pool: &PgPool, job_id: Uuid, error: &str) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        UPDATE report_update_jobs
        SET status = 'failed', error = $2, finished_at = now()
        WHERE id = $1
        "#,
    )
    .bind(job_id)
    .bind(error)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn mark_job_skipped_expired(pool: &PgPool, job_id: Uuid) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        UPDATE report_update_jobs
        SET status = 'skipped_expired', finished_at = now()
        WHERE id = $1
        "#,
    )
    .bind(job_id)
    .execute(pool)
    .await?;
    Ok(())
}
