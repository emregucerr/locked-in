use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};

use chrono::Utc;
use locked_in_backend::{
    config::AppConfig,
    db, jobs, openrouter,
    structured_reports::{fallback_log_analysis, parse_log_analysis_xml},
    timeline, uploads,
};
use sqlx::PgPool;
use sqlx::Row;
use tracing::{error, info, warn};
use uuid::Uuid;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let cfg = AppConfig::from_env()?;
    let pool = db::connect_and_migrate(&cfg.database_url).await?;

    tokio::fs::create_dir_all(&cfg.uploads_dir).await?;

    let disable_llm = std::env::var("WORKER_DISABLE_LLM")
        .ok()
        .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes" | "YES" | "on" | "ON"))
        .unwrap_or(false);
    let llm = if disable_llm {
        None
    } else {
        Some(openrouter::OpenRouterClient::new(cfg.openrouter.clone())?)
    };

    info!(
        "worker started poll_interval_ms={} upload_ttl_s={} llm_enabled={}",
        cfg.job_poll_interval.as_millis(),
        cfg.upload_ttl.as_secs(),
        llm.is_some()
    );

    loop {
        if let Err(err) = cleanup_expired_payloads(&pool, &cfg.uploads_dir, cfg.upload_ttl).await {
            warn!("cleanup failed: {err}");
        }

        match jobs::claim_next_job(&pool).await {
            Ok(None) => {
                tokio::time::sleep(cfg.job_poll_interval).await;
            }
            Ok(Some(job)) => {
                let job_id = job.id;
                info!("claimed job {job_id}");
                if let Err(err) = process_job(&pool, &cfg.uploads_dir, llm.as_ref(), &job).await {
                    error!("job {job_id} failed: {err}");
                    let _ = jobs::mark_job_failed(&pool, job_id, &err.to_string()).await;
                }
            }
            Err(err) => {
                warn!("failed claiming job: {err}");
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
}

async fn process_job(
    pool: &PgPool,
    uploads_root: &Path,
    llm: Option<&openrouter::OpenRouterClient>,
    job: &jobs::Job,
) -> anyhow::Result<()> {
    let upload_dir = job
        .upload_dir
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("missing upload_dir"))?;
    let upload_dir = PathBuf::from(upload_dir);

    let events_path = upload_dir.join("events.jsonl");
    let zip_path = upload_dir.join("screenshots.zip");

    let jsonl = tokio::fs::read_to_string(&events_path).await?;
    let parsed = timeline::parse_events_jsonl(&jsonl, job.window_start, job.window_end)?;
    let tl = timeline::build_timeline(job.window_start, job.window_end, parsed.clone());

    let zip_index = ZipIndex::open(&zip_path)?;

    let base_timeline_text = timeline::timeline_to_prompt_text(&tl);
    let header_text = format!(
        "Window: {} to {}\nStats: screenshots={}, total_keys={}\nTimeline (oldest to newest):\n",
        tl.window_start.to_rfc3339(),
        tl.window_end.to_rfc3339(),
        tl.screenshot_count,
        tl.total_key_count
    );

    let prompt_groups = timeline::parsed_window_to_prompt_groups(&parsed);
    let mut batch_summaries = Vec::new();

    if prompt_groups.is_empty() {
        // Fallback: no timeline items, do the previous grouped-text summarization.
        let summary = if let Some(llm) = llm {
            llm.summarize_text_only(&base_timeline_text).await?
        } else {
            base_timeline_text.clone()
        };
        batch_summaries.push(summary);
    } else {
        let max_images = llm.map(|client| client.max_images_per_request().max(1)).unwrap_or(1);
        let mut archive = zip_index.into_archive()?;

        // Convert groups into chat content chunks. Each group includes at most 1 image.
        let mut groups_content: Vec<(usize, Vec<openrouter::UserContent>)> =
            Vec::with_capacity(prompt_groups.len());

        for g in prompt_groups {
            match g {
                timeline::PromptGroup::Screenshot {
                    ts,
                    app_name,
                    window_title,
                    screenshot_id,
                } => {
                    let title = window_title
                        .as_deref()
                        .filter(|w| !w.trim().is_empty())
                        .unwrap_or("<no window title>");

                    let mut items = vec![openrouter::UserContent::Text {
                        text: format!(
                            "{} - Screenshot: {} | {}\n",
                            ts.to_rfc3339(),
                            app_name,
                            title
                        ),
                    }];

                    if let Some((idx, mime)) = archive.index.get(&screenshot_id).cloned() {
                        let bytes = archive.read_file(idx)?;
                        let url = openrouter::bytes_to_data_url(&bytes, &mime);
                        items.push(openrouter::UserContent::ImageUrl {
                            image_url: openrouter::ImageUrl { url },
                        });
                        groups_content.push((1, items));
                    } else {
                        items[0] = openrouter::UserContent::Text {
                            text: format!(
                                "{} - Screenshot: {} | {} (missing image: {})\n",
                                ts.to_rfc3339(),
                                app_name,
                                title,
                                screenshot_id
                            ),
                        };
                        groups_content.push((0, items));
                    }
                }
                timeline::PromptGroup::Typing {
                    started_at,
                    ended_at,
                    app_name,
                    window_title,
                    key_count,
                    value,
                    redacted_keys,
                } => {
                    let title = window_title
                        .as_deref()
                        .filter(|w| !w.trim().is_empty())
                        .unwrap_or("<no window title>");

                    let redacted_note = if redacted_keys > 0 {
                        format!(", redacted_keys~{}", redacted_keys)
                    } else {
                        String::new()
                    };

                    groups_content.push((
                        0,
                        vec![openrouter::UserContent::Text {
                            text: format!(
                                "{} to {} - Keyboard Type: {} | {} | keys~{}{} | value={}\n",
                                started_at.to_rfc3339(),
                                ended_at.to_rfc3339(),
                                app_name,
                                title,
                                key_count,
                                redacted_note,
                                value
                            ),
                        }],
                    ));
                }
            }
        }

        // Chunk into batches of <= max_images images.
        let mut batches: Vec<Vec<openrouter::UserContent>> = Vec::new();
        let mut cur: Vec<openrouter::UserContent> = vec![openrouter::UserContent::Text {
            text: header_text.clone(),
        }];
        let mut images_in_cur = 0_usize;

        for (group_images, group_items) in groups_content {
            if group_images > 0 && images_in_cur + group_images > max_images && images_in_cur > 0 {
                batches.push(cur);
                cur = vec![openrouter::UserContent::Text {
                    text: header_text.clone(),
                }];
                images_in_cur = 0;
            }
            images_in_cur += group_images;
            cur.extend(group_items);
        }
        if cur.len() > 1 {
            batches.push(cur);
        }

        for (i, mut content) in batches.iter().cloned().enumerate() {
            if batches.len() > 1 {
                content.insert(
                    1,
                    openrouter::UserContent::Text {
                        text: format!("(Batch {}/{})\n", i + 1, batches.len()),
                    },
                );
            }
            let partial = if let Some(llm) = llm {
                llm.summarize_with_content(content).await?
            } else {
                openrouter::content_to_text(&content)
            };
            batch_summaries.push(partial);
        }
    }

    let final_summary = if batch_summaries.len() == 1 {
        batch_summaries[0].clone()
    } else if let Some(llm) = llm {
        llm.merge_batch_summaries(&batch_summaries).await?
    } else {
        batch_summaries.join("\n")
    };

    let log_entry_id = Uuid::new_v4();
    let timeline_json = serde_json::to_value(&tl)?;
    let analysis_json = if let Some(llm) = llm {
        let xml = llm
            .chat_text(
                log_analysis_system_prompt(),
                &log_analysis_user_prompt(job, &final_summary, &timeline_json),
            )
            .await
            .unwrap_or_default();
        serde_json::to_value(
            parse_log_analysis_xml(&xml, &final_summary, &timeline_json)
                .unwrap_or_else(|_| fallback_log_analysis(&final_summary, &timeline_json)),
        )?
    } else {
        serde_json::to_value(fallback_log_analysis(&final_summary, &timeline_json))?
    };
    jobs::insert_log_entry(
        pool,
        log_entry_id,
        &job.org_id,
        &job.user_id,
        job.window_start,
        job.window_end,
        &final_summary,
        analysis_json,
        timeline_json,
        llm.map(|client| client.model()).unwrap_or("disabled"),
        1,
    )
    .await?;

    jobs::mark_job_succeeded(pool, job.id, log_entry_id).await?;

    // Best-effort: enqueue report updates. This must never fail the ingest job.
    if let Err(err) = locked_in_backend::report_jobs::enqueue_daily_for_log_entry(
        pool,
        &job.org_id,
        &job.user_id,
        job.window_start,
    )
    .await
    {
        warn!("failed enqueueing daily report job: {err}");
    }

    // Delete payload immediately on success, and mark as deleted in DB.
    uploads::delete_dir_if_exists(&upload_dir).await;
    jobs::mark_payload_deleted(pool, job.id).await?;

    // Extra safety: do not leave empty job/ dirs around.
    let _ = tokio::fs::create_dir_all(uploads_root.join("job")).await;

    info!("job {} succeeded log_entry={}", job.id, log_entry_id);
    Ok(())
}

fn log_analysis_system_prompt() -> &'static str {
    "You convert a 15-minute activity summary into XML.\n\
Return XML only in this exact shape:\n\
<analysis>\n\
  <title>...</title>\n\
  <summary>...</summary>\n\
  <productivity_score>0-100</productivity_score>\n\
  <productivity_band>distracted|low|steady|focused</productivity_band>\n\
  <distraction_flag>true|false</distraction_flag>\n\
</analysis>\n\
Keep the title short and concrete. Keep the summary to one or two sentences. Base the output only on the supplied evidence."
}

