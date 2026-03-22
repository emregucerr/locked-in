use std::collections::{BTreeMap, BTreeSet};

use anyhow::Context;
use chrono::{DateTime, Duration, Timelike, Utc};
use roxmltree::{Document, Node};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::report_markers::{self, Section};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LogEvidence {
    pub apps: Vec<String>,
    pub window_titles: Vec<String>,
    pub total_key_count: i64,
    pub screenshot_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LogAnalysis {
    pub title: String,
    pub summary: String,
    pub productivity_score: u8,
    pub productivity_band: String,
    pub distraction_flag: bool,
    pub evidence: LogEvidence,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DailyReportLog {
    pub id: String,
    pub window_start: String,
    pub window_end: String,
    pub title: String,
    pub summary: String,
    pub productivity_score: u8,
    pub productivity_band: String,
    pub distraction_flag: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DailyTodoItem {
    pub title: String,
    pub status: String,
    pub evidence_log_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DailyNotes {
    pub summary: String,
    pub remember: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DailyTimelineSegment {
    pub start: String,
    pub end: String,
    pub title: String,
    pub productivity_score: u8,
    pub productivity_band: String,
    pub evidence_log_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DailyScoreBreakdown {
    pub focus: f32,
    pub duration: f32,
    pub completion: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DailyReportContent {
    pub score: f32,
    pub breakdown: DailyScoreBreakdown,
    pub rationale: String,
    pub logs: Vec<DailyReportLog>,
    pub todos_ongoing: Vec<DailyTodoItem>,
    pub todos_completed: Vec<DailyTodoItem>,
    pub notes: DailyNotes,
    pub timeline_segments: Vec<DailyTimelineSegment>,
}

#[derive(Debug, Clone)]
pub struct DailyReportDraft {
    pub rationale: String,
    pub todos_ongoing: Vec<DailyTodoItem>,
    pub todos_completed: Vec<DailyTodoItem>,
    pub notes: DailyNotes,
    pub timeline_segments: Vec<DailyTimelineSegment>,
}

pub fn parse_log_analysis_xml(
    xml: &str,
    fallback_summary: &str,
    timeline_json: &Value,
) -> anyhow::Result<LogAnalysis> {
    let doc = Document::parse(xml).context("invalid log analysis xml")?;
    let root = doc
        .descendants()
        .find(|n| n.has_tag_name("analysis"))
        .context("missing <analysis> root")?;

    let evidence = extract_evidence(timeline_json);
    let title = child_text(root, "title").context("missing analysis title")?;
    let summary = child_text(root, "summary")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| fallback_summary.trim().to_string());
    let distraction_flag = child_text(root, "distraction_flag")
        .map(|v| parse_bool(&v))
        .transpose()?
        .unwrap_or_else(|| infer_distraction(&evidence));
    let productivity_score = child_text(root, "productivity_score")
        .map(|v| parse_score(&v))
        .transpose()?
        .unwrap_or_else(|| fallback_productivity_score(&evidence, distraction_flag));
    let productivity_band = child_text(root, "productivity_band")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| productivity_band_for_score(productivity_score).to_string());

    Ok(LogAnalysis {
        title,
        summary,
        productivity_score,
        productivity_band,
        distraction_flag,
        evidence,
    })
}

pub fn fallback_log_analysis(fallback_summary: &str, timeline_json: &Value) -> LogAnalysis {
    let evidence = extract_evidence(timeline_json);
    let distraction_flag = infer_distraction(&evidence);
    let productivity_score = fallback_productivity_score(&evidence, distraction_flag);
    let title = fallback_title(&evidence);
    let summary = if fallback_summary.trim().is_empty() {
        format!("{title}.")
    } else {
        concise_summary(fallback_summary)
    };

    LogAnalysis {
        title,
        summary,
        productivity_score,
        productivity_band: productivity_band_for_score(productivity_score).to_string(),
        distraction_flag,
        evidence,
    }
}

pub fn parse_daily_report_xml(
    xml: &str,
    known_logs: &BTreeMap<String, DailyReportLog>,
    period_start: DateTime<Utc>,
    period_end: DateTime<Utc>,
) -> anyhow::Result<DailyReportDraft> {
    let doc = Document::parse(xml).context("invalid daily report xml")?;
    let root = doc
        .descendants()
        .find(|n| n.has_tag_name("daily_report"))
        .context("missing <daily_report> root")?;

    let rationale = child_text(root, "rationale").unwrap_or_else(|| "Day summary inferred from the saved logs.".to_string());

    let notes_node = child(root, "notes").context("missing <notes>")?;
    let notes = DailyNotes {
        summary: child_text(notes_node, "summary").unwrap_or_else(|| "No summary available.".to_string()),
        remember: children_text(notes_node, "remember", "item"),
    };

    let todos_node = child(root, "todos").context("missing <todos>")?;
    let todos_ongoing = parse_todo_group(todos_node, "ongoing", known_logs)?;
    let todos_completed = parse_todo_group(todos_node, "completed", known_logs)?;

    let timeline_node = child(root, "timeline").context("missing <timeline>")?;
    let mut timeline_segments = Vec::new();
    for segment in timeline_node
        .children()
        .filter(|n| n.is_element() && n.has_tag_name("segment"))
    {
        let start = parse_ts(&segment.attribute("start").context("segment start is required")?)?;
        let end = parse_ts(&segment.attribute("end").context("segment end is required")?)?;
        if end <= start {
            return Err(anyhow::anyhow!("timeline segment end must be after start"));
        }
        if start < period_start || end > period_end {
            return Err(anyhow::anyhow!("timeline segment outside daily period"));
        }
        let title = child_text(segment, "title").context("segment title is required")?;
        let evidence_log_ids = parse_evidence_ids(segment.attribute("evidence_log_ids").unwrap_or_default(), known_logs)?;
        let productivity_score = segment
            .attribute("productivity_score")
            .map(parse_score)
            .transpose()?
            .unwrap_or_else(|| average_score_for_logs(&evidence_log_ids, known_logs));
        timeline_segments.push(DailyTimelineSegment {
            start: start.to_rfc3339(),
            end: end.to_rfc3339(),
            title,
            productivity_score,
            productivity_band: productivity_band_for_score(productivity_score).to_string(),
            evidence_log_ids,
        });
    }

    if timeline_segments.is_empty() {
        timeline_segments = fallback_timeline_segments(known_logs, period_start, period_end);
    }

    Ok(DailyReportDraft {
        rationale,
        todos_ongoing,
        todos_completed,
        notes,
        timeline_segments,
    })
}

pub fn fallback_daily_report(
    logs: &[DailyReportLog],
    period_start: DateTime<Utc>,
    period_end: DateTime<Utc>,
) -> DailyReportDraft {
    let known_logs = logs
        .iter()
        .cloned()
        .map(|log| (log.id.clone(), log))
        .collect::<BTreeMap<_, _>>();
    let strongest = logs
        .iter()
        .max_by_key(|log| log.productivity_score);
    let biggest_drag = logs
        .iter()
        .filter(|log| log.distraction_flag || log.productivity_score <= 35)
        .min_by_key(|log| log.productivity_score);
    let remember = build_fallback_remember(logs, strongest, biggest_drag);
    let summary = build_fallback_notes_summary(logs, strongest, biggest_drag);

    let todos_completed = dedupe_todos(
        logs
            .iter()
            .filter(|log| log.productivity_score >= 75 && !log.distraction_flag)
            .map(|log| DailyTodoItem {
                title: log.title.clone(),
                status: "completed".to_string(),
                evidence_log_ids: vec![log.id.clone()],
            })
            .collect::<Vec<_>>(),
    );
    let completed_titles = todos_completed
        .iter()
        .map(|item| item.title.clone())
        .collect::<BTreeSet<_>>();
    let todos_ongoing = dedupe_todos(
        logs
            .iter()
            .filter(|log| !completed_titles.contains(&log.title))
            .filter(|log| log.productivity_score < 75 || log.distraction_flag)
            .map(|log| DailyTodoItem {
                title: log.title.clone(),
                status: "ongoing".to_string(),
                evidence_log_ids: vec![log.id.clone()],
            })
            .collect::<Vec<_>>(),
    );

    DailyReportDraft {
        rationale: fallback_rationale(logs, strongest, biggest_drag),
        todos_ongoing: todos_ongoing.into_iter().take(4).collect(),
        todos_completed: todos_completed.into_iter().take(3).collect(),
        notes: DailyNotes { summary, remember },
        timeline_segments: fallback_timeline_segments(&known_logs, period_start, period_end),
    }
}

pub fn build_daily_report_content(
    logs: Vec<DailyReportLog>,
    draft: DailyReportDraft,
) -> DailyReportContent {
    let breakdown = compute_daily_score_breakdown(&logs, draft.todos_completed.len());
    DailyReportContent {
        score: (breakdown.focus + breakdown.duration + breakdown.completion).clamp(0.0, 10.0),
        breakdown,
        rationale: draft.rationale,
        logs,
        todos_ongoing: draft.todos_ongoing,
        todos_completed: draft.todos_completed,
        notes: draft.notes,
        timeline_segments: draft.timeline_segments,
    }
}

pub fn compute_daily_score_breakdown(logs: &[DailyReportLog], completed_count: usize) -> DailyScoreBreakdown {
    let total_minutes = logs.len() as f32 * 15.0;
    let weighted_score = if logs.is_empty() {
        0.0
    } else {
        logs.iter()
            .map(|log| log.productivity_score as f32 * 15.0)
            .sum::<f32>()
            / total_minutes.max(1.0)
    };
    let focus = ((weighted_score / 100.0) * 5.0 * 10.0).round() / 10.0;
    let duration = (((total_minutes.min(360.0) / 360.0) * 3.0) * 10.0).round() / 10.0;
    let completion = ((((completed_count.min(5) as f32) / 5.0) * 2.0) * 10.0).round() / 10.0;

    DailyScoreBreakdown {
        focus,
        duration,
        completion,
    }
}

pub fn render_daily_shadow_markdown(
    org_id: &str,
    user_id: &str,
    tz: &str,
    period_key: &str,
    period_start: DateTime<Utc>,
    period_end: DateTime<Utc>,
    content: &DailyReportContent,
) -> String {
    let mut out = String::new();
    out.push_str("# Daily Report\n\n");
    out.push_str(&format!("**Org:** {org_id}\n\n"));
    out.push_str(&format!("**User:** {user_id}\n\n"));
    out.push_str(&format!("**Timezone:** {tz}\n\n"));
    out.push_str(&format!("**Period:** {period_key}\n\n"));
    out.push_str(&format!(
        "**Window:** {} to {}\n\n",
        period_start.to_rfc3339(),
        period_end.to_rfc3339()
    ));

    let executive = vec![
        format!("Score: {:.1}/10", content.score),
        content.notes.summary.clone(),
        content.rationale.clone(),
    ];
    let completed = todo_lines(&content.todos_completed, "No completed items inferred.");
    let ongoing = todo_lines(&content.todos_ongoing, "No ongoing items inferred.");
    let blocked = vec!["No blocked items inferred.".to_string()];
    let themes = content
        .timeline_segments
        .iter()
        .take(4)
        .map(|segment| format!("{} ({})", segment.title, segment.productivity_band))
        .collect::<Vec<_>>();
    let highlights = content
        .logs
        .iter()
        .filter(|log| log.productivity_score >= 75)
        .take(4)
        .map(|log| format!("{} [{}]", log.title, log.window_start))
        .collect::<Vec<_>>();
    let evidence = content
        .logs
        .iter()
        .map(|log| format!("[{}-{}] {} (entry_id={})", log.window_start, log.window_end, log.summary, log.id))
        .collect::<Vec<_>>();
    let sections = BTreeMap::from([
        (Section::ExecutiveSummary, lines_or_default(executive, "No summary available.")),
        (Section::TasksCompleted, lines_or_default(completed, "No completed items inferred.")),
        (Section::TasksInProgress, lines_or_default(ongoing, "No ongoing items inferred.")),
        (Section::TasksBlocked, blocked),
        (Section::Themes, lines_or_default(themes, "No major themes identified.")),
        (
            Section::IntuitiveInsights,
            lines_or_default(content.notes.remember.clone(), "No notes captured."),
        ),
        (Section::Frustrations, vec!["No material frustrations inferred.".to_string()]),
        (Section::Bottlenecks, vec!["No major bottlenecks inferred.".to_string()]),
        (Section::Inefficiencies, vec!["No clear inefficiencies inferred.".to_string()]),
        (Section::AbandonedThreads, vec!["No abandoned threads inferred.".to_string()]),
        (Section::Rework, vec!["No rework inferred.".to_string()]),
        (Section::Highlights, lines_or_default(highlights, "No highlights captured.")),
        (Section::EvidenceIndex, lines_or_default(evidence, "No evidence entries captured.")),
    ]);

    for &section in report_markers::REQUIRED_SECTIONS {
        out.push_str(&report_markers::begin_marker(section));
        out.push('\n');
        for line in sections.get(&section).cloned().unwrap_or_default() {
            out.push_str("- ");
            out.push_str(line.trim());
            out.push('\n');
        }
        out.push_str(&report_markers::end_marker(section));
        out.push('\n');
        out.push('\n');
    }

    out
}

pub fn report_content_to_value(content: &DailyReportContent) -> Value {
    serde_json::to_value(content).unwrap_or_else(|_| json!({}))
}

pub fn report_content_from_value(value: &Value) -> Option<DailyReportContent> {
    serde_json::from_value(value.clone()).ok()
}

fn parse_todo_group(
    todos_node: Node<'_, '_>,
    group_name: &str,
    known_logs: &BTreeMap<String, DailyReportLog>,
) -> anyhow::Result<Vec<DailyTodoItem>> {
    let Some(group_node) = child(todos_node, group_name) else {
        return Ok(Vec::new());
    };
    let mut items = Vec::new();
    for item in group_node
        .children()
        .filter(|n| n.is_element() && n.has_tag_name("item"))
    {
        let title = child_text(item, "title").context("todo item title is required")?;
        let evidence_log_ids = parse_evidence_ids(item.attribute("evidence_log_ids").unwrap_or_default(), known_logs)?;
        items.push(DailyTodoItem {
            title,
            status: group_name.to_string(),
            evidence_log_ids,
        });
    }
    Ok(items)
}

fn fallback_timeline_segments(
    known_logs: &BTreeMap<String, DailyReportLog>,
    period_start: DateTime<Utc>,
    period_end: DateTime<Utc>,
) -> Vec<DailyTimelineSegment> {
    let mut out = Vec::new();
    for log in known_logs.values() {
        let start = parse_ts(&log.window_start).unwrap_or(period_start);
        let end = parse_ts(&log.window_end).unwrap_or(period_end);
        out.push(DailyTimelineSegment {
            start: start.to_rfc3339(),
            end: end.to_rfc3339(),
            title: log.title.clone(),
            productivity_score: log.productivity_score,
            productivity_band: log.productivity_band.clone(),
            evidence_log_ids: vec![log.id.clone()],
        });
    }
    merge_adjacent_timeline_segments(out)
}

pub fn merge_adjacent_timeline_segments(segments: Vec<DailyTimelineSegment>) -> Vec<DailyTimelineSegment> {
    let mut merged: Vec<DailyTimelineSegment> = Vec::new();
    for segment in segments {
        if let Some(last) = merged.last_mut() {
            let last_end = parse_ts(&last.end).ok();
            let current_start = parse_ts(&segment.start).ok();
            if last.title == segment.title
                && last.productivity_band == segment.productivity_band
                && last_end
                    .zip(current_start)
                    .map(|(end, start)| start - end <= Duration::minutes(15))
                    .unwrap_or(false)
            {
                last.end = segment.end.clone();
                for evidence_id in &segment.evidence_log_ids {
                    if !last.evidence_log_ids.contains(evidence_id) {
                        last.evidence_log_ids.push(evidence_id.clone());
                    }
                }
                continue;
            }
        }
        merged.push(segment);
    }
    merged
}

fn parse_evidence_ids(
    raw: &str,
    known_logs: &BTreeMap<String, DailyReportLog>,
) -> anyhow::Result<Vec<String>> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let normalized = Uuid::parse_str(trimmed)
            .map(|id| id.to_string())
            .unwrap_or_else(|_| trimmed.to_string());
        if !known_logs.contains_key(&normalized) {
            return Err(anyhow::anyhow!("unknown evidence_log_id {}", trimmed));
        }
        out.push(normalized);
    }
    Ok(out)
}

fn average_score_for_logs(ids: &[String], known_logs: &BTreeMap<String, DailyReportLog>) -> u8 {
    if ids.is_empty() {
        return 50;
    }
    let score = ids
        .iter()
        .filter_map(|id| known_logs.get(id))
        .map(|log| log.productivity_score as i64)
        .sum::<i64>()
        / ids.len() as i64;
    score.clamp(0, 100) as u8
}

fn extract_evidence(timeline_json: &Value) -> LogEvidence {
    let mut apps = BTreeSet::new();
    let mut window_titles = BTreeSet::new();
    let total_key_count = timeline_json
        .get("total_key_count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let screenshot_count = timeline_json
        .get("screenshot_count")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;

    if let Some(blocks) = timeline_json.get("blocks").and_then(Value::as_array) {
        for block in blocks {
            if let Some(app) = block.get("app_name").and_then(Value::as_str) {
                if !app.trim().is_empty() {
                    apps.insert(app.trim().to_string());
                }
            }
            if let Some(window_title) = block.get("window_title").and_then(Value::as_str) {
                if !window_title.trim().is_empty() {
                    window_titles.insert(window_title.trim().to_string());
                }
            }
        }
    }

    LogEvidence {
        apps: apps.into_iter().collect(),
        window_titles: window_titles.into_iter().collect(),
        total_key_count,
        screenshot_count,
    }
}

fn infer_distraction(evidence: &LogEvidence) -> bool {
    evidence
        .apps
        .iter()
        .chain(evidence.window_titles.iter())
        .any(|value| {
            let lower = value.to_lowercase();
            ["youtube", "reddit", "twitter", "x.com", "instagram", "tiktok", "netflix"]
                .iter()
                .any(|needle| lower.contains(needle))
        })
}

fn fallback_productivity_score(evidence: &LogEvidence, distraction_flag: bool) -> u8 {
    let mut score: u8 = 35;
    if evidence.total_key_count >= 120 {
        score = 90;
    } else if evidence.total_key_count >= 60 {
        score = 78;
    } else if evidence.total_key_count >= 20 {
        score = 64;
    } else if evidence.screenshot_count > 0 {
        score = 52;
    }
    if distraction_flag {
        score = score.saturating_sub(30);
    }
    score.clamp(0, 100)
}

fn fallback_title(evidence: &LogEvidence) -> String {
    if let Some(window_title) = evidence.window_titles.first() {
        return trim_sentence(window_title);
    }
    if let Some(app) = evidence.apps.first() {
        return format!("Worked in {}", trim_sentence(app));
    }
    "Captured activity".to_string()
}

fn productivity_band_for_score(score: u8) -> &'static str {
    match score {
        0..=24 => "distracted",
        25..=49 => "low",
        50..=74 => "steady",
        _ => "focused",
    }
}

fn child<'a>(node: Node<'a, 'a>, tag: &str) -> Option<Node<'a, 'a>> {
    node.children().find(|child| child.is_element() && child.has_tag_name(tag))
}

fn child_text(node: Node<'_, '_>, tag: &str) -> Option<String> {
    child(node, tag)
        .and_then(|value| value.text())
        .map(trim_sentence)
        .filter(|value| !value.is_empty())
}

fn children_text(node: Node<'_, '_>, container_tag: &str, child_tag: &str) -> Vec<String> {
    let Some(container) = child(node, container_tag) else {
        return Vec::new();
    };
    container
        .children()
        .filter(|child| child.is_element() && child.has_tag_name(child_tag))
        .filter_map(|child| child.text())
        .map(trim_sentence)
        .filter(|value| !value.is_empty())
        .collect()
}

fn trim_sentence(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn concise_summary(value: &str) -> String {
    let normalized = trim_sentence(value)
        .replace(" - ", ". ")
        .replace("•", ". ")
        .replace("—", ". ");
    let first_fragment = normalized
        .split(['\n', '.', ';'])
        .map(str::trim)
        .find(|fragment| !fragment.is_empty())
        .unwrap_or_default()
        .trim_start_matches('-')
        .trim()
        .to_string();
    if !first_fragment.is_empty() {
        let fragment = truncate_text(&first_fragment, 160);
        return ensure_sentence(fragment);
    }
    ensure_sentence(truncate_text(&normalized, 160))
}

fn build_fallback_notes_summary(
    logs: &[DailyReportLog],
    strongest: Option<&DailyReportLog>,
    biggest_drag: Option<&DailyReportLog>,
) -> String {
    if logs.is_empty() {
        return "No saved activity for this day.".to_string();
    }
    let tracked_minutes = logs.len() * 15;
    let strongest_text = strongest
        .map(|log| format!("Best block: {} at {}/100.", log.title, log.productivity_score))
        .unwrap_or_else(|| "No strong block was inferred.".to_string());
    let drag_text = biggest_drag
        .map(|log| format!("Main drag: {}.", log.title))
        .unwrap_or_else(|| "Distractions stayed limited.".to_string());
    format!(
        "{} tracked across {} saved windows. {} {}",
        format_minutes(tracked_minutes),
        logs.len(),
        strongest_text,
        drag_text
    )
}

fn build_fallback_remember(
    logs: &[DailyReportLog],
    strongest: Option<&DailyReportLog>,
    biggest_drag: Option<&DailyReportLog>,
) -> Vec<String> {
    let mut remember = Vec::new();
    if let Some(log) = strongest {
        remember.push(format!("Protect the setup behind {}.", log.title));
    }
    if let Some(log) = biggest_drag {
        remember.push(format!("Cut off {} earlier in the day.", log.title));
    }
    if logs.len() >= 12 {
        remember.push("You sustained enough volume to judge quality, not just effort.".to_string());
    }
    if remember.is_empty() {
        remember.push("Capture another clean block before drawing conclusions.".to_string());
    }
    remember.into_iter().map(|item| truncate_text(&item, 96)).collect()
}

fn fallback_rationale(
    logs: &[DailyReportLog],
    strongest: Option<&DailyReportLog>,
    biggest_drag: Option<&DailyReportLog>,
) -> String {
    if logs.is_empty() {
        return "No saved activity was available to score.".to_string();
    }
    let strongest_text = strongest
        .map(|log| format!("Strongest block: {}.", log.title))
        .unwrap_or_else(|| "No strong block was captured.".to_string());
    let drag_text = biggest_drag
        .map(|log| format!("Drag came from {}.", log.title))
        .unwrap_or_else(|| "No major distraction cluster was inferred.".to_string());
    format!(
        "Fallback inference from saved logs. {} {}",
        strongest_text,
        drag_text
    )
}

fn dedupe_todos(items: Vec<DailyTodoItem>) -> Vec<DailyTodoItem> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in items {
        let normalized = item.title.to_lowercase();
        if seen.insert(normalized) {
            out.push(item);
        }
    }
    out
}

fn truncate_text(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.trim().to_string();
    }
    format!("{}...", value.chars().take(max_chars.saturating_sub(3)).collect::<String>().trim())
}

fn ensure_sentence(value: String) -> String {
    let trimmed = value.trim().trim_matches('.').to_string();
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("{trimmed}.")
    }
}

