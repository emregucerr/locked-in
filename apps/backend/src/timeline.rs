use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;

use export_jsonl::ExportRecord;

#[derive(Debug, Clone)]
pub struct ParsedWindow {
    pub screenshots: Vec<ScreenshotRec>,
    pub typing_segments: Vec<TypingRec>,
    pub key_events: Vec<KeyEventRec>,
}

#[derive(Debug, Clone)]
pub struct ScreenshotRec {
    pub id: String,
    pub ts: DateTime<Utc>,
    pub bundle_id: String,
    pub app_name: String,
    pub window_title: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TypingRec {
    pub id: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
    pub key_count: i64,
    pub bundle_id: String,
    pub app_name: String,
    pub window_title: Option<String>,
}

#[derive(Debug, Clone)]
pub struct KeyEventRec {
    pub segment_id: String,
    pub ts: DateTime<Utc>,
    pub text_repr: Option<String>,
    pub is_repeat: bool,
    pub redacted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Timeline {
    pub window_start: DateTime<Utc>,
    pub window_end: DateTime<Utc>,
    pub total_key_count: i64,
    pub screenshot_count: usize,
    pub blocks: Vec<TimelineBlock>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TimelineBlock {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub bundle_id: String,
    pub app_name: String,
    pub window_title: Option<String>,
    pub typing_key_count: i64,
    pub screenshot_ids: Vec<String>,
}

pub fn parse_events_jsonl(jsonl: &str, window_start: DateTime<Utc>, window_end: DateTime<Utc>) -> anyhow::Result<ParsedWindow> {
    let mut screenshots = Vec::new();
    let mut typing_segments = Vec::new();
    let mut key_events = Vec::new();

    for (idx, line) in jsonl.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let rec: ExportRecord = serde_json::from_str(line)
            .map_err(|e| anyhow::anyhow!("invalid jsonl line {}: {}", idx + 1, e))?;

        match rec {
            ExportRecord::Screenshot {
                id,
                ts,
                bundle_id,
                app_name,
                window_title,
                ..
            } => {
                let ts = parse_ts(&ts)?;
                // Half-open window: [window_start, window_end)
                if ts < window_start || ts >= window_end {
                    continue;
                }
                screenshots.push(ScreenshotRec {
                    id,
                    ts,
                    bundle_id,
                    app_name,
                    window_title,
                });
            }
            ExportRecord::TypingSegment {
                started_at,
                ended_at,
                id,
                bundle_id,
                app_name,
                window_title,
                ..
            } => {
                let started_at = parse_ts(&started_at)?;
                let ended_at = match ended_at {
                    Some(e) => parse_ts(&e)?,
                    None => window_end,
                };
                // Overlap test with half-open window.
                // Segment overlaps window iff it ends after start and starts before end.
                if ended_at <= window_start || started_at >= window_end {
                    continue;
                }
                let started_at = started_at.max(window_start);
                let ended_at = ended_at.min(window_end);
                typing_segments.push(TypingRec {
                    id,
                    started_at,
                    ended_at,
                    // We'll compute per-window counts from key_events below.
                    key_count: 0,
                    bundle_id,
                    app_name,
                    window_title,
                });
            }
            ExportRecord::KeyEvent {
                segment_id,
                ts,
                text_repr,
                is_repeat,
                redacted,
                ..
            } => {
                let ts = parse_ts(&ts)?;
                if ts < window_start || ts >= window_end {
                    continue;
                }
                key_events.push(KeyEventRec {
                    segment_id,
                    ts,
                    text_repr,
                    is_repeat,
                    redacted,
                });
            }
            _ => {}
        }
    }

    screenshots.sort_by_key(|s| s.ts);
    typing_segments.sort_by_key(|t| t.started_at);
    key_events.sort_by_key(|k| k.ts);

    // Derive per-window typing counts from key events. This avoids inflating totals when
    // typing segments overlap multiple report windows.
    {
        use std::collections::HashMap;
        let mut counts: HashMap<&str, i64> = HashMap::new();
        for k in &key_events {
            *counts.entry(k.segment_id.as_str()).or_insert(0) += 1;
        }
        for t in typing_segments.iter_mut() {
            t.key_count = counts.get(t.id.as_str()).copied().unwrap_or(0);
        }
    }

    Ok(ParsedWindow {
        screenshots,
        typing_segments,
        key_events,
    })
}

pub fn build_timeline(window_start: DateTime<Utc>, window_end: DateTime<Utc>, parsed: ParsedWindow) -> Timeline {
    let mut total_key_count: i64 = parsed.typing_segments.iter().map(|t| t.key_count).sum();

    // Group typing by (bundle_id, app_name, window_title).
    let mut typing_by_app: BTreeMap<(String, String, Option<String>), i64> = BTreeMap::new();
    for t in &parsed.typing_segments {
        *typing_by_app
            .entry((t.bundle_id.clone(), t.app_name.clone(), t.window_title.clone()))
            .or_insert(0) += t.key_count;
    }

    let mut blocks: Vec<TimelineBlock> = Vec::new();
    let mut current: Option<TimelineBlock> = None;
    let gap_threshold = Duration::minutes(3);

    for shot in parsed.screenshots {
        let key = (shot.bundle_id.clone(), shot.app_name.clone(), shot.window_title.clone());
        if let Some(mut cur) = current.take() {
            let same_app = cur.bundle_id == shot.bundle_id
                && cur.app_name == shot.app_name
                && cur.window_title == shot.window_title;
            let close_in_time = shot.ts - cur.end <= gap_threshold;

            if same_app && close_in_time {
                cur.end = shot.ts;
                cur.screenshot_ids.push(shot.id);
                current = Some(cur);
                continue;
            }

            blocks.push(cur);
        }

        let typing_key_count = typing_by_app.get(&key).copied().unwrap_or(0);
        current = Some(TimelineBlock {
            start: shot.ts,
            end: shot.ts,
            bundle_id: shot.bundle_id,
            app_name: shot.app_name,
            window_title: shot.window_title,
            typing_key_count,
            screenshot_ids: vec![shot.id],
        });
    }

    if let Some(cur) = current.take() {
        blocks.push(cur);
    }

    // If we had no screenshots in the window, we still want a single block using typing-only data.
    if blocks.is_empty() && !typing_by_app.is_empty() {
        // Pick the top typing app for a minimal block.
        if let Some(((bundle_id, app_name, window_title), keys)) = typing_by_app.iter().max_by_key(|(_, v)| *v) {
            blocks.push(TimelineBlock {
                start: window_start,
                end: window_end,
                bundle_id: bundle_id.clone(),
                app_name: app_name.clone(),
                window_title: window_title.clone(),
                typing_key_count: *keys,
                screenshot_ids: Vec::new(),
            });
        }
    }

    // If no typing segments were present, avoid misleading totals.
    if parsed.typing_segments.is_empty() {
        total_key_count = 0;
    }

    Timeline {
        window_start,
        window_end,
        total_key_count,
        screenshot_count: blocks.iter().map(|b| b.screenshot_ids.len()).sum(),
        blocks,
    }
}

pub fn timeline_to_prompt_text(t: &Timeline) -> String {
    let mut s = String::new();
    s.push_str("You are summarizing a user's desktop activity for the provided activity window.\n");
    s.push_str("Avoid guessing private content. Describe observable actions and likely task intent.\n\n");

    s.push_str(&format!(
        "Window: {} to {}\n",
        t.window_start.to_rfc3339(),
        t.window_end.to_rfc3339()
    ));
    s.push_str(&format!(
        "Stats: screenshots={}, total_keys={}\n\n",
        t.screenshot_count, t.total_key_count
    ));

    s.push_str("Timeline blocks (grouped by app/window):\n");
    for b in &t.blocks {
        let title = b
            .window_title
            .as_deref()
            .filter(|w| !w.trim().is_empty())
            .unwrap_or("<no window title>");
        s.push_str(&format!(
            "- {} to {}: {} | {} | keys~{} | screenshots={}\n",
            b.start.to_rfc3339(),
            b.end.to_rfc3339(),
            b.app_name,
            title,
            b.typing_key_count,
            b.screenshot_ids.len()
        ));
    }
    s
}

fn parse_ts(ts: &str) -> anyhow::Result<DateTime<Utc>> {
    Ok(DateTime::parse_from_rfc3339(ts)?.with_timezone(&Utc))
}

#[derive(Debug, Clone)]
pub enum PromptGroup {
    Screenshot {
        ts: DateTime<Utc>,
        app_name: String,
        window_title: Option<String>,
        screenshot_id: String,
    },
    Typing {
        started_at: DateTime<Utc>,
        ended_at: DateTime<Utc>,
        app_name: String,
        window_title: Option<String>,
        key_count: i64,
        value: String,
        redacted_keys: usize,
    },
}

pub fn parsed_window_to_prompt_groups(parsed: &ParsedWindow) -> Vec<PromptGroup> {
    use std::collections::HashMap;

    let mut keys_by_segment: HashMap<&str, Vec<&KeyEventRec>> = HashMap::new();
    for k in &parsed.key_events {
        keys_by_segment
            .entry(k.segment_id.as_str())
            .or_default()
            .push(k);
    }
    for v in keys_by_segment.values_mut() {
        v.sort_by_key(|k| k.ts);
    }

    #[derive(Clone)]
    struct E {
        ts: DateTime<Utc>,
        kind_order: u8, // screenshot before typing at same timestamp
        g: PromptGroup,
    }

    let mut events: Vec<E> = Vec::with_capacity(parsed.screenshots.len() + parsed.typing_segments.len());

    for s in &parsed.screenshots {
        events.push(E {
            ts: s.ts,
            kind_order: 0,
            g: PromptGroup::Screenshot {
                ts: s.ts,
                app_name: s.app_name.clone(),
                window_title: s.window_title.clone(),
                screenshot_id: s.id.clone(),
            },
        });
    }

    for t in &parsed.typing_segments {
        let keys = keys_by_segment.get(t.id.as_str()).cloned().unwrap_or_default();
        let mut redacted_keys = 0_usize;
        let mut value = String::new();
        for k in keys {
            if k.redacted {
                redacted_keys += 1;
                continue;
            }
            let Some(raw) = k.text_repr.as_deref() else {
                continue;
            };
            value.push_str(&normalize_key_text(raw));
        }

        let value = compact_and_truncate(&value, 256);

        events.push(E {
            ts: t.started_at,
            kind_order: 1,
            g: PromptGroup::Typing {
                started_at: t.started_at,
                ended_at: t.ended_at,
                app_name: t.app_name.clone(),
                window_title: t.window_title.clone(),
                key_count: t.key_count,
                value,
                redacted_keys,
            },
        });
    }

    events.sort_by(|a, b| a.ts.cmp(&b.ts).then_with(|| a.kind_order.cmp(&b.kind_order)));
    events.into_iter().map(|e| e.g).collect()
}

fn normalize_key_text(raw: &str) -> String {
    // `rdev` uses human-friendly names for non-printables (ex: "Space").
    if raw.chars().count() == 1 {
        return raw.to_string();
    }
    match raw.to_ascii_lowercase().as_str() {
        "space" => " ".to_string(),
        "tab" => "\t".to_string(),
        "enter" | "return" => "\n".to_string(),
        "backspace" => "<BS>".to_string(),
        "escape" => "<ESC>".to_string(),
        other => format!("<{}>", other),
    }
}

fn compact_and_truncate(s: &str, max_len: usize) -> String {
    let mut out = s.replace('\r', "");
    // Keep prompt mostly single-line per segment; newlines are noisy.
    out = out.replace('\n', "\\n");
    out = out.replace('\t', "\\t");
    // Avoid extremely long typing dumps.
    if out.len() > max_len {
        out.truncate(max_len);
        out.push_str("...(truncated)");
    }
    if out.trim().is_empty() {
        "<no text captured>".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, Utc};
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_and_builds_timeline() {
        let start = Utc::now();
        let end = start + Duration::minutes(15);
        let s1 = start + Duration::minutes(1);
        let s2 = start + Duration::minutes(2);

        let lines = vec![
            json!({
              "type":"screenshot",
              "id":"shot-1",
              "ts": s1.to_rfc3339(),
              "display_id":1,
              "image_path":"",
              "sha256":"",
              "width":100,
              "height":100,
              "bytes":1234,
              "context_ref":"ctx",
              "bundle_id":"com.example",
              "app_name":"ExampleApp",
              "window_title":"Window"
            }),
            json!({
              "type":"screenshot",
              "id":"shot-2",
              "ts": s2.to_rfc3339(),
              "display_id":1,
              "image_path":"",
              "sha256":"",
              "width":100,
              "height":100,
              "bytes":1234,
              "context_ref":"ctx",
              "bundle_id":"com.example",
              "app_name":"ExampleApp",
              "window_title":"Window"
            }),
            json!({
              "type":"typing_segment",
              "id":"seg",
              "started_at": s1.to_rfc3339(),
              "ended_at": s2.to_rfc3339(),
              "context_ref":"ctx",
              "key_count":42,
              "close_reason": null,
              "bundle_id":"com.example",
              "app_name":"ExampleApp",
              "window_title":"Window"
            }),
        ];
        let jsonl = lines
            .into_iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join("\n");

        let parsed = parse_events_jsonl(&jsonl, start, end).expect("parse should succeed");
        assert_eq!(parsed.screenshots.len(), 2);
        assert_eq!(parsed.typing_segments.len(), 1);
        assert_eq!(parsed.key_events.len(), 0);

        let tl = build_timeline(start, end, parsed);
        assert_eq!(tl.screenshot_count, 2);
        // Total typing is derived from key events in-window; this fixture has none.
        assert_eq!(tl.total_key_count, 0);
        assert_eq!(tl.blocks.len(), 1);

        let prompt = timeline_to_prompt_text(&tl);
        assert!(prompt.contains("ExampleApp"));
        assert!(prompt.contains("total_keys=0"));
    }

    #[test]
    fn prompt_groups_are_ordered_and_include_typing_value() {
        let start = Utc::now();
        let end = start + Duration::minutes(15);
        let s1 = start + Duration::minutes(1);
        let s2 = start + Duration::minutes(2);

        let lines = vec![
            json!({
              "type":"typing_segment",
              "id":"seg-1",
              "started_at": s1.to_rfc3339(),
              "ended_at": s2.to_rfc3339(),
              "context_ref":"ctx",
              "key_count":3,
              "close_reason": null,
              "bundle_id":"com.example",
              "app_name":"ExampleApp",
              "window_title":"Window"
            }),
            json!({
              "type":"key_event",
              "id":"k1",
              "segment_id":"seg-1",
              "ts": (s1 + Duration::seconds(1)).to_rfc3339(),
              "key_code": 0,
              "modifiers": 0,
              "text_repr": "a",
              "is_repeat": false,
              "redacted": false
            }),
            json!({
              "type":"key_event",
              "id":"k2",
              "segment_id":"seg-1",
              "ts": (s1 + Duration::seconds(2)).to_rfc3339(),
              "key_code": 0,
              "modifiers": 0,
              "text_repr": "Space",
              "is_repeat": false,
              "redacted": false
            }),
            json!({
              "type":"key_event",
              "id":"k3",
              "segment_id":"seg-1",
              "ts": (s1 + Duration::seconds(3)).to_rfc3339(),
              "key_code": 0,
              "modifiers": 0,
              "text_repr": "b",
              "is_repeat": false,
              "redacted": false
            }),
        ];
        let jsonl = lines
            .into_iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join("\n");

        let parsed = parse_events_jsonl(&jsonl, start, end).expect("parse should succeed");
        let groups = parsed_window_to_prompt_groups(&parsed);
        assert_eq!(groups.len(), 1);

        let PromptGroup::Typing { value, .. } = &groups[0] else {
            panic!("expected typing group");
        };
        assert!(value.contains("a"));
        assert!(value.contains("b"));
    }

    #[test]
    fn end_is_exclusive() {
        let start = Utc::now();
        let end = start + Duration::minutes(15);
        let at_end = end;

        let jsonl = vec![
            json!({
              "type":"screenshot",
              "id":"shot-end",
              "ts": at_end.to_rfc3339(),
              "display_id":1,
              "image_path":"",
              "sha256":"",
              "width":100,
              "height":100,
              "bytes":1234,
              "context_ref":"ctx",
              "bundle_id":"com.example",
              "app_name":"ExampleApp",
              "window_title":"Window"
            })
            .to_string(),
        ]
        .join("\n");

        let parsed = parse_events_jsonl(&jsonl, start, end).expect("parse should succeed");
        assert_eq!(parsed.screenshots.len(), 0);
    }
}
