use anyhow::Context;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{Pool, Sqlite};

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ExportRecord {
    Context {
        id: String,
        ts: String,
        bundle_id: String,
        app_name: String,
        window_title: Option<String>,
        display_id: i64,
    },
    Screenshot {
        id: String,
        ts: String,
        display_id: i64,
        image_path: String,
        sha256: String,
        width: i64,
        height: i64,
        bytes: i64,
        context_ref: String,
        bundle_id: String,
        app_name: String,
        window_title: Option<String>,
    },
    TypingSegment {
        id: String,
        started_at: String,
        ended_at: Option<String>,
        context_ref: String,
        key_count: i64,
        close_reason: Option<String>,
        bundle_id: String,
        app_name: String,
        window_title: Option<String>,
    },
    KeyEvent {
        id: String,
        segment_id: String,
        ts: String,
        key_code: i64,
        modifiers: i64,
        text_repr: Option<String>,
        is_repeat: bool,
        redacted: bool,
    },
}

pub async fn export_jsonl(
    pool: &Pool<Sqlite>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    output_path: &std::path::Path,
) -> anyhow::Result<u64> {
    let from = from.to_rfc3339();
    let to = to.to_rfc3339();
    let mut count = 0_u64;

    let file = tokio::fs::File::create(output_path)
        .await
        .with_context(|| format!("failed to create output file {}", output_path.display()))?;
    let mut writer = tokio::io::BufWriter::new(file);

    // Half-open window: [from, to)
    let contexts = sqlx::query_as::<_, (String, String, String, String, Option<String>, i64)>(
        "SELECT id, ts, bundle_id, app_name, window_title, display_id FROM contexts WHERE ts >= ?1 AND ts < ?2 ORDER BY ts ASC",
    )
    .bind(&from)
    .bind(&to)
    .fetch_all(pool)
    .await?;
    for row in contexts {
        write_record(
            &mut writer,
            &ExportRecord::Context {
                id: row.0,
                ts: row.1,
                bundle_id: row.2,
                app_name: row.3,
                window_title: row.4,
                display_id: row.5,
            },
        )
        .await?;
        count += 1;
    }

    let screenshots = sqlx::query_as::<_, (String, String, i64, String, String, i64, i64, i64, String, String, String, Option<String>)>(
        "SELECT id, ts, display_id, image_path, sha256, width, height, bytes, context_ref, bundle_id, app_name, window_title FROM screenshots WHERE ts >= ?1 AND ts < ?2 ORDER BY ts ASC",
    )
    .bind(&from)
    .bind(&to)
    .fetch_all(pool)
    .await?;
    for row in screenshots {
        write_record(
            &mut writer,
            &ExportRecord::Screenshot {
                id: row.0,
                ts: row.1,
                display_id: row.2,
                image_path: row.3,
                sha256: row.4,
                width: row.5,
                height: row.6,
                bytes: row.7,
                context_ref: row.8,
                bundle_id: row.9,
                app_name: row.10,
                window_title: row.11,
            },
        )
        .await?;
        count += 1;
    }

    // Include segments that overlap the window so the backend can compute per-window key counts
    // even when a segment began before `from`.
    let segments = sqlx::query_as::<_, (String, String, Option<String>, String, i64, Option<String>, String, String, Option<String>)>(
        "SELECT id, started_at, ended_at, context_ref, key_count, close_reason, bundle_id, app_name, window_title \
         FROM typing_segments \
         WHERE started_at < ?2 AND (ended_at IS NULL OR ended_at >= ?1) \
         ORDER BY started_at ASC",
    )
    .bind(&from)
    .bind(&to)
    .fetch_all(pool)
    .await?;
    for row in segments {
        write_record(
            &mut writer,
            &ExportRecord::TypingSegment {
                id: row.0,
                started_at: row.1,
                ended_at: row.2,
                context_ref: row.3,
                key_count: row.4,
                close_reason: row.5,
                bundle_id: row.6,
                app_name: row.7,
                window_title: row.8,
            },
        )
        .await?;
        count += 1;
    }

    let keys = sqlx::query_as::<_, (String, String, String, i64, i64, Option<String>, i64, i64)>(
        "SELECT id, segment_id, ts, key_code, modifiers, text_repr, is_repeat, redacted FROM key_events WHERE ts >= ?1 AND ts < ?2 ORDER BY ts ASC",
    )
    .bind(&from)
    .bind(&to)
    .fetch_all(pool)
    .await?;
    for row in keys {
        write_record(
            &mut writer,
            &ExportRecord::KeyEvent {
                id: row.0,
                segment_id: row.1,
                ts: row.2,
                key_code: row.3,
                modifiers: row.4,
                text_repr: row.5,
                is_repeat: row.6 != 0,
                redacted: row.7 != 0,
            },
        )
        .await?;
        count += 1;
    }

    tokio::io::AsyncWriteExt::flush(&mut writer).await?;
    Ok(count)
}

