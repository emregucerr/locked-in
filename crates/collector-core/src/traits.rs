use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::{
    ActivityContext, CollectorStatus, HealthState, KeyEvent, PauseReason, ScreenshotEvent, SessionState,
    TypingSegment,
};

#[async_trait]
pub trait Collector: Send + Sync {
    async fn start(&self) -> anyhow::Result<()>;
    async fn stop(&self) -> anyhow::Result<()>;
    fn health(&self) -> HealthState;
}

#[async_trait]
pub trait EventSink: Send + Sync {
    async fn write_context(&self, context: ActivityContext) -> anyhow::Result<()>;
    async fn write_screenshot(&self, event: ScreenshotEvent, bytes: Vec<u8>) -> anyhow::Result<()>;
    async fn write_typing_segment(&self, event: TypingSegment) -> anyhow::Result<()>;
    async fn write_key_event(&self, event: KeyEvent) -> anyhow::Result<()>;
    async fn update_collector_status(&self, status: CollectorStatus) -> anyhow::Result<()>;
    async fn close_orphan_segments(&self, ended_at: DateTime<Utc>) -> anyhow::Result<()>;
    async fn purge_older_than(&self, cutoff: DateTime<Utc>) -> anyhow::Result<()>;
}

pub trait ContextProvider: Send + Sync {
    fn active_context(&self) -> anyhow::Result<ActivityContext>;
}

pub trait PowerSessionProvider: Send + Sync {
    fn session_state(&self) -> SessionState;
}

#[async_trait]
pub trait ScreenshotSource: Send + Sync {
    async fn capture_active_display(&self) -> anyhow::Result<CapturedImage>;
}

#[derive(Debug, Clone)]
pub struct CapturedImage {
    pub display_id: i64,
    pub width: i32,
    pub height: i32,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub enum InputEvent {
    Click {
        button: u8,
        x: f64,
        y: f64,
        ts: DateTime<Utc>,
        secure_input: bool,
    },
    Key {
        key_code: u16,
        modifiers: u64,
        text_repr: Option<String>,
        is_repeat: bool,
        ts: DateTime<Utc>,
        secure_input: bool,
    },
}

#[async_trait]
pub trait InputSource: Send + Sync {
    async fn next_event(&self) -> anyhow::Result<InputEvent>;
}

pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

#[async_trait]
pub trait StatusProvider: Send + Sync {
    async fn status(&self) -> CollectorStatus;
    async fn pause(&self, reason: PauseReason) -> anyhow::Result<()>;
    async fn resume(&self) -> anyhow::Result<()>;
}
