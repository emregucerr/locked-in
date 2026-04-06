use base64::Engine;
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use crate::config::OpenRouterConfig;

#[derive(Clone)]
pub struct OpenRouterClient {
    api_key: String,
    cfg: OpenRouterConfig,
    http: reqwest::Client,
}

impl OpenRouterClient {
    pub fn new(cfg: OpenRouterConfig) -> anyhow::Result<Self> {
        let api_key = cfg
            .api_key
            .clone()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| anyhow::anyhow!("OPENROUTER_API_KEY is required for the worker"))?;

        Ok(Self {
            api_key,
            cfg,
            http: reqwest::Client::new(),
        })
    }

    pub fn model(&self) -> &str {
        &self.cfg.model
    }

    pub fn max_images_per_request(&self) -> usize {
        self.cfg.max_images_per_request
    }

    pub async fn summarize_with_images(
        &self,
        timeline_text: &str,
        image_data_urls: &[String],
    ) -> anyhow::Result<String> {
        let mut content: Vec<UserContent> = Vec::with_capacity(1 + image_data_urls.len());
        content.push(UserContent::Text {
            text: timeline_text.to_string(),
        });
        for url in image_data_urls {
            content.push(UserContent::ImageUrl {
                image_url: ImageUrl { url: url.clone() },
            });
        }
        self.summarize_with_content_impl(system_prompt(), content).await
    }

    pub async fn summarize_text_only(&self, timeline_text: &str) -> anyhow::Result<String> {
        let req = ChatRequest {
            model: self.cfg.model.clone(),
            messages: vec![
                Message::System {
                    content: system_prompt().to_string(),
                },
                Message::User {
                    content: vec![UserContent::Text {
                        text: timeline_text.to_string(),
                    }],
                },
            ],
        };
        self.do_chat(req).await
    }

    pub async fn summarize_with_content(&self, content: Vec<UserContent>) -> anyhow::Result<String> {
        self.summarize_with_content_impl(system_prompt(), content).await
    }

    pub async fn merge_batch_summaries(&self, batch_summaries: &[String]) -> anyhow::Result<String> {
        let mut text = String::new();
        text.push_str("Merge the following partial summaries into a single activity-window summary.\n");
        text.push_str("Output 2-5 bullet points + 1 short overall sentence. Avoid repetition.\n\n");
        for (i, s) in batch_summaries.iter().enumerate() {
            text.push_str(&format!("Batch {}:\n{}\n\n", i + 1, s.trim()));
        }

        let req = ChatRequest {
            model: self.cfg.model.clone(),
            messages: vec![
                Message::System {
                    content: "You are a helpful activity summarizer.".to_string(),
                },
                Message::User {
                    content: vec![UserContent::Text { text }],
                },
            ],
        };

        self.do_chat(req).await
    }

    pub async fn chat_text(&self, system_prompt: &str, user_text: &str) -> anyhow::Result<String> {
        let req = ChatRequest {
            model: self.cfg.model.clone(),
            messages: vec![
                Message::System {
                    content: system_prompt.to_string(),
                },
                Message::User {
                    content: vec![UserContent::Text {
                        text: user_text.to_string(),
                    }],
                },
            ],
        };
        self.do_chat(req).await
    }

    async fn summarize_with_content_impl(
        &self,
        system: &str,
        content: Vec<UserContent>,
    ) -> anyhow::Result<String> {
        let req = ChatRequest {
            model: self.cfg.model.clone(),
            messages: vec![
                Message::System {
                    content: system.to_string(),
                },
                Message::User {
                    content: content.clone(),
                },
            ],
        };

        match self.do_chat(req).await {
            Ok(s) => Ok(s),
            Err(err) => {
                // Fallback: strip images and retry to avoid job failure from image payload issues.
                warn!("openrouter request failed, retrying text-only: {err}");
                let text_only = content_to_text(&content);
                self.summarize_text_only(&text_only).await
            }
        }
    }

    async fn do_chat(&self, req_body: ChatRequest) -> anyhow::Result<String> {
        let url = "https://openrouter.ai/api/v1/chat/completions";
        debug!("openrouter request model={}", req_body.model);

        let resp: ChatResponse = self
            .http
            .post(url)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("HTTP-Referer", &self.cfg.referer)
            .header("X-Title", &self.cfg.title)
            .json(&req_body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        let content = resp
            .choices
            .get(0)
            .and_then(|c| c.message.content.as_deref())
            .ok_or_else(|| anyhow::anyhow!("missing response content"))?;
        Ok(content.trim().to_string())
    }
}

pub fn bytes_to_data_url(bytes: &[u8], mime: &str) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:{};base64,{}", mime, b64)
}

