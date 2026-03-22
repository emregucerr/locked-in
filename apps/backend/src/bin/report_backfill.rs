use chrono::{DateTime, Utc};
use locked_in_backend::{config::AppConfig, db, openrouter, reports};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let cfg = AppConfig::from_env()?;
    let pool = db::connect_and_migrate(&cfg.database_url).await?;

    let mut org_id = None;
    let mut user_id = None;
    let mut period_start = None;
    let mut allow_expired = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--org" => org_id = args.next(),
            "--user" => user_id = args.next(),
            "--period-start" => period_start = args.next(),
            "--allow-expired" => allow_expired = true,
            other => return Err(anyhow::anyhow!("unknown arg {}", other)),
        }
    }

    let org_id = org_id.ok_or_else(|| anyhow::anyhow!("--org is required"))?;
    let user_id = user_id.ok_or_else(|| anyhow::anyhow!("--user is required"))?;
    let period_start = period_start.ok_or_else(|| anyhow::anyhow!("--period-start is required"))?;
    let period_start = DateTime::parse_from_rfc3339(&period_start)?.with_timezone(&Utc);

    let disable_llm = std::env::var("REPORT_DISABLE_LLM")
        .ok()
        .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes" | "YES" | "on" | "ON"))
        .unwrap_or(false);
    let llm: Box<dyn reports::ReportLlm> = if disable_llm {
        Box::new(reports::DisabledLlm)
    } else {
        let mut llm_cfg = cfg.openrouter.clone();
        llm_cfg.model = std::env::var("REPORT_OPENROUTER_MODEL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "moonshotai/kimi-k2.5".to_string());
        Box::new(openrouter::OpenRouterClient::new(llm_cfg)?)
    };

    reports::rebuild_daily_report(
        &pool,
        llm.as_ref(),
        &org_id,
        &user_id,
        period_start,
        allow_expired,
    )
    .await?;

    println!(
        "Rebuilt daily report for org={} user={} period_start={} allow_expired={}",
        org_id,
        user_id,
        period_start.to_rfc3339(),
        allow_expired
    );

    Ok(())
}
