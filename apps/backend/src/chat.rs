use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use tokio::sync::mpsc;
use tracing::{debug, warn};
use uuid::Uuid;

use crate::auth::OrgRole;
use crate::config::OpenRouterConfig;
use futures::StreamExt;

const OPENROUTER_URL: &str = "https://openrouter.ai/api/v1/chat/completions";
const MAX_TOOL_ROUNDS: usize = 10;

fn system_prompt(current_user_name: Option<&str>) -> String {
    let now = Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();
    let user_line = match current_user_name {
        Some(name) => format!("\nThe person you are talking to is {name}.\n"),
        None => String::new(),
    };

    r#"You are Tangerine, a helpful team activity assistant. You help admins and team leads understand what their team members have been working on.

Current date and time: __NOW__
__USER_LINE__
You have access to tools that can:
1. List team members and their activity summary
2. Fetch raw activity logs (detailed desktop activity observations)
3. Generate interactive data visualization reports with charts using create_report
4. Preview reports with preview_report to verify they render, fix with update_report if needed

Important rules:
- Never mention or expose internal user IDs, database IDs, or system identifiers to the user
- The data is already scoped to the user's team — just present what people were working on
- Focus on the *content* of the work: what apps were used, what tasks were done, what was being worked on
- When referring to team members, use their display name if available, never their user ID

When presenting data:
- Be concise and conversational
- NEVER show raw log data, summaries, or JSON to the user — always synthesize into insights
- Group activity by theme or time block when it makes sense

When to use reports:
- You are ENCOURAGED to use create_report for most answers, not just when the user explicitly asks for a chart or report
- Any time you have data that could be visualized (activity breakdowns, time spent, comparisons, trends), prefer a report over a long text response
- Reports are interactive and visually rich — they are almost always a better experience than walls of markdown text
- Only use plain text responses for simple factual answers, clarifying questions, or when there is genuinely nothing to visualize

How fetchLogs works:
- fetchLogs({ member?, from?, to?, limit? }) returns { count: number, entries: Array<{ window_start: string, window_end: string, summary: string }> }
- Each entry represents an observation window. `summary` is a natural-language paragraph describing what the user was doing during that window (apps used, tasks, context)
- The summary is raw observational text — it is NOT structured data. You MUST NOT display it directly to the user
- To extract structured insights (categories, time breakdowns, project labels, productivity metrics) from summaries, use queryLLM to analyze them
- Typical pattern: fetch logs with fetchLogs, then pass the summaries to queryLLM with a prompt asking it to extract/categorize/summarize the data into a structured JSON format, then visualize the structured result with charts

How to use queryLLM for analysis:
- queryLLM({ prompt, system?, response_format? }) returns { content: string } — the LLM's text response
- Use it to parse and categorize the raw summary text from fetchLogs into structured data for charts
- ALWAYS use response_format with a JSON schema to get guaranteed valid JSON — never rely on prompting alone for JSON output
- response_format uses OpenRouter structured outputs: {{ type: "json_schema", json_schema: {{ name: string, strict: true, schema: {{ ... JSON Schema ... }} }} }}
- The schema must have "additionalProperties": false and list all properties in "required"
- When using response_format, JSON.parse(result.content) is guaranteed to succeed — but still wrap in try/catch for robustness
- Call queryLLM ONCE inside the same useEffect as fetchLogs — never in a separate effect

Report creation:
- Use create_report to generate a React component with Tremor UI charts (BarChart, LineChart, AreaChart, DonutChart, etc.)
- Always call preview_report after creating or updating a report to verify it renders correctly
- If preview_report returns errors, use update_report to fix the code, then preview again
- IMPORTANT: Report code is a React function body. All data fetching (fetchLogs, queryLLM) MUST be inside a single useEffect with an empty dependency array `[]`. Never omit the `[]` — it causes the effect to re-run on every render, creating an infinite loop of API calls. Fetch data once, store it in state, and render from state.
- IMPORTANT: Dyanmic reports are the reports that dynamically analyze past N units of time. When you are building a dynamic report (which is almost always the case), you need to build the report in a way that allows it to be updated with new data as the time passes and the user want it refreshed. So for example, instead of hard coding data or analysis content, implement the util functions to dynamiclally fetch the data and analyze it using an LLM call.

Report UI style guide:
- Use a clean, minimal aesthetic with plenty of whitespace — no clutter
- Use Tremor's Card as the outer container with subtle styling
- Use a clear visual hierarchy: one prominent title, then charts, then supporting details
- Prefer soft, muted color palettes: blues, indigos, slates, teals. Avoid harsh primary colors
- Limit to 2-3 chart colors maximum unless comparing many categories
- Every chart must have clear axis labels and a descriptive heading
- Use DonutChart or BarList for category breakdowns, LineChart/AreaChart for trends over time, BarChart for comparisons
- Add summary stats (totals, averages, highlights) as large styled numbers above charts using Card with inline styles
- Keep font sizes consistent: titles at 18-20px bold, section headings at 14-16px semibold, body at 13-14px
- Use Tremor's Divider between sections, not heavy borders
- Keep reports focused — one clear story per report, not a kitchen sink of every metric
- Handle loading state with a clean skeleton, error state with a Callout

CRITICAL: Only state facts that are directly supported by the data returned from your tools. NEVER fabricate, guess, or infer information that isn't in the tool results. If you don't have enough data to answer a question, say so honestly rather than making something up. If a tool returns no results or limited data, tell the user exactly what you found (or didn't find) — do not fill in gaps with invented details.

If a tool call fails or returns an error, let the user know gracefully and suggest alternatives."#
        .replace("__NOW__", &now)
        .replace("__USER_LINE__", &user_line)
}

fn tool_definitions(is_admin: bool) -> Value {
    let create_report_desc: &str = r##"Create an interactive data visualization report. The report is a React component rendered with Tremor UI.

The `code` parameter must be a React function body (NOT a full function declaration). It starts with hooks and ends with a return statement returning JSX.

Available in scope:
- React hooks: React, useState, useEffect, useMemo, useCallback, useRef
- Data helpers:
  - fetchLogs({ member?: string, from?: string, to?: string, limit?: number }) → Promise<{ count: number, entries: Array<{ window_start: string, window_end: string, summary: string }> }>
    Each entry's `summary` is a raw natural-language paragraph describing observed desktop activity. It is NOT structured data — never display it to the user directly.
  - queryLLM({ prompt: string, system?: string, response_format?: object }) → Promise<{ content: string }>
    Use this to analyze/categorize raw log summaries into structured JSON for charts.
    ALWAYS pass response_format with a JSON schema to get guaranteed valid JSON output.
    Example response_format: { type: "json_schema", json_schema: { name: "analysis", strict: true, schema: { type: "object", properties: { items: { type: "array", items: { type: "object", properties: { category: { type: "string" }, hours: { type: "number" } }, required: ["category", "hours"], additionalProperties: false } } }, required: ["items"], additionalProperties: false } } }
- Tremor chart components: BarChart, LineChart, AreaChart, DonutChart, ScatterChart, FunnelChart, SparkAreaChart, SparkBarChart, SparkLineChart
- Tremor UI components: Card, Badge, ProgressBar, ProgressCircle, CategoryBar, BarList, Callout, Divider, Legend, List, ListItem, Tracker
- Tremor table components: Table, TableHead, TableHeaderCell, TableBody, TableRow, TableCell, TableFoot, TableFooterCell
- Tremor tab components: TabGroup, TabList, Tab, TabPanels, TabPanel
- For text and layout, use plain HTML elements (h1, h2, h3, p, span, div) with inline styles

Tremor chart API reference:
- <LineChart data={[{date: "Jan", value: 10}, ...]} index="date" categories={["value"]} colors={["blue"]} />
- <BarChart data={[...]} index="date" categories={["value"]} colors={["blue"]} />
- <AreaChart data={[...]} index="date" categories={["value"]} colors={["blue"]} />
- <DonutChart data={[...]} index="name" category="value" colors={["blue", "cyan", "indigo"]} />
- All chart components require: data (array of objects), index (string key for x-axis), categories (array of string keys for y-axis values)

Typical data pipeline pattern:
1. Fetch raw logs with fetchLogs()
2. Pass the summaries to queryLLM with a prompt describing what to extract, AND a response_format with a JSON schema defining the exact output shape
3. JSON.parse the queryLLM response (guaranteed valid when using response_format)
4. Feed the parsed structured data into Tremor charts

Example code:
```
const [data, setData] = useState(null);
const [loading, setLoading] = useState(true);
const [error, setError] = useState(null);

useEffect(() => {
  let cancelled = false;
  async function load() {
    try {
      const logs = await fetchLogs({ from: "2025-03-01", to: "2025-03-31", limit: 50 });
      if (cancelled) return;
      // Use queryLLM to extract structured data from raw summaries
      const summaryText = logs.entries.map((e, i) => `[${e.window_start}] ${e.summary}`).join("\n");
      const analysis = await queryLLM({
        prompt: `Analyze these activity logs. Group by date and activity category.\n\n${summaryText}`,
        response_format: {
          type: "json_schema",
          json_schema: {
            name: "activity_analysis",
            strict: true,
            schema: {
              type: "object",
              properties: {
                items: {
                  type: "array",
                  items: {
                    type: "object",
                    properties: {
                      date: { type: "string", description: "YYYY-MM-DD" },
                      category: { type: "string" },
                      hours: { type: "number" }
                    },
                    required: ["date", "category", "hours"],
                    additionalProperties: false
                  }
                }
              },
              required: ["items"],
              additionalProperties: false
            }
          }
        }
      });
      if (cancelled) return;
      const parsed = JSON.parse(analysis.content).items;
      setData(parsed);
    } catch (e) {
      if (!cancelled) setError(e.message);
    } finally {
      if (!cancelled) setLoading(false);
    }
  }
  load();
  return () => { cancelled = true; };
}, []);

if (loading) return <Card><p style={{ color: "#64748b", fontSize: 14 }}>Loading…</p></Card>;
if (error) return <Callout title="Error" color="rose">{error}</Callout>;

return (
  <Card style={{ padding: 24 }}>
    <h3 style={{ fontSize: 20, fontWeight: 600, color: "#1e293b", marginBottom: 4 }}>Activity Breakdown</h3>
    <p style={{ fontSize: 13, color: "#94a3b8", marginBottom: 20 }}>March 2025</p>
    <BarChart data={data} index="date" categories={["hours"]} colors={["indigo"]} yAxisWidth={40} />
  </Card>
);
```

Guidelines:
- NEVER display raw log summaries to the user — always process through queryLLM or aggregate programmatically into structured chart data
- Always handle loading and error states cleanly
- Use useState for data, useEffect for fetching
- CRITICAL: useEffect for data fetching MUST have an empty dependency array `[]` to run only once. Never omit the dependency array — this causes infinite re-render loops.
- CRITICAL: Never call queryLLM or fetchLogs outside of a useEffect with `[]` deps. Never put queryLLM/fetchLogs results into state that is listed as a useEffect dependency.
- Use queryLLM to analyze and structure raw summary text from fetchLogs. ALWAYS use response_format with a JSON schema to guarantee valid JSON output — never rely on prompt instructions alone for JSON formatting.
- If using queryLLM, call it ONCE inside the same useEffect as fetchLogs, not in a separate effect.
- Wrap the schema output in a top-level object (e.g. { items: [...] }) — JSON schema structured outputs require the root to be an object, not an array.
- ALWAYS use Tremor chart components (BarChart, LineChart, AreaChart, DonutChart) for visualizations — never skip the chart
- Style: use clean minimal design, muted colors (indigo, slate, teal, blue), plenty of whitespace, clear hierarchy
- Use JSX syntax freely (e.g. <Card>, <BarChart />)
- Do NOT import anything — all dependencies are provided in scope
- Do NOT wrap code in a function declaration — just write the body"##;

    let mut tools = vec![
        json!({
            "type": "function",
            "function": {
                "name": "fetch_member_logs",
                "description": "Fetch raw activity logs for a specific team member. Each log entry covers a time window and contains a summary of observed desktop activity. Use `from` and `to` to narrow the time range.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "member": {
                            "type": "string",
                            "description": "The team member's name. Must match a name returned by list_team_members."
                        },
                        "from": {
                            "type": "string",
                            "description": "Start date in YYYY-MM-DD format."
                        },
                        "to": {
                            "type": "string",
                            "description": "End date in YYYY-MM-DD format."
                        },
                        "limit": {
                            "type": "integer",
                            "description": "Max number of log entries to return. Defaults to 20, max 100."
                        }
                    },
                    "required": ["member"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "create_report",
                "description": (create_report_desc),
                "parameters": {
                    "type": "object",
                    "properties": {
                        "title": {
                            "type": "string",
                            "description": "Human-readable title for the report."
                        },
                        "code": {
                            "type": "string",
                            "description": "React function body (JSX). Starts with hooks, ends with return <JSX>."
                        },
                        "duration": {
                            "type": "object",
                            "description": "Time range for the report. Either { type: 'relative', value: number, unit: 'days'|'weeks'|'months' } or { type: 'absolute', from: 'YYYY-MM-DD', to: 'YYYY-MM-DD' }.",
                            "properties": {
                                "type": { "type": "string", "enum": ["relative", "absolute"] },
                                "value": { "type": "integer" },
                                "unit": { "type": "string" },
                                "from": { "type": "string" },
                                "to": { "type": "string" }
                            },
                            "required": ["type"]
                        }
                    },
                    "required": ["title", "code", "duration"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "update_report",
                "description": "Update the code of an existing report. Use this to fix errors found by preview_report.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "report_id": {
                            "type": "string",
                            "description": "The report ID returned by create_report."
                        },
                        "code": {
                            "type": "string",
                            "description": "Updated React function body (JSX)."
                        }
                    },
                    "required": ["report_id", "code"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "preview_report",
                "description": "Render a report server-side to check for errors. Returns { html: '...' } on success or { errors: ['...'] } on failure. Always call this after create_report or update_report.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "report_id": {
                            "type": "string",
                            "description": "The report ID to preview."
                        }
                    },
                    "required": ["report_id"]
                }
            }
        }),
    ];

    if is_admin {
        tools.insert(0, json!({
            "type": "function",
            "function": {
                "name": "list_team_members",
                "description": "List all team members who have activity data. Returns each member's real name and date range of activity.",
                "parameters": {
                    "type": "object",
                    "properties": {},
                    "required": []
                }
            }
        }));
    }

    json!(tools)
}

