use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{DateTime, Datelike, Duration, Utc};
use serde_json::json;
use sqlx::{PgPool, Row};

use crate::{
    report_jobs::{self, ReportJob, ReportType},
    report_markers::{self, Section},
    report_periods,
    report_storage,
    structured_reports::{
        build_daily_report_content, fallback_daily_report, fallback_log_analysis,
        merge_adjacent_timeline_segments, normalize_daily_logs, parse_daily_report_xml,
        render_daily_shadow_markdown, report_content_to_value, DailyReportLog,
    },
};

#[async_trait]
pub trait ReportLlm: Send + Sync {
    async fn chat_text(&self, system_prompt: &str, user_text: &str) -> anyhow::Result<String>;
    fn model(&self) -> &str;
}

#[async_trait]
impl ReportLlm for crate::openrouter::OpenRouterClient {
    async fn chat_text(&self, system_prompt: &str, user_text: &str) -> anyhow::Result<String> {
        crate::openrouter::OpenRouterClient::chat_text(self, system_prompt, user_text).await
    }

    fn model(&self) -> &str {
        crate::openrouter::OpenRouterClient::model(self)
    }
}

pub struct DisabledLlm;

#[async_trait]
impl ReportLlm for DisabledLlm {
    async fn chat_text(&self, _system_prompt: &str, _user_text: &str) -> anyhow::Result<String> {
        // Deterministic minimal content. Intended only for testing the report pipeline without network calls.
        let mut out = String::new();
        for &s in [
            Section::ExecutiveSummary,
            Section::TasksCompleted,
            Section::TasksInProgress,
            Section::TasksBlocked,
            Section::Themes,
            Section::IntuitiveInsights,
            Section::Frustrations,
            Section::Bottlenecks,
            Section::Inefficiencies,
            Section::AbandonedThreads,
            Section::Rework,
            Section::Highlights,
        ]
        .iter()
        {
            out.push_str(&report_markers::begin_marker(s));
            out.push('\n');
            out.push_str("- (LLM disabled)\n");
            out.push_str(&report_markers::end_marker(s));
            out.push('\n');
            out.push('\n');
        }
        Ok(out)
    }

