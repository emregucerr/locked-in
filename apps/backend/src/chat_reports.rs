use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
pub struct ChatReport {
    pub id: Uuid,
    pub org_id: String,
    pub user_id: String,
    pub title: String,
    pub code: String,
    pub duration: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub async fn insert(
    pool: &PgPool,
    id: Uuid,
    org_id: &str,
    user_id: &str,
    title: &str,
    code: &str,
    duration: &Value,
) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        INSERT INTO chat_reports (id, org_id, user_id, title, code, duration)
        VALUES ($1, $2, $3, $4, $5, $6)
        "#,
    )
    .bind(id)
    .bind(org_id)
    .bind(user_id)
    .bind(title)
    .bind(code)
    .bind(duration)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update_code(pool: &PgPool, id: Uuid, code: &str) -> anyhow::Result<bool> {
    let result = sqlx::query(
        r#"
        UPDATE chat_reports SET code = $2, updated_at = now() WHERE id = $1
        "#,
    )
    .bind(id)
    .bind(code)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn list_for_user(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    limit: i64,
) -> anyhow::Result<Vec<ChatReport>> {
    let rows = sqlx::query_as::<_, (Uuid, String, String, String, String, Value, DateTime<Utc>, DateTime<Utc>)>(
        r#"
        SELECT id, org_id, user_id, title, code, duration, created_at, updated_at
        FROM chat_reports
        WHERE org_id = $1 AND user_id = $2
        ORDER BY created_at DESC
        LIMIT $3
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|(id, org_id, user_id, title, code, duration, created_at, updated_at)| ChatReport {
            id,
            org_id,
            user_id,
            title,
            code,
            duration,
            created_at,
            updated_at,
        })
        .collect())
}

pub async fn get_by_id(pool: &PgPool, id: Uuid, org_id: &str) -> anyhow::Result<Option<ChatReport>> {
    let row = sqlx::query_as::<_, (Uuid, String, String, String, String, Value, DateTime<Utc>, DateTime<Utc>)>(
        r#"
        SELECT id, org_id, user_id, title, code, duration, created_at, updated_at
        FROM chat_reports
        WHERE id = $1 AND org_id = $2
        "#,
    )
    .bind(id)
    .bind(org_id)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|(id, org_id, user_id, title, code, duration, created_at, updated_at)| ChatReport {
        id,
        org_id,
        user_id,
        title,
        code,
        duration,
        created_at,
        updated_at,
    }))
}

pub async fn delete(pool: &PgPool, id: Uuid, org_id: &str) -> anyhow::Result<bool> {
    let result = sqlx::query(
        r#"DELETE FROM chat_reports WHERE id = $1 AND org_id = $2"#,
    )
    .bind(id)
    .bind(org_id)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}