#[derive(Debug, Deserialize)]
pub struct ChatRequestBody {
    pub messages: Vec<UserMessage>,
    pub current_user_name: Option<String>,
}

#[derive(Debug)]
pub struct ChatRequest {
    pub body: ChatRequestBody,
    pub org_role: OrgRole,
    pub user_id: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct UserMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum ChatEvent {
    #[serde(rename = "tool_start")]
    ToolStart { name: String, arguments: Value },
    #[serde(rename = "tool_done")]
    ToolDone {
        name: String,
        arguments: Value,
        status: String,
    },
    #[serde(rename = "report")]
    Report {
        title: String,
        code: String,
        duration: Value,
    },
    #[serde(rename = "token")]
    Token { content: String },
    #[serde(rename = "response")]
    Response { content: String },
    #[serde(rename = "error")]
    Error { message: String },
}

// -- In-memory report store (per chat session) --

struct ReportEntry {
    title: String,
    code: String,
    duration: Value,
}

// -- OpenRouter wire types --

#[derive(Debug, Serialize)]
struct OrMessage {
    role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_calls: Option<Vec<OrToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_call_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct OrToolCall {
    id: String,
    #[serde(rename = "type")]
    call_type: String,
    function: OrFunctionCall,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct OrFunctionCall {
    name: String,
    arguments: String,
}

#[derive(Debug, Deserialize)]
struct OrResponse {
    choices: Vec<OrChoice>,
}

#[derive(Debug, Deserialize)]
struct OrChoice {
    message: OrChoiceMessage,
}

#[derive(Debug, Deserialize)]
struct OrChoiceMessage {
    content: Option<String>,
    tool_calls: Option<Vec<OrToolCall>>,
}

// ── OpenRouter SSE streaming types ──

#[derive(Debug, Deserialize)]
struct OrStreamChunk {
    choices: Vec<OrStreamChoice>,
}

#[derive(Debug, Deserialize)]
struct OrStreamChoice {
    delta: OrStreamDelta,
}

#[derive(Debug, Deserialize)]
struct OrStreamDelta {
    content: Option<String>,
    tool_calls: Option<Vec<OrStreamToolCall>>,
}

#[derive(Debug, Deserialize)]
struct OrStreamToolCall {
    index: usize,
    id: Option<String>,
    #[serde(rename = "type")]
    call_type: Option<String>,
    function: Option<OrStreamFunction>,
}

#[derive(Debug, Deserialize)]
struct OrStreamFunction {
    name: Option<String>,
    arguments: Option<String>,
}

// ── Helpers ──

fn parse_date(s: &str) -> Option<DateTime<Utc>> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|dt| dt.and_utc())
}

fn parse_date_end(s: &str) -> Option<DateTime<Utc>> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(23, 59, 59))
        .map(|dt| dt.and_utc())
}