fn format_minutes(total_minutes: usize) -> String {
    let hours = total_minutes / 60;
    let minutes = total_minutes % 60;
    if hours == 0 {
        format!("{minutes}m")
    } else if minutes == 0 {
        format!("{hours}h")
    } else {
        format!("{hours}h {minutes}m")
    }
}

fn parse_bool(value: &str) -> anyhow::Result<bool> {
    match value.trim().to_lowercase().as_str() {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        _ => Err(anyhow::anyhow!("invalid boolean {}", value)),
    }
}

fn parse_score(value: &str) -> anyhow::Result<u8> {
    let parsed = value.trim().parse::<i64>()?;
    Ok(parsed.clamp(0, 100) as u8)
}

fn parse_ts(value: &str) -> anyhow::Result<DateTime<Utc>> {
    Ok(DateTime::parse_from_rfc3339(value)?.with_timezone(&Utc))
}

fn lines_or_default(lines: Vec<String>, default: &str) -> Vec<String> {
    if lines.is_empty() {
        vec![default.to_string()]
    } else {
        lines
    }
}

fn todo_lines(todos: &[DailyTodoItem], default: &str) -> Vec<String> {
    if todos.is_empty() {
        return vec![default.to_string()];
    }
    todos
        .iter()
        .map(|todo| {
            if todo.evidence_log_ids.is_empty() {
                todo.title.clone()
            } else {
                format!("{} [{}]", todo.title, todo.evidence_log_ids.join(", "))
            }
        })
        .collect()
}

