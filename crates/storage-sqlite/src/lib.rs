use std::{path::PathBuf, sync::Arc};

use anyhow::Context;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use collector_core::{
    ActivityContext, CollectorStatus, EventSink, KeyEvent, ScreenshotEvent, TypingSegment,
};
use sha2::{Digest, Sha256};
use sqlx::{migrate::Migrator, sqlite::SqliteConnectOptions, Pool, Sqlite};
use tracing::warn;
use uuid::Uuid;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

#[derive(Clone)]
pub struct SqliteEventSink {
    pool: Pool<Sqlite>,
    screenshots_dir: Arc<PathBuf>,
}

impl SqliteEventSink {
    pub async fn connect(db_path: &PathBuf, screenshots_dir: PathBuf) -> anyhow::Result<Self> {
        if let Some(parent) = db_path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .with_context(|| format!("failed to create parent directory {}", parent.display()))?;
        }
        tokio::fs::create_dir_all(&screenshots_dir).await.with_context(|| {
            format!(
                "failed to create screenshots directory {}",
                screenshots_dir.display()
            )
        })?;

        let options = SqliteConnectOptions::new()
            .filename(db_path)
            .create_if_missing(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal);
        let pool = Pool::connect_with(options).await?;
        MIGRATOR.run(&pool).await?;