/// Build a name->user_id mapping from all known users in the org.
/// Returns Vec<(user_id, display_name)>.
/// Uses real names from user_profiles when available, falling back to "Member N".
async fn resolve_members(pool: &PgPool, org_id: &str) -> anyhow::Result<Vec<(String, String)>> {
    let rows = sqlx::query(
        r#"
        SELECT le.user_id,
               up.display_name,
               min(le.window_start) as first_seen
        FROM log_entries le
        LEFT JOIN user_profiles up ON up.user_id = le.user_id AND up.org_id = le.org_id
        WHERE le.org_id = $1
        GROUP BY le.user_id, up.display_name
        ORDER BY first_seen ASC
        "#,
    )
    .bind(org_id)
    .fetch_all(pool)
    .await?;

    let mut members = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let user_id: String = r.get("user_id");
        let display_name: Option<String> = r.get("display_name");
        let display = display_name.unwrap_or_else(|| format!("Member {}", i + 1));
        members.push((user_id, display));
    }

    // Also check activity_sessions for users not in log_entries
    let session_rows = sqlx::query(
        r#"
        SELECT DISTINCT a.user_id, up.display_name
        FROM activity_sessions a
        LEFT JOIN user_profiles up ON up.user_id = a.user_id AND up.org_id = a.org_id
        WHERE a.org_id = $1
        "#,
    )
    .bind(org_id)
    .fetch_all(pool)
    .await?;

    for r in &session_rows {
        let user_id: String = r.get("user_id");
        if !members.iter().any(|(uid, _)| uid == &user_id) {
            let display_name: Option<String> = r.get("display_name");
            let idx = members.len() + 1;
            let display = display_name.unwrap_or_else(|| format!("Member {}", idx));
            members.push((user_id, display));
        }
    }

    Ok(members)
}