pub fn minute_of_day(ts: DateTime<Utc>, day_start: DateTime<Utc>) -> usize {
    let diff = ts - day_start;
    diff.num_minutes().clamp(0, 1439) as usize
}

pub fn minute_grid_for_logs(
    logs: &[DailyReportLog],
    period_start: DateTime<Utc>,
) -> Vec<Option<(String, u8)>> {
    let mut grid = vec![None; 1440];
    for log in logs {
        let start = parse_ts(&log.window_start).unwrap_or(period_start);
        let start_minute = minute_of_day(start, period_start);
        for offset in 0..15usize {
            let idx = (start_minute + offset).min(1439);
            grid[idx] = Some((log.id.clone(), log.productivity_score));
        }
    }
    grid
}

pub fn build_rationale(content: &DailyReportContent) -> String {
    format!(
        "Focus {:.1}, duration {:.1}, completion {:.1}. {}",
        content.breakdown.focus,
        content.breakdown.duration,
        content.breakdown.completion,
        content.notes.summary
    )
}

pub fn normalize_daily_logs(logs: Vec<DailyReportLog>) -> Vec<DailyReportLog> {
    let mut logs = logs;
    logs.sort_by(|left, right| left.window_start.cmp(&right.window_start));
    logs
}

pub fn hour_label(ts: &str) -> String {
    parse_ts(ts)
        .map(|dt| format!("{:02}:{:02}", dt.hour(), dt.minute()))
        .unwrap_or_else(|_| ts.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_log_analysis_xml() {
        let xml = r#"
        <analysis>
          <title>Implement API route</title>
          <summary>Updated the report endpoint.</summary>
          <productivity_score>84</productivity_score>
          <productivity_band>focused</productivity_band>
          <distraction_flag>false</distraction_flag>
        </analysis>
        "#;
        let analysis = parse_log_analysis_xml(xml, "", &json!({})).unwrap();
        assert_eq!(analysis.title, "Implement API route");
        assert_eq!(analysis.productivity_score, 84);
        assert!(!analysis.distraction_flag);
    }

    #[test]
    fn rejects_unknown_daily_evidence_ids() {
        let xml = r#"
        <daily_report>
          <rationale>Good day.</rationale>
          <notes><summary>Worked on reports.</summary><remember><item>Check worker</item></remember></notes>
          <todos>
            <ongoing><item evidence_log_ids="missing"><title>Finish report UI</title></item></ongoing>
            <completed></completed>
          </todos>
          <timeline>
            <segment start="2026-03-06T10:00:00Z" end="2026-03-06T10:15:00Z" evidence_log_ids="">
              <title>Reports</title>
            </segment>
          </timeline>
        </daily_report>
        "#;
        let known_logs = BTreeMap::new();
        let err = parse_daily_report_xml(
            xml,
            &known_logs,
            parse_ts("2026-03-06T00:00:00Z").unwrap(),
            parse_ts("2026-03-07T00:00:00Z").unwrap(),
        )
        .unwrap_err();
        assert!(err.to_string().contains("unknown evidence_log_id"));
    }

    #[test]
    fn computes_daily_score() {
        let logs = vec![
            DailyReportLog {
                id: "1".to_string(),
                window_start: "2026-03-06T09:00:00Z".to_string(),
                window_end: "2026-03-06T09:15:00Z".to_string(),
                title: "Deep work".to_string(),
                summary: "Worked".to_string(),
                productivity_score: 80,
                productivity_band: "focused".to_string(),
                distraction_flag: false,
            },
            DailyReportLog {
                id: "2".to_string(),
                window_start: "2026-03-06T09:15:00Z".to_string(),
                window_end: "2026-03-06T09:30:00Z".to_string(),
                title: "Deep work".to_string(),
                summary: "Worked".to_string(),
                productivity_score: 60,
                productivity_band: "steady".to_string(),
                distraction_flag: false,
            },
        ];
        let breakdown = compute_daily_score_breakdown(&logs, 2);
        assert_eq!(breakdown.focus, 3.5);
        assert_eq!(breakdown.duration, 0.3);
        assert_eq!(breakdown.completion, 0.8);
    }

    #[test]
    fn builds_minute_grid() {
        let logs = vec![DailyReportLog {
            id: "1".to_string(),
            window_start: "2026-03-06T00:15:00Z".to_string(),
            window_end: "2026-03-06T00:30:00Z".to_string(),
            title: "Focus".to_string(),
            summary: "Work".to_string(),
            productivity_score: 70,
            productivity_band: "steady".to_string(),
            distraction_flag: false,
        }];
        let grid = minute_grid_for_logs(&logs, parse_ts("2026-03-06T00:00:00Z").unwrap());
        assert!(grid[15].is_some());
        assert!(grid[29].is_some());
        assert!(grid[30].is_none());
    }

    #[test]
    fn fallback_daily_report_stays_compact() {
        let logs = vec![DailyReportLog {
            id: "1".to_string(),
            window_start: "2026-03-06T09:00:00Z".to_string(),
            window_end: "2026-03-06T09:15:00Z".to_string(),
            title: "Worked in Codex".to_string(),
            summary: "- 09:00 to 09:15: Very long bullet-heavy summary without a clean first sentence and with many distracting details".to_string(),
            productivity_score: 82,
            productivity_band: "focused".to_string(),
            distraction_flag: false,
        }];
        let draft = fallback_daily_report(
            &logs,
            parse_ts("2026-03-06T00:00:00Z").unwrap(),
            parse_ts("2026-03-07T00:00:00Z").unwrap(),
        );
        assert!(draft.notes.summary.len() < 140);
        assert_eq!(draft.todos_completed[0].title, "Worked in Codex");
        assert!(!draft.notes.remember.is_empty());
    }

    #[test]
    fn concise_summary_handles_bullets() {
        let summary = concise_summary(
            "- 08:00 to 08:15: Worked in Safari - 08:15 to 08:30: Switched back to Codex - 08:30 to 08:45: Another long explanation",
        );
        assert!(summary.len() < 170);
        assert!(summary.ends_with('.'));
    }
}