        Ok(Self {
            pool,
            screenshots_dir: Arc::new(screenshots_dir),
        })
    }

    pub fn pool(&self) -> &Pool<Sqlite> {
        &self.pool
    }

    pub fn screenshots_dir(&self) -> &PathBuf {
        &self.screenshots_dir
    }

    async fn write_dead_letter<T: serde::Serialize>(
        &self,
        kind: &str,
        payload: &T,
        error: &str,
    ) -> anyhow::Result<()> {
        let payload_json = serde_json::to_string(payload)?;
        sqlx::query(
            r#"
            INSERT INTO dead_letters (id, ts, kind, payload_json, error)
            VALUES (?1, ?2, ?3, ?4, ?5)
            "#,
        )
        .bind(Uuid::new_v4().to_string())
        .bind(Utc::now().to_rfc3339())
        .bind(kind)
        .bind(payload_json)
        .bind(error)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn persist_screenshot_blob(&self, event: &ScreenshotEvent, bytes: &[u8]) -> anyhow::Result<(String, String)> {
        let file_name = format!("{}.jpg", event.id);
        let path = self.screenshots_dir.join(file_name);
        tokio::fs::write(&path, bytes).await?;

        let mut hasher = Sha256::new();
        hasher.update(bytes);
        let hash = format!("{:x}", hasher.finalize());

        Ok((path.to_string_lossy().to_string(), hash))
    }

    // -----------------
    // Reporter helpers
    // -----------------

    pub async fn get_or_init_next_window_start(
        &self,
        default_next_window_start: DateTime<Utc>,
    ) -> anyhow::Result<DateTime<Utc>> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT next_window_start FROM report_state WHERE id = 1")
                .fetch_optional(&self.pool)
                .await?;
        if let Some((v,)) = row {
            return Ok(DateTime::parse_from_rfc3339(&v)?.with_timezone(&Utc));
        }

        let v = default_next_window_start.to_rfc3339();
        sqlx::query(
            r#"
            INSERT INTO report_state (id, next_window_start, updated_at)
            VALUES (1, ?1, ?2)
            ON CONFLICT(id) DO UPDATE SET
              next_window_start = excluded.next_window_start,
              updated_at = excluded.updated_at
            "#,
        )
        .bind(&v)
        .bind(Utc::now().to_rfc3339())
        .execute(&self.pool)
        .await?;
        Ok(default_next_window_start)
    }

    pub async fn set_next_window_start(&self, next: DateTime<Utc>) -> anyhow::Result<()> {
        sqlx::query(
            r#"
            INSERT INTO report_state (id, next_window_start, updated_at)
            VALUES (1, ?1, ?2)
            ON CONFLICT(id) DO UPDATE SET
              next_window_start = excluded.next_window_start,
              updated_at = excluded.updated_at
            "#,
        )
        .bind(next.to_rfc3339())
        .bind(Utc::now().to_rfc3339())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn upsert_report_window(
        &self,
        window_start: DateTime<Utc>,
        window_end: DateTime<Utc>,
        job_id: Option<&str>,
        status: &str,
        last_error: Option<&str>,
    ) -> anyhow::Result<()> {
        sqlx::query(
            r#"
            INSERT INTO report_windows (window_start, window_end, job_id, status, last_error, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(window_start) DO UPDATE SET
              window_end = excluded.window_end,
              job_id = excluded.job_id,
              status = excluded.status,
              last_error = excluded.last_error,
              updated_at = excluded.updated_at
            "#,
        )
        .bind(window_start.to_rfc3339())
        .bind(window_end.to_rfc3339())
        .bind(job_id)
        .bind(status)
        .bind(last_error)
        .bind(Utc::now().to_rfc3339())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_screenshot_paths_in_window(
        &self,
        window_start: DateTime<Utc>,
        window_end: DateTime<Utc>,
    ) -> anyhow::Result<Vec<PathBuf>> {
        let start = window_start.to_rfc3339();
        let end = window_end.to_rfc3339();
        let rows: Vec<(String,)> =
            sqlx::query_as("SELECT image_path FROM screenshots WHERE ts >= ?1 AND ts < ?2")
                .bind(&start)
                .bind(&end)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows.into_iter().map(|(p,)| PathBuf::from(p)).collect())
    }

    pub async fn list_screenshots_for_zip(
        &self,
        window_start: DateTime<Utc>,
        window_end: DateTime<Utc>,
    ) -> anyhow::Result<Vec<(String, PathBuf)>> {
        let start = window_start.to_rfc3339();
        let end = window_end.to_rfc3339();
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT id, image_path FROM screenshots WHERE ts >= ?1 AND ts < ?2 ORDER BY ts ASC")
                .bind(&start)
                .bind(&end)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows
            .into_iter()
            .map(|(id, p)| (id, PathBuf::from(p)))
            .collect())
    }

    pub async fn delete_window_rows(
        &self,
        window_start: DateTime<Utc>,
        window_end: DateTime<Utc>,
    ) -> anyhow::Result<(u64, u64, u64, u64)> {
        let start = window_start.to_rfc3339();
        let end = window_end.to_rfc3339();

        let keys = sqlx::query("DELETE FROM key_events WHERE ts >= ?1 AND ts < ?2")
            .bind(&start)
            .bind(&end)
            .execute(&self.pool)
            .await?
            .rows_affected();

        let shots = sqlx::query("DELETE FROM screenshots WHERE ts >= ?1 AND ts < ?2")
            .bind(&start)
            .bind(&end)
            .execute(&self.pool)
            .await?
            .rows_affected();

        let ctxs = sqlx::query("DELETE FROM contexts WHERE ts >= ?1 AND ts < ?2")
            .bind(&start)
            .bind(&end)
            .execute(&self.pool)
            .await?
            .rows_affected();

        // Conservative typing deletion: remove only segments fully contained in the window.
        let segs = sqlx::query(
            "DELETE FROM typing_segments WHERE started_at >= ?1 AND started_at < ?2 AND ended_at IS NOT NULL AND ended_at < ?2",
        )
        .bind(&start)
        .bind(&end)
        .execute(&self.pool)
        .await?
        .rows_affected();

        Ok((keys, shots, ctxs, segs))
    }
}