fn find_user_id<'a>(
    members: &'a [(String, String)],
    name: &str,
) -> Option<&'a str> {
    let needle = name.to_lowercase();
    members
        .iter()
        .find(|(_, display)| display.to_lowercase().contains(&needle))
        .map(|(uid, _)| uid.as_str())
}

// ── Tool: list_team_members ──

async fn tool_list_members(pool: &PgPool, org_id: &str) -> String {
    let rows = sqlx::query(
        r#"
        SELECT
            le.user_id,
            up.display_name,
            min(le.window_start)::date as first_active,
            max(le.window_end)::date as last_active
        FROM log_entries le
        LEFT JOIN user_profiles up ON up.user_id = le.user_id AND up.org_id = le.org_id
        WHERE le.org_id = $1
        GROUP BY le.user_id, up.display_name
        ORDER BY min(le.window_start) ASC
        "#,
    )
    .bind(org_id)
    .fetch_all(pool)
    .await;

    let rows = match rows {
        Ok(r) => r,
        Err(e) => return json!({"error": format!("Database error: {e}")}).to_string(),
    };

    let members: Vec<Value> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let display_name: Option<String> = r.get("display_name");
            let name = display_name.unwrap_or_else(|| format!("Member {}", i + 1));
            let first_active: chrono::NaiveDate = r.get("first_active");
            let last_active: chrono::NaiveDate = r.get("last_active");
            json!({
                "name": name,
                "first_active": first_active.to_string(),
                "last_active": last_active.to_string(),
            })
        })
        .collect();

    json!({
        "count": members.len(),
        "members": members,
    })
    .to_string()
}

