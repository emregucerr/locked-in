use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{PgPool, Row};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            JobStatus::Queued => "queued",
            JobStatus::Running => "running",
            JobStatus::Succeeded => "succeeded",
            JobStatus::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Job {
    pub id: Uuid,
    pub org_id: String,
    pub user_id: String,
    pub window_start: DateTime<Utc>,
    pub window_end: DateTime<Utc>,
    pub status: JobStatus,
    pub error: Option<String>,
    pub upload_dir: Option<String>,
    pub payload_deleted: bool,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub log_entry_id: Option<Uuid>,
}

#[derive(Debug, Serialize)]
pub struct JobStatusResponse {
    pub job_id: String,
    pub status: String,
    pub error: Option<String>,
    pub log_entry_id: Option<String>,
}

pub async fn insert_job(
    pool: &PgPool,
    id: Uuid,
    org_id: &str,
    user_id: &str,
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
    upload_dir: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        INSERT INTO log_ingest_jobs
          (id, org_id, user_id, window_start, window_end, status, upload_dir)
        VALUES
          ($1, $2, $3, $4, $5, 'queued', $6)
        "#,
    )
    .bind(id)
    .bind(org_id)
    .bind(user_id)
    .bind(window_start)
    .bind(window_end)
    .bind(upload_dir)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_job(pool: &PgPool, job_id: Uuid) -> anyhow::Result<Option<Job>> {
    let row = sqlx::query(
        r#"
        SELECT id, org_id, user_id, window_start, window_end, status, error, upload_dir, payload_deleted,
               created_at, started_at, finished_at, log_entry_id
        FROM log_ingest_jobs
        WHERE id = $1
        "#,
    )
    .bind(job_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else { return Ok(None) };
    Ok(Some(job_from_row(&row)?))
}

pub async fn claim_next_job(pool: &PgPool) -> anyhow::Result<Option<Job>> {
    let mut tx = pool.begin().await?;

    // Claim the oldest queued job.
    let row = sqlx::query(
        r#"
        SELECT id, org_id, user_id, window_start, window_end, status, error, upload_dir, payload_deleted,
               created_at, started_at, finished_at, log_entry_id
        FROM log_ingest_jobs
        WHERE status = 'queued'
        ORDER BY created_at ASC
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

    let job_id: Uuid = row.try_get("id")?;
    sqlx::query(
        r#"
        UPDATE log_ingest_jobs
        SET status = 'running', started_at = now()
        WHERE id = $1
        "#,
    )
    .bind(job_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(Some(job_from_row(&row)?))
}

pub async fn mark_job_failed(pool: &PgPool, job_id: Uuid, error: &str) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        UPDATE log_ingest_jobs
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

pub async fn mark_payload_deleted(pool: &PgPool, job_id: Uuid) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        UPDATE log_ingest_jobs
        SET payload_deleted = TRUE, upload_dir = NULL
        WHERE id = $1
        "#,
    )
    .bind(job_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn insert_log_entry(
    pool: &PgPool,
    id: Uuid,
    org_id: &str,
    user_id: &str,
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
    summary: &str,
    analysis_json: serde_json::Value,
    timeline_json: serde_json::Value,
    model: &str,
    prompt_version: i32,
) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        INSERT INTO log_entries
          (id, org_id, user_id, window_start, window_end, summary, analysis_json, timeline_json, model, prompt_version)
        VALUES
          ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        "#,
    )
    .bind(id)
    .bind(org_id)
    .bind(user_id)
    .bind(window_start)
    .bind(window_end)
    .bind(summary)
    .bind(analysis_json)
    .bind(timeline_json)
    .bind(model)
    .bind(prompt_version)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn mark_job_succeeded(pool: &PgPool, job_id: Uuid, log_entry_id: Uuid) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        UPDATE log_ingest_jobs
        SET status = 'succeeded', log_entry_id = $2, finished_at = now()
        WHERE id = $1
        "#,
    )
    .bind(job_id)
    .bind(log_entry_id)
    .execute(pool)
    .await?;
    Ok(())
}

fn job_from_row(row: &sqlx::postgres::PgRow) -> anyhow::Result<Job> {
    let status_s: String = row.try_get("status")?;
    let status = JobStatus::parse(&status_s).ok_or_else(|| anyhow::anyhow!("bad status {status_s}"))?;

    Ok(Job {
        id: row.try_get("id")?,
        org_id: row.try_get("org_id")?,
        user_id: row.try_get("user_id")?,
        window_start: row.try_get("window_start")?,
        window_end: row.try_get("window_end")?,
        status,
        error: row.try_get("error")?,
        upload_dir: row.try_get("upload_dir")?,
        payload_deleted: row.try_get("payload_deleted")?,
        created_at: row.try_get("created_at")?,
        started_at: row.try_get("started_at")?,
        finished_at: row.try_get("finished_at")?,
        log_entry_id: row.try_get("log_entry_id")?,
    })
}
