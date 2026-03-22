use std::time::Duration;

use locked_in_backend::{config::AppConfig, db, openrouter, report_jobs, reports};
use tracing::{error, info, warn};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let cfg = AppConfig::from_env()?;
    let pool = db::connect_and_migrate(&cfg.database_url).await?;

    // Report worker uses a dedicated model (defaults to moonshotai/kimi-k2.5) to avoid
    // affecting ingestion summaries.
    let mut llm_cfg = cfg.openrouter.clone();
    llm_cfg.model = std::env::var("REPORT_OPENROUTER_MODEL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "moonshotai/kimi-k2.5".to_string());
    if let Ok(v) = std::env::var("REPORT_OPENROUTER_TITLE") {
        if !v.trim().is_empty() {
            llm_cfg.title = v.trim().to_string();
        }
    }

    let disable_llm = std::env::var("REPORT_DISABLE_LLM")
        .ok()
        .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes" | "YES" | "on" | "ON"))
        .unwrap_or(false);

    let llm: Box<dyn reports::ReportLlm> = if disable_llm {
        Box::new(reports::DisabledLlm)
    } else {
        Box::new(openrouter::OpenRouterClient::new(llm_cfg)?)
    };

    info!(
        "report worker started poll_interval_ms={} model={}",
        cfg.job_poll_interval.as_millis(),
        llm.model()
    );

    loop {
        if let Err(err) = report_jobs::cleanup_expired_queued(&pool).await {
            warn!("report cleanup failed: {err}");
        }

        match report_jobs::claim_next_job(&pool).await {
            Ok(None) => {
                tokio::time::sleep(cfg.job_poll_interval).await;
            }
            Ok(Some(job)) => {
                let job_id = job.id;
                info!(
                    "claimed report job {} type={} org={} user={}",
                    job_id,
                    job.report_type.as_str(),
                    job.org_id,
                    job.user_id
                );
                match reports::process_report_job(&pool, llm.as_ref(), &job).await {
                    Ok(reports::ReportJobOutcome::Completed) => {
                        let _ = report_jobs::mark_job_succeeded(&pool, job_id).await;
                    }
                    Ok(reports::ReportJobOutcome::SkippedExpired) => {
                        let _ = report_jobs::mark_job_skipped_expired(&pool, job_id).await;
                    }
                    Err(err) => {
                        error!("report job {} failed: {}", job_id, err);
                        let _ = report_jobs::mark_job_failed(&pool, job_id, &err.to_string()).await;
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                }
            }
            Err(err) => {
                warn!("failed claiming report job: {err}");
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
}