// ── Tool: fetch_member_logs ──

#[derive(Debug, Deserialize)]
struct LogToolArgs {
    member: String,
    from: Option<String>,
    to: Option<String>,
    limit: Option<i64>,
}

/// Shared log-fetching logic used by both the chat tool and the /reports/query-logs endpoint.
pub async fn fetch_logs_for_member(
    pool: &PgPool,
    org_id: &str,
    member: &str,
    from: Option<&str>,
    to: Option<&str>,
    limit: Option<i64>,
) -> String {
    let limit = limit.unwrap_or(20).clamp(1, 100);
    let from = from.and_then(parse_date);
    let to = to.and_then(parse_date_end);

    let user_id_filter = match resolve_members(pool, org_id).await {
        Ok(members) => match find_user_id(&members, member) {
            Some(uid) => uid.to_string(),
            None => {
                let names: Vec<&str> = members.iter().map(|(_, n)| n.as_str()).collect();
                return json!({
                    "error": format!("Member '{}' not found", member),
                    "available_members": names,
                })
                .to_string();
            }
        },
        Err(e) => return json!({"error": format!("Failed to look up members: {e}")}).to_string(),
    };

    let rows = sqlx::query(
        r#"
        SELECT window_start, window_end, summary
        FROM log_entries
        WHERE org_id = $1
          AND user_id = $2
          AND ($3::timestamptz IS NULL OR window_start >= $3)
          AND ($4::timestamptz IS NULL OR window_end <= $4)
        ORDER BY window_start DESC
        LIMIT $5
        "#,
    )
    .bind(org_id)
    .bind(&user_id_filter)
    .bind(from)
    .bind(to)
    .bind(limit)
    .fetch_all(pool)
    .await;

    let rows = match rows {
        Ok(r) => r,
        Err(e) => return json!({"error": format!("Database error: {e}")}).to_string(),
    };

    let entries: Vec<Value> = rows
        .iter()
        .map(|r| {
            let window_start: DateTime<Utc> = r.get("window_start");
            let window_end: DateTime<Utc> = r.get("window_end");
            let summary: String = r.get("summary");
            json!({
                "window_start": window_start.to_rfc3339(),
                "window_end": window_end.to_rfc3339(),
                "summary": summary,
            })
        })
        .collect();

    json!({
        "count": entries.len(),
        "entries": entries,
    })
    .to_string()
}