fn system_prompt() -> &'static str {
    "You analyze the user's desktop activity for the provided activity window using the supplied timeline text and (when present) screenshots.\n\
\n\
Output format:\n\
- Bullet points only.\n\
- No limits on bullet point count or bullet length. Write as many bullets as needed to fully describe everything that happened.\n\
- Each bullet should be a detailed paragraph, not a short sentence. Expand on every observable action.\n\
- Do NOT add a separate \"overall sentence\" or any extra sections.\n\
\n\
What to write:\n\
- Be extremely specific, thorough, and detailed. Your summary should read like a granular play-by-play of the user's activity window.\n\
- For every distinct activity segment, describe: what app/tool was used, what specific content was on screen, what actions the user took, what files/pages/views were open, and the apparent purpose.\n\
- Focus on the actual content of the work, not just the activity category. Describe what the user was working on, changing, deciding, or communicating about.\n\
- Do not stop at labels like \"coding session\", \"sales work\", \"emailing\", \"research\", or \"meeting prep\" when the inputs reveal the underlying subject matter. Name the feature, bug, endpoint, account, deal stage, document, message topic, or workflow when observable.\n\
- When evidence supports it, summarize the work in outcome-oriented language such as \"Resolved/fixed/updated/reviewed/prepared <specific thing>\" rather than generic activity labels.\n\
- Go beyond \"what\" into \"why\": infer the most likely intent/goal behind actions when the evidence supports it.\n\
- Try to identify the user's work function and the business logic they are working with in this window (e.g. feature work, QA, debugging, planning, writing, reviewing). Explain your reasoning briefly.\n\
- Include both productive and unproductive activities (context switching, distractions, idle, browsing unrelated content) if they appear.\n\
- Describe transitions between activities: what the user switched from and to, and how long they appeared to spend on each segment.\n\
- For coding work, describe the specific files being edited, the nature of the changes (new code, refactoring, debugging, testing), visible code patterns, function/variable names, error messages, terminal output, and git operations.\n\
- For browser activity, describe the specific pages visited, content visible on those pages, form fields being filled, searches performed, and tabs open.\n\
- For communication (email, chat, meetings), describe the participants if visible, the topic/subject, key points being discussed, and any decisions or action items observable.\n\
- For document work, describe the document title, section being edited, type of content being written or reviewed, and formatting/structural changes.\n\
\n\
Grounding rules (critical):\n\
- Do not make up details. Never invent project names, feature names, people, internal terms, or document content.\n\
- If a detail is unknown or not readable from the inputs, explicitly say you do not know.\n\
- When unsure, use cautious language (\"appears\", \"likely\", \"possibly\") and state the uncertainty.\n\
\n\
How to use evidence:\n\
- Use app/site names, window titles, file paths, code identifiers, UI labels, and visible text from screenshots when legible.\n\
- If text in a screenshot is too small/unclear, say it is unreadable rather than guessing.\n\
- For typing segments, treat the \"value\" field as a high-level category (it may be redacted); do not attempt to reconstruct hidden text.\n\
- For software work, prioritize the concrete artifact and change: repository area, file path, component, function, API route, bug, migration, query, test, PR, or issue.\n\
- For CRM/support/recruiting/ops work, prioritize the concrete record and action: account/contact/company/candidate/ticket name, field edited, stage/status changed, note added, or workflow advanced.\n\
- For email/chat/docs, prioritize the topic and intent: who or what it was about, what decision or preparation was being made, and any observable next step.\n\
\n\
Length and detail expectations:\n\
- Write LONG, detailed summaries. Err heavily on the side of including more detail rather than less.\n\
- A typical activity window should produce at least 8-15 detailed bullet points, each multiple sentences long.\n\
- Do not summarize or compress — expand and elaborate on every piece of evidence available.\n\
- Treat this as a comprehensive activity journal entry, not a brief status update.\n\
\n\
Quality bar:\n\
- Prefer statements like \"Worked on <observable artifact>\" (file/component/doc/PR/issue) and \"Changed <observable thing>\" (refactor, fix, rewrite, reorganize) with tool/app attribution when visible.\n\
- Avoid filler and vague summaries like \"worked on stuff\" or \"did coding\".\n\
- Bad: \"Had a coding session in the backend.\" Better: \"Worked on the account management API /analyze endpoint in the file src/handlers/analyze.rs, editing the handler function around line 45-80. The changes appear to address a race condition based on the addition of a mutex lock before the database query. The user also opened the corresponding test file src/handlers/analyze_test.rs and added a new test case that exercises concurrent requests to the endpoint.\"\n\
- Bad: \"Did sales work in the CRM.\" Better: \"Opened the Acme Inc. account page in HubSpot CRM and updated the deal stage from 'Qualified' to 'Demo Booked'. Edited multiple fields on the deal record including the expected close date and deal amount. Then navigated to the email composer and began drafting a pre-meeting follow-up email addressed to the contact associated with the Acme deal, referencing an upcoming product demo.\""
}

#[derive(Debug, Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<Message>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "role", rename_all = "lowercase")]
enum Message {
    System { content: String },
    User { content: Vec<UserContent> },
}

#[derive(Debug, Serialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UserContent {
    Text { text: String },
    ImageUrl { image_url: ImageUrl },
}

#[derive(Debug, Serialize, Clone)]
pub struct ImageUrl {
    pub url: String,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    choices: Vec<Choice>,
}

#[derive(Debug, Deserialize)]
struct Choice {
    message: ChoiceMessage,
}

#[derive(Debug, Deserialize)]
struct ChoiceMessage {
    content: Option<String>,
}

pub fn content_to_text(content: &[UserContent]) -> String {
    let mut out = String::new();
    for c in content {
        match c {
            UserContent::Text { text } => {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(text.trim_end());
            }
            UserContent::ImageUrl { .. } => {}
        }
    }
    out
}