fn log_analysis_user_prompt(
    job: &jobs::Job,
    final_summary: &str,
    timeline_json: &serde_json::Value,
) -> String {
    format!(
        "Window={}..{}\nSummary:\n{}\n\nTimeline JSON:\n{}",
        job.window_start.to_rfc3339(),
        job.window_end.to_rfc3339(),
        final_summary,
        timeline_json
    )
}

async fn cleanup_expired_payloads(pool: &PgPool, uploads_root: &Path, ttl: Duration) -> anyhow::Result<()> {
    let cutoff = Utc::now() - chrono::Duration::from_std(ttl).unwrap_or_else(|_| chrono::Duration::hours(1));
    let rows = sqlx::query(
        r#"
        SELECT id, upload_dir
        FROM log_ingest_jobs
        WHERE payload_deleted = FALSE
          AND upload_dir IS NOT NULL
          AND created_at < $1
        LIMIT 200
        "#,
    )
    .bind(cutoff)
    .fetch_all(pool)
    .await?;

    for r in rows {
        let id: Uuid = r.try_get("id")?;
        let dir: String = r.try_get("upload_dir")?;
        uploads::delete_dir_if_exists(Path::new(&dir)).await;
        let _ = jobs::mark_payload_deleted(pool, id).await;
    }

    // Also delete any orphaned dirs older than ttl (best effort).
    let jobs_dir = uploads_root.join("job");
    if let Ok(mut rd) = tokio::fs::read_dir(&jobs_dir).await {
        while let Ok(Some(ent)) = rd.next_entry().await {
            if let Ok(meta) = ent.metadata().await {
                if let Ok(modified) = meta.modified() {
                    if modified.elapsed().unwrap_or_default() > ttl {
                        uploads::delete_dir_if_exists(&ent.path()).await;
                    }
                }
            }
        }
    }

    Ok(())
}

