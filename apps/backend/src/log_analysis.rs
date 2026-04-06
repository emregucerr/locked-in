use std::collections::BTreeSet;

use anyhow::Context;
use roxmltree::{Document, Node};
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