    fn model(&self) -> &str {
        "disabled"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportJobOutcome {
    Completed,
    SkippedExpired,
}

pub async fn process_report_job(
    pool: &PgPool,
    llm: &dyn ReportLlm,
    job: &ReportJob,
) -> anyhow::Result<ReportJobOutcome> {
    // Hard-lock by time.
    if Utc::now() >= job.period_end {
        return Ok(ReportJobOutcome::SkippedExpired);
    }

    let res = match job.report_type {
        ReportType::Daily => update_daily(pool, llm, job).await,
        ReportType::Weekly => update_weekly(pool, llm, job).await,
        ReportType::Monthly => update_monthly(pool, llm, job).await,
        ReportType::Quarterly => update_quarterly(pool, llm, job).await,
        ReportType::Yearly => update_yearly(pool, llm, job).await,
    };

    match res {
        Ok(()) => Ok(ReportJobOutcome::Completed),
        Err(err) if err.downcast_ref::<crate::report_storage::ExpiredPeriodError>().is_some() => {
            Ok(ReportJobOutcome::SkippedExpired)
        }
        Err(err) => Err(err),
    }
}

pub async fn rebuild_daily_report(
    pool: &PgPool,
    llm: &dyn ReportLlm,
    org_id: &str,
    user_id: &str,
    period_start: DateTime<Utc>,
    allow_expired: bool,
) -> anyhow::Result<()> {
    let tz = report_periods::get_user_tz(pool, org_id, user_id).await;
    let p = report_periods::period_bounds_daily(period_start, tz);
    if !allow_expired && report_periods::is_expired(Utc::now(), &p) {
        return Err(crate::report_storage::ExpiredPeriodError.into());
    }
    build_daily_report_for_period(pool, llm, org_id, user_id, tz, &p, allow_expired).await
}

fn report_template(
    report_type: ReportType,
    org_id: &str,
    user_id: &str,
    tz: &str,
    period_key: &str,
    period_start: DateTime<Utc>,
    period_end: DateTime<Utc>,
    _static_json: &serde_json::Value,
) -> String {
    let title = match report_type {
        ReportType::Daily => "Daily Report",
        ReportType::Weekly => "Weekly Report",
        ReportType::Monthly => "Monthly Report",
        ReportType::Quarterly => "Quarterly Report",
        ReportType::Yearly => "Yearly Report",
    };

    // The UI renderer uses `static_json` stored in the report row. Keep this block stable in markdown
    // so report updates don't have to rewrite large static sections.
    let static_block = format!(
        "<!-- UI:STATIC id={}_top -->\n<!-- UI:ENDSTATIC -->\n",
        report_type.as_str()
    );

    let mut out = String::new();
    out.push_str(&format!("# {title}\n\n"));
    out.push_str(&format!("**Org:** {org_id}\n\n"));
    out.push_str(&format!("**User:** {user_id}\n\n"));
    out.push_str(&format!("**Timezone:** {tz}\n\n"));
    out.push_str(&format!("**Period:** {period_key}\n\n"));
    out.push_str(&format!("**Window:** {} to {}\n\n", period_start.to_rfc3339(), period_end.to_rfc3339()));
    out.push_str(&static_block);
    out.push_str("\n");

    for &s in report_markers::REQUIRED_SECTIONS {
        out.push_str(&report_markers::begin_marker(s));
        out.push('\n');
        // Keep section placeholders minimal; LLM will fill them.
        if s == Section::EvidenceIndex {
            out.push_str("\n");
        } else {
            out.push_str("\n");
        }
        out.push_str(&report_markers::end_marker(s));
        out.push('\n');
        out.push('\n');
    }

    out
}

async fn compute_daily_static_json(pool: &PgPool, org_id: &str, user_id: &str, tz: chrono_tz::Tz, p: &report_periods::Period) -> anyhow::Result<serde_json::Value> {
    let rows = sqlx::query(
        r#"
        SELECT id, window_start
        FROM log_entries
        WHERE org_id = $1 AND user_id = $2
          AND window_start >= $3 AND window_start < $4
        ORDER BY window_start ASC
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(p.start_utc)
    .bind(p.end_utc)
    .fetch_all(pool)
    .await?;

    let mut grid = vec![0u8; 96];
    let mut first: Option<DateTime<Utc>> = None;
    let mut last: Option<DateTime<Utc>> = None;
    for r in &rows {
        let ws: DateTime<Utc> = r.try_get("window_start")?;
        if first.is_none() {
            first = Some(ws);
        }
        last = Some(ws);
        if let Some(idx) = report_periods::align_to_15m_slot_index(ws, tz, p.start_utc) {
            grid[idx] = 1;
        }
    }

    let slots_logged: i64 = grid.iter().map(|v| *v as i64).sum();
    let tracked_minutes: i64 = slots_logged * 15;

    // longest streak and largest gap in slot indices
    let mut longest_streak = 0_i64;
    let mut cur_streak = 0_i64;
    let mut on_indices: Vec<i64> = Vec::new();
    for (i, v) in grid.iter().enumerate() {
        if *v == 1 {
            cur_streak += 1;
            longest_streak = longest_streak.max(cur_streak);
            on_indices.push(i as i64);
        } else {
            cur_streak = 0;
        }
    }
    let mut largest_gap_slots = 0_i64;
    for w in on_indices.windows(2) {
        let gap = w[1] - w[0] - 1;
        if gap > largest_gap_slots {
            largest_gap_slots = gap;
        }
    }

    Ok(json!({
        "type": "daily",
        "period_start": p.start_utc.to_rfc3339(),
        "period_end": p.end_utc.to_rfc3339(),
        "slots_logged": slots_logged,
        "tracked_minutes": tracked_minutes,
        "first_window_start": first.map(|d| d.to_rfc3339()),
        "last_window_start": last.map(|d| d.to_rfc3339()),
        "largest_gap_minutes": largest_gap_slots * 15,
        "longest_streak_slots": longest_streak,
        "grid_15m": grid,
    }))
}

async fn build_daily_report_for_period(
    pool: &PgPool,
    llm: &dyn ReportLlm,
    org_id: &str,
    user_id: &str,
    tz: chrono_tz::Tz,
    p: &report_periods::Period,
    allow_expired: bool,
) -> anyhow::Result<()> {
    let existing = report_storage::get_report_by_period_start(pool, "daily", org_id, user_id, p.start_utc).await?;
    let cursor = existing.as_ref().map(|r| r.cursor_ts).unwrap_or(p.start_utc);

    let logs = sqlx::query(
        r#"
        SELECT id, window_start, window_end, summary, analysis_json, timeline_json, created_at
        FROM log_entries
        WHERE org_id = $1 AND user_id = $2
          AND window_start >= $3 AND window_start < $4
        ORDER BY window_start ASC
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(p.start_utc)
    .bind(p.end_utc)
    .fetch_all(pool)
    .await?;

    let new_cursor = logs
        .iter()
        .filter_map(|r| r.try_get::<DateTime<Utc>, _>("created_at").ok())
        .max()
        .unwrap_or(cursor);
    if !allow_expired && existing.is_some() && new_cursor <= cursor {
        return Ok(());
    }

    let static_json = compute_daily_static_json(pool, org_id, user_id, tz, p).await?;
    let daily_logs = normalize_daily_logs(
        logs.iter()
            .map(row_to_daily_log)
            .collect::<anyhow::Result<Vec<_>>>()?,
    );
    let known_logs = daily_logs
        .iter()
        .cloned()
        .map(|log| (log.id.clone(), log))
        .collect::<BTreeMap<_, _>>();
    let llm_input = daily_logs_to_text(&daily_logs);
    let llm_response = if daily_logs.is_empty() {
        String::new()
    } else {
        llm.chat_text(daily_structured_system_prompt(), &daily_structured_user_prompt(org_id, user_id, tz.name(), p, &llm_input))
            .await
            .unwrap_or_default()
    };
    let draft = parse_daily_report_xml(&llm_response, &known_logs, p.start_utc, p.end_utc)
        .unwrap_or_else(|_| fallback_daily_report(&daily_logs, p.start_utc, p.end_utc));
    let mut content = build_daily_report_content(daily_logs, draft);
    content.timeline_segments = merge_adjacent_timeline_segments(content.timeline_segments);
    if content.rationale.trim().is_empty() {
        content.rationale = content.notes.summary.clone();
    }
    let content_json = report_content_to_value(&content);
    let markdown = render_daily_shadow_markdown(
        org_id,
        user_id,
        tz.name(),
        &p.key,
        p.start_utc,
        p.end_utc,
        &content,
    );

    if allow_expired {
        let _ = report_storage::upsert_report_allow_expired(
            pool,
            "daily",
            org_id,
            user_id,
            tz.name(),
            p.start_utc,
            p.end_utc,
            &p.key,
            &static_json,
            &content_json,
            &markdown,
            new_cursor,
        )
        .await?;
    } else {
        let _ = report_storage::upsert_report(
            pool,
            "daily",
            org_id,
            user_id,
            tz.name(),
            p.start_utc,
            p.end_utc,
            &p.key,
            &static_json,
            &content_json,
            &markdown,
            new_cursor,
        )
        .await?;
    }

    Ok(())
}

fn row_to_daily_log(row: &sqlx::postgres::PgRow) -> anyhow::Result<DailyReportLog> {
    let id: uuid::Uuid = row.try_get("id")?;
    let window_start: DateTime<Utc> = row.try_get("window_start")?;
    let window_end: DateTime<Utc> = row.try_get("window_end")?;
    let summary: String = row.try_get("summary")?;
    let analysis_json: serde_json::Value = row.try_get("analysis_json")?;
    let timeline_json: serde_json::Value = row.try_get("timeline_json")?;
    let analysis = if analysis_json == json!({}) {
        serde_json::to_value(fallback_log_analysis(&summary, &timeline_json)).unwrap_or(analysis_json)
    } else {
        analysis_json
    };

    Ok(DailyReportLog {
        id: id.to_string(),
        window_start: window_start.to_rfc3339(),
        window_end: window_end.to_rfc3339(),
        title: analysis
            .get("title")
            .and_then(|value| value.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(summary.trim())
            .to_string(),
        summary: analysis
            .get("summary")
            .and_then(|value| value.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(summary.trim())
            .to_string(),
        productivity_score: analysis
            .get("productivity_score")
            .and_then(|value| value.as_u64())
            .unwrap_or(50) as u8,
        productivity_band: analysis
            .get("productivity_band")
            .and_then(|value| value.as_str())
            .unwrap_or("steady")
            .to_string(),
        distraction_flag: analysis
            .get("distraction_flag")
            .and_then(|value| value.as_bool())
            .unwrap_or(false),
    })
}

fn daily_logs_to_text(logs: &[DailyReportLog]) -> String {
    let mut out = String::new();
    for log in logs {
        out.push_str(&format!(
            "entry_id={} window={}..{} score={} band={} distracted={}\nTitle: {}\nSummary: {}\n\n",
            log.id,
            log.window_start,
            log.window_end,
            log.productivity_score,
            log.productivity_band,
            log.distraction_flag,
            log.title,
            log.summary
        ));
    }
    out
}

fn daily_structured_system_prompt() -> &'static str {
    "You are generating a structured XML daily productivity report from 15-minute activity logs.\n\
Return XML only, with this exact shape:\n\
<daily_report>\n\
  <rationale>...</rationale>\n\
  <notes>\n\
    <summary>...</summary>\n\
    <remember>\n\
      <item>...</item>\n\
    </remember>\n\
  </notes>\n\
  <todos>\n\
    <ongoing>\n\
      <item evidence_log_ids=\"uuid,uuid\"><title>...</title></item>\n\
    </ongoing>\n\
    <completed>\n\
      <item evidence_log_ids=\"uuid,uuid\"><title>...</title></item>\n\
    </completed>\n\
  </todos>\n\
  <timeline>\n\
    <segment start=\"RFC3339\" end=\"RFC3339\" evidence_log_ids=\"uuid,uuid\" productivity_score=\"0-100\">\n\
      <title>...</title>\n\
    </segment>\n\
  </timeline>\n\
</daily_report>\n\
Rules:\n\
- Use only the provided logs.\n\
- Every evidence_log_id must come from the input.\n\
- Timeline segments must stay within the day window.\n\
- Keep titles short and concrete.\n\
- Infer todos from the activity only; do not invent external systems or hidden tasks."
}

fn daily_structured_user_prompt(
    org_id: &str,
    user_id: &str,
    tz: &str,
    period: &report_periods::Period,
    logs_text: &str,
) -> String {
    format!(
        "Org={org_id}\nUser={user_id}\nTimezone={tz}\nDay={key}\nWindow={}..{}\n\nLogs:\n{}",
        period.start_utc.to_rfc3339(),
        period.end_utc.to_rfc3339(),
        logs_text,
        key = period.key
    )
}

async fn update_daily(pool: &PgPool, llm: &dyn ReportLlm, job: &ReportJob) -> anyhow::Result<()> {
    let tz = report_periods::get_user_tz(pool, &job.org_id, &job.user_id).await;
    let p = report_periods::Period {
        start_utc: job.period_start,
        end_utc: job.period_end,
        key: report_periods::period_bounds_daily(job.period_start, tz).key,
    };

    build_daily_report_for_period(pool, llm, &job.org_id, &job.user_id, tz, &p, false).await?;

    // Cascade: enqueue weekly if still active (debounced).
    let wp = report_periods::period_bounds_weekly(Utc::now(), tz);
    if !report_periods::is_expired(Utc::now(), &wp) {
        let run_after = Utc::now() + Duration::minutes(5);
        let _ = report_jobs::enqueue_job(
            pool,
            &job.org_id,
            &job.user_id,
            ReportType::Weekly,
            wp.start_utc,
            wp.end_utc,
            run_after,
        )
        .await;
    }

    Ok(())
}

async fn update_weekly(pool: &PgPool, llm: &dyn ReportLlm, job: &ReportJob) -> anyhow::Result<()> {
    let tz = report_periods::get_user_tz(pool, &job.org_id, &job.user_id).await;
    let p = report_periods::Period {
        start_utc: job.period_start,
        end_utc: job.period_end,
        key: report_periods::period_bounds_weekly(job.period_start, tz).key,
    };

    let existing = report_storage::get_report_by_period_start(pool, "weekly", &job.org_id, &job.user_id, p.start_utc).await?;
    let cursor = existing.as_ref().map(|r| r.cursor_ts).unwrap_or(p.start_utc);

    let daily_rows = sqlx::query(
        r#"
        SELECT period_start, markdown, updated_at
        FROM daily_reports
        WHERE org_id = $1 AND user_id = $2
          AND period_start >= $3 AND period_start < $4
          AND updated_at > $5
        ORDER BY period_start ASC
        "#,
    )
    .bind(&job.org_id)
    .bind(&job.user_id)
    .bind(p.start_utc)
    .bind(p.end_utc)
    .bind(cursor)
    .fetch_all(pool)
    .await?;

    if daily_rows.is_empty() && existing.is_some() {
        return Ok(());
    }

    let static_json = compute_weekly_static_json(pool, &job.org_id, &job.user_id, tz, &p).await?;
    let base_markdown = existing.as_ref().map(|r| r.markdown.clone()).unwrap_or_else(|| {
        report_template(ReportType::Weekly, &job.org_id, &job.user_id, tz.name(), &p.key, p.start_utc, p.end_utc, &static_json)
    });
    report_markers::validate_markdown_has_sections(&base_markdown)?;

    let delta_text = daily_report_deltas_to_text(&daily_rows);
    let prev_sections = collect_prev_sections_for_context(&base_markdown);

    let system = weekly_system_prompt();
    let user_prompt = format!(
        "You are updating the current weekly report for org={org} user={user} tz={tz}.\n\
Return ONLY updated section blocks for:\n\
- ExecutiveSummary\n- TasksCompleted\n- TasksInProgress\n- TasksBlocked\n- Themes\n- IntuitiveInsights\n- Frustrations\n- Bottlenecks\n- Inefficiencies\n- AbandonedThreads\n- Rework\n- Highlights\n\n\
Previous section context:\n{prev}\n\n\
New/updated daily reports (deltas):\n{delta}\n",
        org = job.org_id,
        user = job.user_id,
        tz = tz.name(),
        prev = prev_sections,
        delta = delta_text
    );

    let llm_resp = llm.chat_text(system, &user_prompt).await?;
    let updates = report_markers::parse_llm_section_updates(&llm_resp);
    let new_markdown = report_markers::apply_section_updates(&base_markdown, &updates)?;

    let new_cursor = daily_rows
        .iter()
        .filter_map(|r| r.try_get::<DateTime<Utc>, _>("updated_at").ok())
        .max()
        .unwrap_or(cursor);

    let _row = report_storage::upsert_report(
        pool,
        "weekly",
        &job.org_id,
        &job.user_id,
        tz.name(),
        p.start_utc,
        p.end_utc,
        &p.key,
        &static_json,
        &json!({}),
        &new_markdown,
        new_cursor,
    )
    .await?;

    // Cascade to month + quarter (debounced).
    let now = Utc::now();
    let mp = report_periods::period_bounds_monthly(now, tz);
    if !report_periods::is_expired(now, &mp) {
        let _ = report_jobs::enqueue_job(pool, &job.org_id, &job.user_id, ReportType::Monthly, mp.start_utc, mp.end_utc, now + Duration::minutes(30)).await;
    }
    let qp = report_periods::period_bounds_quarterly(now, tz);
    if !report_periods::is_expired(now, &qp) {
        let _ = report_jobs::enqueue_job(pool, &job.org_id, &job.user_id, ReportType::Quarterly, qp.start_utc, qp.end_utc, now + Duration::minutes(60)).await;
    }

    Ok(())
}

async fn update_monthly(pool: &PgPool, llm: &dyn ReportLlm, job: &ReportJob) -> anyhow::Result<()> {
    update_weekly_driven_rollup(pool, llm, job, ReportType::Monthly).await
}

async fn update_quarterly(pool: &PgPool, llm: &dyn ReportLlm, job: &ReportJob) -> anyhow::Result<()> {
    update_weekly_driven_rollup(pool, llm, job, ReportType::Quarterly).await
}

async fn update_weekly_driven_rollup(pool: &PgPool, llm: &dyn ReportLlm, job: &ReportJob, t: ReportType) -> anyhow::Result<()> {
    let tz = report_periods::get_user_tz(pool, &job.org_id, &job.user_id).await;
    let p = report_periods::Period {
        start_utc: job.period_start,
        end_utc: job.period_end,
        key: match t {
            ReportType::Monthly => report_periods::period_bounds_monthly(job.period_start, tz).key,
            ReportType::Quarterly => report_periods::period_bounds_quarterly(job.period_start, tz).key,
            _ => "<bad>".to_string(),
        },
    };

    let report_type_s = t.as_str();
    let existing = report_storage::get_report_by_period_start(pool, report_type_s, &job.org_id, &job.user_id, p.start_utc).await?;
    let cursor = existing.as_ref().map(|r| r.cursor_ts).unwrap_or(p.start_utc);

    let weekly_rows = sqlx::query(
        r#"
        SELECT period_start, markdown, updated_at
        FROM weekly_reports
        WHERE org_id = $1 AND user_id = $2
          AND period_start >= $3 AND period_start < $4
          AND updated_at > $5
        ORDER BY period_start ASC
        "#,
    )
    .bind(&job.org_id)
    .bind(&job.user_id)
    .bind(p.start_utc)
    .bind(p.end_utc)
    .bind(cursor)
    .fetch_all(pool)
    .await?;

    if weekly_rows.is_empty() && existing.is_some() {
        return Ok(());
    }

    let static_json = compute_rollup_static_json(pool, &job.org_id, &job.user_id, tz, &p, t).await?;
    let base_markdown = existing.as_ref().map(|r| r.markdown.clone()).unwrap_or_else(|| {
        report_template(t, &job.org_id, &job.user_id, tz.name(), &p.key, p.start_utc, p.end_utc, &static_json)
    });
    report_markers::validate_markdown_has_sections(&base_markdown)?;

    // Supplement: daily reports for those weeks (if any).
    let daily_supp = daily_supplements_for_weekly_rows(pool, &job.org_id, &job.user_id, &weekly_rows).await?;
    let delta_text = weekly_report_deltas_to_text(&weekly_rows, &daily_supp);
    let prev_sections = collect_prev_sections_for_context(&base_markdown);

    let system = rollup_system_prompt(t);
    let user_prompt = format!(
        "You are updating the current {rtype} report for org={org} user={user} tz={tz}.\n\
Return ONLY updated section blocks for:\n\
- ExecutiveSummary\n- TasksCompleted\n- TasksInProgress\n- TasksBlocked\n- Themes\n- IntuitiveInsights\n- Frustrations\n- Bottlenecks\n- Inefficiencies\n- AbandonedThreads\n- Rework\n- Highlights\n\n\
Previous section context:\n{prev}\n\n\
New/updated weekly reports (deltas) plus any daily supplements:\n{delta}\n",
        rtype = report_type_s,
        org = job.org_id,
        user = job.user_id,
        tz = tz.name(),
        prev = prev_sections,
        delta = delta_text
    );

    let llm_resp = llm.chat_text(system, &user_prompt).await?;
    let updates = report_markers::parse_llm_section_updates(&llm_resp);
    let new_markdown = report_markers::apply_section_updates(&base_markdown, &updates)?;

    let new_cursor = weekly_rows
        .iter()
        .filter_map(|r| r.try_get::<DateTime<Utc>, _>("updated_at").ok())
        .max()
        .unwrap_or(cursor);

    let _row = report_storage::upsert_report(
        pool,
        report_type_s,
        &job.org_id,
        &job.user_id,
        tz.name(),
        p.start_utc,
        p.end_utc,
        &p.key,
        &static_json,
        &json!({}),
        &new_markdown,
        new_cursor,
    )
    .await?;

    // Cascade: monthly triggers yearly; quarterly does not.
    if t == ReportType::Monthly {
        let now = Utc::now();
        let yp = report_periods::period_bounds_yearly(now, tz);
        if !report_periods::is_expired(now, &yp) {
            let _ = report_jobs::enqueue_job(pool, &job.org_id, &job.user_id, ReportType::Yearly, yp.start_utc, yp.end_utc, now + Duration::hours(6)).await;
        }
    }

    Ok(())
}

async fn update_yearly(pool: &PgPool, llm: &dyn ReportLlm, job: &ReportJob) -> anyhow::Result<()> {
    let tz = report_periods::get_user_tz(pool, &job.org_id, &job.user_id).await;
    let p = report_periods::Period {
        start_utc: job.period_start,
        end_utc: job.period_end,
        key: report_periods::period_bounds_yearly(job.period_start, tz).key,
    };

    let existing = report_storage::get_report_by_period_start(pool, "yearly", &job.org_id, &job.user_id, p.start_utc).await?;
    let cursor = existing.as_ref().map(|r| r.cursor_ts).unwrap_or(p.start_utc);

    let monthly_rows = sqlx::query(
        r#"
        SELECT period_start, markdown, updated_at
        FROM monthly_reports
        WHERE org_id = $1 AND user_id = $2
          AND period_start >= $3 AND period_start < $4
          AND updated_at > $5
        ORDER BY period_start ASC
        "#,
    )
    .bind(&job.org_id)
    .bind(&job.user_id)
    .bind(p.start_utc)
    .bind(p.end_utc)
    .bind(cursor)
    .fetch_all(pool)
    .await?;

    if monthly_rows.is_empty() && existing.is_some() {
        return Ok(());
    }

    let static_json = compute_rollup_static_json(pool, &job.org_id, &job.user_id, tz, &p, ReportType::Yearly).await?;
    let base_markdown = existing.as_ref().map(|r| r.markdown.clone()).unwrap_or_else(|| {
        report_template(ReportType::Yearly, &job.org_id, &job.user_id, tz.name(), &p.key, p.start_utc, p.end_utc, &static_json)
    });
    report_markers::validate_markdown_has_sections(&base_markdown)?;

    let delta_text = monthly_report_deltas_to_text(&monthly_rows);
    let prev_sections = collect_prev_sections_for_context(&base_markdown);

    let system = yearly_system_prompt();
    let user_prompt = format!(
        "You are updating the current yearly report for org={org} user={user} tz={tz}.\n\
Return ONLY updated section blocks for:\n\
- ExecutiveSummary\n- TasksCompleted\n- TasksInProgress\n- TasksBlocked\n- Themes\n- IntuitiveInsights\n- Frustrations\n- Bottlenecks\n- Inefficiencies\n- AbandonedThreads\n- Rework\n- Highlights\n\n\
Previous section context:\n{prev}\n\n\
New/updated monthly reports (deltas):\n{delta}\n",
        org = job.org_id,
        user = job.user_id,
        tz = tz.name(),
        prev = prev_sections,
        delta = delta_text
    );

    let llm_resp = llm.chat_text(system, &user_prompt).await?;
    let updates = report_markers::parse_llm_section_updates(&llm_resp);
    let new_markdown = report_markers::apply_section_updates(&base_markdown, &updates)?;

    let new_cursor = monthly_rows
        .iter()
        .filter_map(|r| r.try_get::<DateTime<Utc>, _>("updated_at").ok())
        .max()
        .unwrap_or(cursor);

    let _row = report_storage::upsert_report(
        pool,
        "yearly",
        &job.org_id,
        &job.user_id,
        tz.name(),
        p.start_utc,
        p.end_utc,
        &p.key,
        &static_json,
        &json!({}),
        &new_markdown,
        new_cursor,
    )
    .await?;

    Ok(())
}

fn collect_prev_sections_for_context(markdown: &str) -> String {
    // Keep context bounded: a small set of sections without evidence index.
    let mut out = String::new();
    for &s in [
        Section::ExecutiveSummary,
        Section::TasksCompleted,
        Section::TasksInProgress,
        Section::TasksBlocked,
        Section::Themes,
        Section::Frustrations,
        Section::Bottlenecks,
        Section::Inefficiencies,
    ]
    .iter()
    {
        if let Some(c) = report_markers::extract_section_content(markdown, s) {
            out.push_str(&format!("{}:\n{}\n\n", s.name(), c.trim()));
        }
    }
    out
}

fn delta_to_text(delta: &Vec<sqlx::postgres::PgRow>) -> String {
    let mut out = String::new();
    for r in delta {
        let id: uuid::Uuid = r.try_get("id").unwrap_or_else(|_| uuid::Uuid::nil());
        let ws: DateTime<Utc> = r.try_get("window_start").unwrap_or(Utc::now());
        let we: DateTime<Utc> = r.try_get("window_end").unwrap_or(Utc::now());
        let summary: String = r.try_get("summary").unwrap_or_default();
        out.push_str(&format!("entry_id={id} window={}..{}\n{}\n\n", ws.to_rfc3339(), we.to_rfc3339(), summary.trim()));
    }
    out
}

fn daily_report_deltas_to_text(rows: &Vec<sqlx::postgres::PgRow>) -> String {
    let mut out = String::new();
    for r in rows {
        let ps: DateTime<Utc> = r.try_get("period_start").unwrap_or(Utc::now());
        let md: String = r.try_get("markdown").unwrap_or_default();
        out.push_str(&format!("Daily period_start={}\n{}\n\n", ps.to_rfc3339(), extract_rollup_relevant(md.as_str())));
    }
    out
}

fn weekly_report_deltas_to_text(rows: &Vec<sqlx::postgres::PgRow>, daily_supp: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    for r in rows {
        let ps: DateTime<Utc> = r.try_get("period_start").unwrap_or(Utc::now());
        let md: String = r.try_get("markdown").unwrap_or_default();
        out.push_str(&format!("Weekly period_start={}\n{}\n", ps.to_rfc3339(), extract_rollup_relevant(md.as_str())));
        if let Some(supp) = daily_supp.get(&ps.to_rfc3339()) {
            out.push_str("Daily supplements for this week:\n");
            out.push_str(supp);
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

fn monthly_report_deltas_to_text(rows: &Vec<sqlx::postgres::PgRow>) -> String {
    let mut out = String::new();
    for r in rows {
        let ps: DateTime<Utc> = r.try_get("period_start").unwrap_or(Utc::now());
        let md: String = r.try_get("markdown").unwrap_or_default();
        out.push_str(&format!("Monthly period_start={}\n{}\n\n", ps.to_rfc3339(), extract_rollup_relevant(md.as_str())));
    }
    out
}

fn extract_rollup_relevant(md: &str) -> String {
    let mut out = String::new();
    for &s in [
        Section::ExecutiveSummary,
        Section::TasksCompleted,
        Section::TasksInProgress,
        Section::TasksBlocked,
        Section::Themes,
        Section::IntuitiveInsights,
        Section::Frustrations,
        Section::Bottlenecks,
        Section::Inefficiencies,
        Section::AbandonedThreads,
        Section::Rework,
        Section::Highlights,
    ]
    .iter()
    {
        if let Some(c) = report_markers::extract_section_content(md, s) {
            out.push_str(&format!("{}:\n{}\n\n", s.name(), c.trim()));
        }
    }
    out
}

async fn daily_supplements_for_weekly_rows(pool: &PgPool, org_id: &str, user_id: &str, weekly_rows: &Vec<sqlx::postgres::PgRow>) -> anyhow::Result<BTreeMap<String, String>> {
    // For each updated weekly report, fetch all daily reports in that week (if any) and include rollup-relevant sections.
    let mut out = BTreeMap::new();
    for r in weekly_rows {
        let week_start: DateTime<Utc> = r.try_get("period_start")?;
        // Weeks are 7 days.
        let week_end = week_start + Duration::days(7);
        let daily = sqlx::query(
            r#"
            SELECT period_start, markdown
            FROM daily_reports
            WHERE org_id = $1 AND user_id = $2
              AND period_start >= $3 AND period_start < $4
            ORDER BY period_start ASC
            "#
        )
        .bind(org_id)
        .bind(user_id)
        .bind(week_start)
        .bind(week_end)
        .fetch_all(pool)
        .await?;
        let mut txt = String::new();
        for dr in daily {
            let ps: DateTime<Utc> = dr.try_get("period_start")?;
            let md: String = dr.try_get("markdown")?;
            txt.push_str(&format!("Daily {}\n{}\n\n", ps.to_rfc3339(), extract_rollup_relevant(&md)));
        }
        out.insert(week_start.to_rfc3339(), txt);
    }
    Ok(out)
}

async fn compute_weekly_static_json(pool: &PgPool, org_id: &str, user_id: &str, tz: chrono_tz::Tz, p: &report_periods::Period) -> anyhow::Result<serde_json::Value> {
    // Prefer daily_reports if present, fallback to log_entries counting.
    let daily = sqlx::query(
        r#"
        SELECT period_start, static_json
        FROM daily_reports
        WHERE org_id=$1 AND user_id=$2
          AND period_start >= $3 AND period_start < $4
        ORDER BY period_start ASC
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(p.start_utc)
    .bind(p.end_utc)
    .fetch_all(pool)
    .await?;

    let mut by_day: Vec<(String, i64)> = Vec::new();
    if !daily.is_empty() {
        for r in daily {
            let ps: DateTime<Utc> = r.try_get("period_start")?;
            let sj: serde_json::Value = r.try_get("static_json")?;
            let slots = sj.get("slots_logged").and_then(|v| v.as_i64()).unwrap_or(0);
            by_day.push((ps.with_timezone(&tz).date_naive().to_string(), slots));
        }
    } else {
        // Fallback: count log_entries grouped by local day
        let rows = sqlx::query(
            r#"
            SELECT window_start
            FROM log_entries
            WHERE org_id=$1 AND user_id=$2
              AND window_start >= $3 AND window_start < $4
            "#,
        )
        .bind(org_id)
        .bind(user_id)
        .bind(p.start_utc)
        .bind(p.end_utc)
        .fetch_all(pool)
        .await?;
        let mut map: BTreeMap<String, i64> = BTreeMap::new();
        for r in rows {
            let ws: DateTime<Utc> = r.try_get("window_start")?;
            let d = ws.with_timezone(&tz).date_naive().to_string();
            *map.entry(d).or_insert(0) += 1;
        }
        by_day = map.into_iter().collect();
    }
    let total_slots: i64 = by_day.iter().map(|(_, v)| *v).sum();
    Ok(json!({
        "type": "weekly",
        "period_start": p.start_utc.to_rfc3339(),
        "period_end": p.end_utc.to_rfc3339(),
        "slots_logged": total_slots,
        "slots_by_day": by_day,
    }))
}

async fn compute_rollup_static_json(pool: &PgPool, org_id: &str, user_id: &str, tz: chrono_tz::Tz, p: &report_periods::Period, t: ReportType) -> anyhow::Result<serde_json::Value> {
    match t {
        ReportType::Monthly => compute_monthly_static_json(pool, org_id, user_id, tz, p).await,
        ReportType::Quarterly => compute_quarterly_static_json(pool, org_id, user_id, tz, p).await,
        ReportType::Yearly => compute_yearly_static_json(pool, org_id, user_id, tz, p).await,
        _ => Ok(json!({})),
    }
}

async fn compute_monthly_static_json(pool: &PgPool, org_id: &str, user_id: &str, tz: chrono_tz::Tz, p: &report_periods::Period) -> anyhow::Result<serde_json::Value> {
    // Count by local day across the month (active month only).
    let rows = sqlx::query(
        r#"
        SELECT window_start
        FROM log_entries
        WHERE org_id=$1 AND user_id=$2
          AND window_start >= $3 AND window_start < $4
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(p.start_utc)
    .bind(p.end_utc)
    .fetch_all(pool)
    .await?;
    let mut map: BTreeMap<String, i64> = BTreeMap::new();
    for r in rows {
        let ws: DateTime<Utc> = r.try_get("window_start")?;
        let d = ws.with_timezone(&tz).date_naive().to_string();
        *map.entry(d).or_insert(0) += 1;
    }
    let by_day: Vec<(String, i64)> = map.into_iter().collect();
    let total: i64 = by_day.iter().map(|(_, v)| *v).sum();
    Ok(json!({
        "type": "monthly",
        "period_start": p.start_utc.to_rfc3339(),
        "period_end": p.end_utc.to_rfc3339(),
        "slots_logged": total,
        "slots_by_day": by_day,
    }))
}

async fn compute_quarterly_static_json(pool: &PgPool, org_id: &str, user_id: &str, tz: chrono_tz::Tz, p: &report_periods::Period) -> anyhow::Result<serde_json::Value> {
    // Approx: group by ISO week key in local tz.
    let rows = sqlx::query(
        r#"
        SELECT window_start
        FROM log_entries
        WHERE org_id=$1 AND user_id=$2
          AND window_start >= $3 AND window_start < $4
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(p.start_utc)
    .bind(p.end_utc)
    .fetch_all(pool)
    .await?;
    let mut map: BTreeMap<String, i64> = BTreeMap::new();
    for r in rows {
        let ws: DateTime<Utc> = r.try_get("window_start")?;
        let iso = ws.with_timezone(&tz).date_naive().iso_week();
        let k = format!("{:04}-W{:02}", iso.year(), iso.week());
        *map.entry(k).or_insert(0) += 1;
    }
    let by_week: Vec<(String, i64)> = map.into_iter().collect();
    let total: i64 = by_week.iter().map(|(_, v)| *v).sum();
    Ok(json!({
        "type": "quarterly",
        "period_start": p.start_utc.to_rfc3339(),
        "period_end": p.end_utc.to_rfc3339(),
        "slots_logged": total,
        "slots_by_week": by_week,
    }))
}

async fn compute_yearly_static_json(pool: &PgPool, org_id: &str, user_id: &str, tz: chrono_tz::Tz, p: &report_periods::Period) -> anyhow::Result<serde_json::Value> {
    // Group by ISO week key.
    let rows = sqlx::query(
        r#"
        SELECT window_start
        FROM log_entries
        WHERE org_id=$1 AND user_id=$2
          AND window_start >= $3 AND window_start < $4
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(p.start_utc)
    .bind(p.end_utc)
    .fetch_all(pool)
    .await?;
    let mut map: BTreeMap<String, i64> = BTreeMap::new();
    for r in rows {
        let ws: DateTime<Utc> = r.try_get("window_start")?;
        let iso = ws.with_timezone(&tz).date_naive().iso_week();
        let k = format!("{:04}-W{:02}", iso.year(), iso.week());
        *map.entry(k).or_insert(0) += 1;
    }
    let by_week: Vec<(String, i64)> = map.into_iter().collect();
    let total: i64 = by_week.iter().map(|(_, v)| *v).sum();
    Ok(json!({
        "type": "yearly",
        "period_start": p.start_utc.to_rfc3339(),
        "period_end": p.end_utc.to_rfc3339(),
        "slots_logged": total,
        "slots_by_week": by_week,
    }))
}

fn daily_system_prompt() -> &'static str {
    "You update an existing report by rewriting only within specified section markers.\n\
Output MUST contain only the requested `<!-- LLM:... BEGIN --> ... <!-- LLM:... END -->` blocks and nothing else.\n\
Do not invent details; use only provided entries and prior section context."
}

fn weekly_system_prompt() -> &'static str { daily_system_prompt() }
fn yearly_system_prompt() -> &'static str { daily_system_prompt() }

fn rollup_system_prompt(t: ReportType) -> &'static str {
    let _ = t;
    daily_system_prompt()
}
