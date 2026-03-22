use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SessionState {
    AwakeUnlocked,
    Locked,
    Sleeping,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum PauseReason {
    Manual,
    Locked,
    Sleeping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityContext {
    pub id: Uuid,
    pub ts: DateTime<Utc>,
    pub bundle_id: String,
    pub app_name: String,
    pub window_title: Option<String>,
    pub display_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenshotEvent {
    pub id: Uuid,
    pub ts: DateTime<Utc>,
    pub display_id: i64,
    pub image_path: String,
    pub sha256: String,
    pub width: i32,
    pub height: i32,
    pub bytes: i64,
    pub context_ref: Uuid,
    pub bundle_id: String,
    pub app_name: String,
    pub window_title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypingSegment {
    pub id: Uuid,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub context_ref: Uuid,
    pub key_count: i64,
    pub close_reason: Option<String>,
    pub bundle_id: String,
    pub app_name: String,
    pub window_title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyEvent {
    pub id: Uuid,
    pub segment_id: Uuid,
    pub ts: DateTime<Utc>,
    pub key_code: u16,
    pub modifiers: u64,
    pub text_repr: Option<String>,
    pub is_repeat: bool,
    pub redacted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum HealthState {
    Healthy,
    Degraded(String),
    Failed(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectorStatus {
    pub running: bool,
    pub paused_reason: Option<PauseReason>,
    pub last_capture_at: Option<DateTime<Utc>>,
    pub queue_depth: usize,
    pub dropped_events: u64,
}