async fn write_record<W: tokio::io::AsyncWrite + Unpin>(
    writer: &mut W,
    record: &ExportRecord,
) -> anyhow::Result<()> {
    let line = serde_json::to_string(record)?;
    tokio::io::AsyncWriteExt::write_all(writer, line.as_bytes()).await?;
    tokio::io::AsyncWriteExt::write_all(writer, b"\n").await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, Utc};
    use collector_core::{ActivityContext, EventSink};
    use storage_sqlite::SqliteEventSink;

    use crate::export_jsonl;

    #[tokio::test]
    async fn export_produces_lines() {
        let tmp = std::env::temp_dir().join(format!("collector-export-{}.db", rand::random::<u64>()));
        let shots = std::env::temp_dir().join(format!("collector-export-shots-{}", rand::random::<u64>()));
        let sink = SqliteEventSink::connect(&tmp, shots).await.expect("db should initialize");

        sink.write_context(ActivityContext {
            id: uuid::Uuid::new_v4(),
            ts: Utc::now(),
            bundle_id: "com.example".to_string(),
            app_name: "App".to_string(),
            window_title: Some("Win".to_string()),
            display_id: 1,
        })
        .await
        .expect("context should insert");

        let out = std::env::temp_dir().join(format!("collector-export-{}.jsonl", rand::random::<u64>()));
        let rows = export_jsonl(
            sink.pool(),
            Utc::now() - Duration::minutes(5),
            Utc::now() + Duration::minutes(5),
            &out,
        )
        .await
        .expect("export should succeed");

        assert!(rows >= 1);
        let body = tokio::fs::read_to_string(&out).await.expect("file should exist");
        assert!(!body.trim().is_empty());
    }

    #[tokio::test]
    async fn export_is_end_exclusive() {
        let tmp = std::env::temp_dir().join(format!("collector-export-{}.db", rand::random::<u64>()));
        let shots = std::env::temp_dir().join(format!("collector-export-shots-{}", rand::random::<u64>()));
        let sink = SqliteEventSink::connect(&tmp, shots).await.expect("db should initialize");

        let from = Utc::now();
        let to = from + Duration::minutes(15);

        sink.write_context(ActivityContext {
            id: uuid::Uuid::new_v4(),
            ts: from + Duration::seconds(1),
            bundle_id: "com.example".to_string(),
            app_name: "App".to_string(),
            window_title: None,
            display_id: 1,
        })
        .await
        .expect("context should insert");

        sink.write_context(ActivityContext {
            id: uuid::Uuid::new_v4(),
            ts: to, // exactly at end, should be excluded
            bundle_id: "com.example".to_string(),
            app_name: "App".to_string(),
            window_title: None,
            display_id: 1,
        })
        .await
        .expect("context should insert");

        let out = std::env::temp_dir().join(format!("collector-export-{}.jsonl", rand::random::<u64>()));
        let rows = export_jsonl(sink.pool(), from, to, &out)
            .await
            .expect("export should succeed");

        // Only the in-window context should be exported.
        assert_eq!(rows, 1);
    }
}