struct ZipIndex {
    zip_path: PathBuf,
    by_id: HashMap<String, (usize, String)>,
}

impl ZipIndex {
    fn open(zip_path: &Path) -> anyhow::Result<Self> {
        let f = std::fs::File::open(zip_path)?;
        let mut archive = zip::ZipArchive::new(f)?;

        let mut by_id = HashMap::new();
        for i in 0..archive.len() {
            let file = archive.by_index(i)?;
            let name = file.name().to_string();
            let base = Path::new(&name)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            if base.is_empty() {
                continue;
            }
            let (id, mime) = match split_id_ext(base) {
                Some(v) => v,
                None => continue,
            };
            // First occurrence wins.
            by_id.entry(id).or_insert((i, mime));
        }

        Ok(Self {
            zip_path: zip_path.to_path_buf(),
            by_id,
        })
    }

    fn into_archive(self) -> anyhow::Result<ZipArchiveWithIndex> {
        let f = std::fs::File::open(&self.zip_path)?;
        let archive = zip::ZipArchive::new(f)?;
        Ok(ZipArchiveWithIndex {
            archive,
            index: self.by_id,
        })
    }
}

struct ZipArchiveWithIndex {
    archive: zip::ZipArchive<std::fs::File>,
    index: HashMap<String, (usize, String)>,
}

impl ZipArchiveWithIndex {
    fn read_file(&mut self, idx: usize) -> anyhow::Result<Vec<u8>> {
        let mut f = self.archive.by_index(idx)?;
        let mut out = Vec::with_capacity(f.size() as usize);
        std::io::Read::read_to_end(&mut f, &mut out)?;
        Ok(out)
    }
}

fn split_id_ext(file_name: &str) -> Option<(String, String)> {
    // Expect "<uuid>.<ext>" where ext indicates mime.
    let (stem, ext) = file_name.rsplit_once('.')?;
    let ext_l = ext.to_ascii_lowercase();
    let mime = match ext_l.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        _ => return None,
    };

    // Don't try to validate UUID shape here; we just use it as an id key.
    Some((stem.to_string(), mime.to_string()))
}