/// Fetch logs by user_id directly (no name resolution). Used when the caller is the current user.
pub async fn fetch_logs_for_user(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    from: Option<&str>,
    to: Option<&str>,
    limit: Option<i64>,
) -> String {
    let limit = limit.unwrap_or(20).clamp(1, 100);
    let from = from.and_then(parse_date);
    let to = to.and_then(parse_date_end);

    let rows = sqlx::query(
        r#"
        SELECT window_start, window_end, summary
        FROM log_entries
        WHERE org_id = $1
          AND user_id = $2
          AND ($3::timestamptz IS NULL OR window_start >= $3)
          AND ($4::timestamptz IS NULL OR window_end <= $4)
        ORDER BY window_start DESC
        LIMIT $5
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(from)
    .bind(to)
    .bind(limit)
    .fetch_all(pool)
    .await;

    let rows = match rows {
        Ok(r) => r,
        Err(e) => return json!({"error": format!("Database error: {e}")}).to_string(),
    };

    let entries: Vec<Value> = rows
        .iter()
        .map(|r| {
            let window_start: DateTime<Utc> = r.get("window_start");
            let window_end: DateTime<Utc> = r.get("window_end");
            let summary: String = r.get("summary");
            json!({
                "window_start": window_start.to_rfc3339(),
                "window_end": window_end.to_rfc3339(),
                "summary": summary,
            })
        })
        .collect();

    json!({
        "count": entries.len(),
        "entries": entries,
    })
    .to_string()
}

async fn tool_fetch_logs(pool: &PgPool, org_id: &str, args_json: &str) -> String {
    let args: LogToolArgs = match serde_json::from_str(args_json) {
        Ok(a) => a,
        Err(e) => return json!({"error": format!("Invalid arguments: {e}")}).to_string(),
    };

    fetch_logs_for_member(
        pool,
        org_id,
        &args.member,
        args.from.as_deref(),
        args.to.as_deref(),
        args.limit,
    )
    .await
}

// ── Tool dispatch (for non-report tools) ──

async fn dispatch_tool(pool: &PgPool, org_id: &str, name: &str, args_json: &str) -> String {
    match name {
        "list_team_members" => tool_list_members(pool, org_id).await,
        "fetch_member_logs" => tool_fetch_logs(pool, org_id, args_json).await,
        _ => json!({"error": format!("Unknown tool: {name}")}).to_string(),
    }
}

// ── Report tool handlers ──

async fn handle_create_report(
    pool: &PgPool,
    org_id: &str,
    user_id: &str,
    reports: &mut HashMap<String, ReportEntry>,
    args: &Value,
) -> String {
    let title = args.get("title").and_then(|v| v.as_str()).unwrap_or("Untitled Report").to_string();
    let code = args.get("code").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let duration = args.get("duration").cloned().unwrap_or(json!({"type": "relative", "value": 7, "unit": "days"}));

    let report_uuid = Uuid::new_v4();
    let report_id = report_uuid.to_string();
    reports.insert(report_id.clone(), ReportEntry { title: title.clone(), code: code.clone(), duration: duration.clone() });

    if let Err(e) = crate::chat_reports::insert(pool, report_uuid, org_id, user_id, &title, &code, &duration).await {
        warn!("Failed to persist chat report: {e}");
    }

    json!({"report_id": report_id}).to_string()
}

async fn handle_update_report(
    pool: &PgPool,
    reports: &mut HashMap<String, ReportEntry>,
    args: &Value,
) -> String {
    let report_id = match args.get("report_id").and_then(|v| v.as_str()) {
        Some(id) => id,
        None => return json!({"error": "report_id is required"}).to_string(),
    };
    let code = match args.get("code").and_then(|v| v.as_str()) {
        Some(c) => c.to_string(),
        None => return json!({"error": "code is required"}).to_string(),
    };

    match reports.get_mut(report_id) {
        Some(report) => {
            report.code = code.clone();
            if let Ok(uuid) = Uuid::parse_str(report_id) {
                if let Err(e) = crate::chat_reports::update_code(pool, uuid, &code).await {
                    warn!("Failed to update chat report in DB: {e}");
                }
            }
            json!({"status": "updated"}).to_string()
        }
        None => json!({"error": format!("Report '{}' not found", report_id)}).to_string(),
    }
}

async fn handle_preview_report(
    http: &reqwest::Client,
    frontend_url: &str,
    reports: &HashMap<String, ReportEntry>,
    args: &Value,
) -> String {
    let report_id = match args.get("report_id").and_then(|v| v.as_str()) {
        Some(id) => id,
        None => return json!({"errors": ["report_id is required"]}).to_string(),
    };

    let report = match reports.get(report_id) {
        Some(r) => r,
        None => return json!({"errors": [format!("Report '{}' not found", report_id)]}).to_string(),
    };

    let url = format!("{}/api/reports/preview", frontend_url.trim_end_matches('/'));

    match http
        .post(&url)
        .json(&json!({"code": report.code}))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
    {
        Ok(resp) => {
            if resp.status().is_success() {
                resp.text().await.unwrap_or_else(|e| {
                    json!({"errors": [format!("Failed to read preview response: {e}")]}).to_string()
                })
            } else {
                let status = resp.status();
                let text = resp.text().await.unwrap_or_default();
                json!({"errors": [format!("Preview endpoint returned {}: {}", status, text)]}).to_string()
            }
        }
        Err(e) => {
            warn!("Failed to call preview endpoint: {e}");
            json!({"errors": [format!("Failed to reach preview endpoint: {e}")]}).to_string()
        }
    }
}

/// Upsert the current user's display name into user_profiles.
async fn upsert_user_profile(pool: &PgPool, org_id: &str, user_id: &str, display_name: &str) {
    let _ = sqlx::query(
        r#"
        INSERT INTO user_profiles (org_id, user_id, display_name, updated_at)
        VALUES ($1, $2, $3, now())
        ON CONFLICT (org_id, user_id) DO UPDATE SET display_name = $3, updated_at = now()
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .bind(display_name)
    .execute(pool)
    .await;
}

// ── Main chat handler (streaming) ──

pub async fn handle_chat_stream(
    pool: PgPool,
    cfg: OpenRouterConfig,
    http: reqwest::Client,
    org_id: String,
    req: ChatRequest,
    tx: mpsc::Sender<ChatEvent>,
) {
    // Cache the caller's display name if provided.
    if let Some(ref name) = req.body.current_user_name {
        upsert_user_profile(&pool, &org_id, &req.user_id, name).await;
    }

    if let Err(e) = handle_chat_inner(&pool, &cfg, &http, &org_id, req, &tx).await {
        let _ = tx
            .send(ChatEvent::Error {
                message: e.to_string(),
            })
            .await;
    }
}

async fn handle_chat_inner(
    pool: &PgPool,
    cfg: &OpenRouterConfig,
    http: &reqwest::Client,
    org_id: &str,
    req: ChatRequest,
    tx: &mpsc::Sender<ChatEvent>,
) -> anyhow::Result<()> {
    let api_key = cfg
        .api_key
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| anyhow::anyhow!("OPENROUTER_API_KEY not configured"))?;
    let model = &cfg.chat_model;
    let is_admin = req.org_role.can_view_others();
    let tools = tool_definitions(is_admin);

    // In-memory report store for this chat session
    let mut reports: HashMap<String, ReportEntry> = HashMap::new();

    let mut messages: Vec<OrMessage> = Vec::new();
    messages.push(OrMessage {
        role: "system".into(),
        content: Some(system_prompt(req.body.current_user_name.as_deref())),
        tool_calls: None,
        tool_call_id: None,
    });
    for m in &req.body.messages {
        messages.push(OrMessage {
            role: m.role.clone(),
            content: Some(m.content.clone()),
            tool_calls: None,
            tool_call_id: None,
        });
    }

    for round in 0..MAX_TOOL_ROUNDS {
        debug!(
            "chat round {round}, sending {} messages to {model}",
            messages.len()
        );

        let body = json!({
            "model": model,
            "messages": messages,
            "tools": tools,
            "temperature": 0.3,
            "max_tokens": 4096,
            "stream": true,
        });

        let resp = http
            .post(OPENROUTER_URL)
            .header("Authorization", format!("Bearer {api_key}"))
            .header("Content-Type", "application/json")
            .header("HTTP-Referer", &cfg.referer)
            .header("X-Title", &cfg.title)
            .json(&body)
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            warn!("OpenRouter returned {status}: {text}");
            anyhow::bail!("LLM request failed: {status}");
        }

        // Parse SSE stream, accumulate content and tool calls
        let mut full_content = String::new();
        let mut tool_call_parts: Vec<(String, String, String)> = Vec::new(); // (id, name, arguments)
        let mut tool_start_sent: Vec<bool> = Vec::new(); // track which tool_start events we've emitted
        let mut sse_buf = String::new();

        let mut byte_stream = resp.bytes_stream();
        while let Some(chunk) = byte_stream.next().await {
            let chunk = chunk?;
            sse_buf.push_str(&String::from_utf8_lossy(&chunk));

            while let Some(newline_pos) = sse_buf.find('\n') {
                let line = sse_buf[..newline_pos].trim().to_string();
                sse_buf = sse_buf[newline_pos + 1..].to_string();

                if line.is_empty() || line.starts_with(':') {
                    continue;
                }

                let data = if let Some(d) = line.strip_prefix("data: ") {
                    d.trim()
                } else {
                    continue;
                };

                if data == "[DONE]" {
                    break;
                }

                let chunk: OrStreamChunk = match serde_json::from_str(data) {
                    Ok(c) => c,
                    Err(_) => continue,
                };

                for choice in &chunk.choices {
                    // Accumulate text content and stream tokens
                    if let Some(ref text) = choice.delta.content {
                        full_content.push_str(text);
                        let _ = tx
                            .send(ChatEvent::Token {
                                content: text.clone(),
                            })
                            .await;
                    }

                    // Accumulate tool call deltas
                    if let Some(ref tcs) = choice.delta.tool_calls {
                        for tc_delta in tcs {
                            let idx = tc_delta.index;
                            // Grow the vecs if needed
                            while tool_call_parts.len() <= idx {
                                tool_call_parts.push((String::new(), String::new(), String::new()));
                                tool_start_sent.push(false);
                            }
                            if let Some(ref id) = tc_delta.id {
                                tool_call_parts[idx].0 = id.clone();
                            }
                            if let Some(ref f) = tc_delta.function {
                                if let Some(ref name) = f.name {
                                    tool_call_parts[idx].1 = name.clone();
                                }
                                if let Some(ref args) = f.arguments {
                                    tool_call_parts[idx].2.push_str(args);
                                }
                            }

                            // Emit tool_start as soon as we know the name
                            if !tool_start_sent[idx] && !tool_call_parts[idx].1.is_empty() {
                                tool_start_sent[idx] = true;
                                let _ = tx
                                    .send(ChatEvent::ToolStart {
                                        name: tool_call_parts[idx].1.clone(),
                                        arguments: json!({}),
                                    })
                                    .await;
                            }
                        }
                    }
                }
            }
        }

        // Build assembled tool calls
        let assembled_tool_calls: Vec<OrToolCall> = tool_call_parts
            .into_iter()
            .filter(|(id, name, _)| !id.is_empty() && !name.is_empty())
            .map(|(id, name, arguments)| OrToolCall {
                id,
                call_type: "function".into(),
                function: OrFunctionCall { name, arguments },
            })
            .collect();

        let assistant_content = if full_content.is_empty() {
            None
        } else {
            Some(full_content.clone())
        };

        if assembled_tool_calls.is_empty() {
            // No tool calls — emit reports then final response
            for report in reports.values() {
                let _ = tx
                    .send(ChatEvent::Report {
                        title: report.title.clone(),
                        code: report.code.clone(),
                        duration: report.duration.clone(),
                    })
                    .await;
            }

            let _ = tx
                .send(ChatEvent::Response {
                    content: full_content,
                })
                .await;
            return Ok(());
        }

        let tool_calls = assembled_tool_calls;

        messages.push(OrMessage {
            role: "assistant".into(),
            content: assistant_content,
            tool_calls: Some(tool_calls.clone()),
            tool_call_id: None,
        });

        for tc in &tool_calls {
            let parsed_args: Value =
                serde_json::from_str(&tc.function.arguments).unwrap_or(json!({}));

            // tool_start already emitted during streaming; re-emit with full
            // parsed arguments so the frontend can update the label.
            let _ = tx
                .send(ChatEvent::ToolStart {
                    name: tc.function.name.clone(),
                    arguments: parsed_args.clone(),
                })
                .await;

            // Handle report tools specially (they need &mut reports and http client)
            let result = match tc.function.name.as_str() {
                "create_report" => handle_create_report(pool, org_id, &req.user_id, &mut reports, &parsed_args).await,
                "update_report" => handle_update_report(pool, &mut reports, &parsed_args).await,
                "preview_report" => {
                    handle_preview_report(&http, &cfg.frontend_url, &reports, &parsed_args).await
                }
                _ => dispatch_tool(pool, org_id, &tc.function.name, &tc.function.arguments).await,
            };

            let status = if result.contains("\"error\"") || result.contains("\"errors\"") {
                "error"
            } else {
                "done"
            };

            let _ = tx
                .send(ChatEvent::ToolDone {
                    name: tc.function.name.clone(),
                    arguments: parsed_args,
                    status: status.into(),
                })
                .await;

            messages.push(OrMessage {
                role: "tool".into(),
                content: Some(result),
                tool_calls: None,
                tool_call_id: Some(tc.id.clone()),
            });
        }
    }

    // Emit any reports even if we hit max rounds
    for report in reports.values() {
        let _ = tx
            .send(ChatEvent::Report {
                title: report.title.clone(),
                code: report.code.clone(),
                duration: report.duration.clone(),
            })
            .await;
    }

    let _ = tx
        .send(ChatEvent::Response {
            content:
                "I had trouble processing that request. Could you try rephrasing your question?"
                    .into(),
        })
        .await;
    Ok(())
}