#[async_trait]
impl EventSink for SqliteEventSink {
    async fn write_context(&self, context: ActivityContext) -> anyhow::Result<()> {
        sqlx::query(
            r#"
            INSERT INTO contexts (id, ts, bundle_id, app_name, window_title, display_id)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            "#,
        )
        .bind(context.id.to_string())
        .bind(context.ts.to_rfc3339())
        .bind(context.bundle_id)
        .bind(context.app_name)
        .bind(context.window_title)
        .bind(context.display_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn write_screenshot(&self, mut event: ScreenshotEvent, bytes: Vec<u8>) -> anyhow::Result<()> {
        let (path, hash) = match self.persist_screenshot_blob(&event, &bytes).await {
            Ok(v) => v,
            Err(err) => {
                let msg = err.to_string();
                self.write_dead_letter("screenshot_blob", &event, &msg).await?;
                return Err(err);
            }
        };

        event.image_path = path;
        event.sha256 = hash;

        let id = event.id.to_string();
        let ts = event.ts.to_rfc3339();
        let image_path = event.image_path.clone();
        let sha256 = event.sha256.clone();
        let context_ref = event.context_ref.to_string();
        let bundle_id = event.bundle_id.clone();
        let app_name = event.app_name.clone();
        let window_title = event.window_title.clone();
        if let Err(err) = sqlx::query(
            r#"
            INSERT INTO screenshots (id, ts, display_id, image_path, sha256, width, height, bytes, context_ref, bundle_id, app_name, window_title)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
            "#,
        )
        .bind(id)
        .bind(ts)
        .bind(event.display_id)
        .bind(image_path)
        .bind(sha256)
        .bind(event.width)
        .bind(event.height)
        .bind(event.bytes)
        .bind(context_ref)
        .bind(bundle_id)
        .bind(app_name)
        .bind(window_title)
        .execute(&self.pool)
        .await
        {
            let msg = err.to_string();
            self.write_dead_letter("screenshot_event", &event, &msg).await?;
            return Err(err.into());
        }

        Ok(())
    }

    async fn write_typing_segment(&self, event: TypingSegment) -> anyhow::Result<()> {
        let id = event.id.to_string();
        let started_at = event.started_at.to_rfc3339();
        let ended_at = event.ended_at.map(|x| x.to_rfc3339());
        let context_ref = event.context_ref.to_string();
        let close_reason = event.close_reason.clone();
        let bundle_id = event.bundle_id.clone();
        let app_name = event.app_name.clone();
        let window_title = event.window_title.clone();
        if let Err(err) = sqlx::query(
            r#"
            INSERT INTO typing_segments (id, started_at, ended_at, context_ref, key_count, close_reason, bundle_id, app_name, window_title)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            ON CONFLICT(id) DO UPDATE SET
              ended_at = excluded.ended_at,
              key_count = excluded.key_count,
              close_reason = excluded.close_reason,
              bundle_id = excluded.bundle_id,
              app_name = excluded.app_name,
              window_title = excluded.window_title
            "#,
        )
        .bind(id)
        .bind(started_at)
        .bind(ended_at)
        .bind(context_ref)
        .bind(event.key_count)
        .bind(close_reason)
        .bind(bundle_id)
        .bind(app_name)
        .bind(window_title)
        .execute(&self.pool)
        .await
        {
            let msg = err.to_string();
            self.write_dead_letter("typing_segment", &event, &msg).await?;
            return Err(err.into());
        }
        Ok(())
    }

    async fn write_key_event(&self, event: KeyEvent) -> anyhow::Result<()> {
        let id = event.id.to_string();
        let segment_id = event.segment_id.to_string();
        let ts = event.ts.to_rfc3339();
        let text_repr = event.text_repr.clone();
        if let Err(err) = sqlx::query(
            r#"
            INSERT INTO key_events (id, segment_id, ts, key_code, modifiers, text_repr, is_repeat, redacted)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            "#,
        )
        .bind(id)
        .bind(segment_id)
        .bind(ts)
        .bind(event.key_code as i64)
        .bind(event.modifiers as i64)
        .bind(text_repr)
        .bind(event.is_repeat as i64)
        .bind(event.redacted as i64)
        .execute(&self.pool)
        .await
        {
            let msg = err.to_string();
            self.write_dead_letter("key_event", &event, &msg).await?;
            return Err(err.into());
        }
        Ok(())
    }

    async fn update_collector_status(&self, status: CollectorStatus) -> anyhow::Result<()> {
        sqlx::query(
            r#"
            INSERT INTO collector_state (id, running, paused_reason, last_capture_at, queue_depth, dropped_events, updated_at)
            VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(id) DO UPDATE SET
              running = excluded.running,
              paused_reason = excluded.paused_reason,
              last_capture_at = excluded.last_capture_at,
              queue_depth = excluded.queue_depth,
              dropped_events = excluded.dropped_events,
              updated_at = excluded.updated_at
            "#,
        )
        .bind(status.running as i64)
        .bind(status.paused_reason.map(|x| format!("{x:?}")))
        .bind(status.last_capture_at.map(|x| x.to_rfc3339()))
        .bind(status.queue_depth as i64)
        .bind(status.dropped_events as i64)
        .bind(Utc::now().to_rfc3339())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn close_orphan_segments(&self, ended_at: DateTime<Utc>) -> anyhow::Result<()> {
        let result = sqlx::query(
            r#"
            UPDATE typing_segments
            SET ended_at = ?1,
                close_reason = 'ungraceful_shutdown'
            WHERE ended_at IS NULL
            "#,
        )
        .bind(ended_at.to_rfc3339())
        .execute(&self.pool)
        .await;

        match result {
            Ok(done) => {
                if done.rows_affected() > 0 {
                    warn!("closed {} orphaned typing segments", done.rows_affected());
                }
                Ok(())
            }
            Err(err) => {
                self.write_dead_letter("orphan_close", &ended_at.to_rfc3339(), &err.to_string())
                    .await?;
                Err(err.into())
            }
        }
    }

    async fn purge_older_than(&self, cutoff: DateTime<Utc>) -> anyhow::Result<()> {
        let cutoff = cutoff.to_rfc3339();

        for query in [
            "DELETE FROM key_events WHERE ts < ?1",
            "DELETE FROM typing_segments WHERE started_at < ?1",
            "DELETE FROM screenshots WHERE ts < ?1",
            "DELETE FROM contexts WHERE ts < ?1",
        ] {
            sqlx::query(query).bind(&cutoff).execute(&self.pool).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, Utc};
    use collector_core::{ActivityContext, EventSink};

    use super::SqliteEventSink;

    #[tokio::test]
    async fn context_insert_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("collector-{}.db", rand::random::<u64>()));
        let shots = std::env::temp_dir().join(format!("collector-shots-{}", rand::random::<u64>()));
        let sink = SqliteEventSink::connect(&tmp, shots).await.expect("db should initialize");

        sink.write_context(ActivityContext {
            id: uuid::Uuid::new_v4(),
            ts: Utc::now(),
            bundle_id: "com.example".to_string(),
            app_name: "Example".to_string(),
            window_title: Some("T".to_string()),
            display_id: 1,
        })
        .await
        .expect("context should be inserted");

        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM contexts")
            .fetch_one(sink.pool())
            .await
            .expect("count should return");
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn retention_purge_deletes_old_rows() {
        let tmp = std::env::temp_dir().join(format!("collector-{}.db", rand::random::<u64>()));
        let shots = std::env::temp_dir().join(format!("collector-shots-{}", rand::random::<u64>()));
        let sink = SqliteEventSink::connect(&tmp, shots).await.expect("db should initialize");

        sqlx::query(
            "INSERT INTO contexts (id, ts, bundle_id, app_name, window_title, display_id) VALUES (?1, ?2, 'b', 'a', NULL, 1)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind((Utc::now() - Duration::days(45)).to_rfc3339())
        .execute(sink.pool())
        .await
        .expect("insert should work");

        sink.purge_older_than(Utc::now() - Duration::days(30))
            .await
            .expect("purge should run");

        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM contexts")
            .fetch_one(sink.pool())
            .await
            .expect("count should return");
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn delete_window_rows_is_end_exclusive() {
        let tmp = std::env::temp_dir().join(format!("collector-{}.db", rand::random::<u64>()));
        let shots = std::env::temp_dir().join(format!("collector-shots-{}", rand::random::<u64>()));
        let sink = SqliteEventSink::connect(&tmp, shots).await.expect("db should initialize");

        let window_start = Utc::now();
        let window_end = window_start + Duration::minutes(15);

        // Insert two contexts: one inside window, one exactly at end.
        sqlx::query(
            "INSERT INTO contexts (id, ts, bundle_id, app_name, window_title, display_id) VALUES (?1, ?2, 'b', 'a', NULL, 1)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind((window_start + Duration::seconds(1)).to_rfc3339())
        .execute(sink.pool())
        .await
        .expect("insert should work");

        sqlx::query(
            "INSERT INTO contexts (id, ts, bundle_id, app_name, window_title, display_id) VALUES (?1, ?2, 'b', 'a', NULL, 1)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(window_end.to_rfc3339())
        .execute(sink.pool())
        .await
        .expect("insert should work");

        let (_keys, _shots, ctxs, _segs) = sink
            .delete_window_rows(window_start, window_end)
            .await
            .expect("delete should succeed");
        assert_eq!(ctxs, 1);

        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM contexts")
            .fetch_one(sink.pool())
            .await
            .expect("count should return");
        assert_eq!(count, 1);
    }
}
