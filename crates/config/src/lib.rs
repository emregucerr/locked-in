use std::path::PathBuf;

use anyhow::{anyhow, Result};
use chrono::Duration;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub data_dir: PathBuf,
    pub screenshots_dir: PathBuf,
    pub db_path: PathBuf,
    pub screenshot_interval: Duration,
    pub retention_days: i64,
    pub queue_max_depth: usize,
    pub jpeg_quality: u8,
    pub backend_base_url: String,
    pub web_base_url: String,
    pub report_interval_minutes: i64,
    pub report_grace_seconds: i64,
    // Optional Clerk token template name to request a token with the right claims / lifetime.
    pub clerk_token_template: Option<String>,
}

impl AppConfig {
    pub fn load() -> Self {
        let mut cfg = Self::default();

        if let Ok(v) = std::env::var("LOCKED_IN_BACKEND_BASE_URL") {
            if !v.trim().is_empty() {
                cfg.backend_base_url = v.trim().to_string();
            }
        }
        if let Ok(v) = std::env::var("LOCKED_IN_WEB_BASE_URL") {
            if !v.trim().is_empty() {
                cfg.web_base_url = v.trim().to_string();
            }
        }
        if let Ok(v) = std::env::var("LOCKED_IN_REPORT_INTERVAL_MINUTES") {
            if let Ok(n) = v.trim().parse::<i64>() {
                cfg.report_interval_minutes = n;
            }
        }
        if let Ok(v) = std::env::var("LOCKED_IN_REPORT_GRACE_SECONDS") {
            if let Ok(n) = v.trim().parse::<i64>() {
                cfg.report_grace_seconds = n;
            }
        }
        if let Ok(v) = std::env::var("LOCKED_IN_CLERK_TOKEN_TEMPLATE") {
            let v = v.trim();
            if !v.is_empty() {
                cfg.clerk_token_template = Some(v.to_string());
            }
        }

        cfg
    }

    pub fn validate(&self) -> Result<()> {
        if self.retention_days <= 0 {
            return Err(anyhow!("retention_days must be greater than zero"));
        }
        if self.screenshot_interval < Duration::seconds(10) {
            return Err(anyhow!("screenshot_interval must be >= 10 seconds"));
        }
        if self.queue_max_depth == 0 {
            return Err(anyhow!("queue_max_depth must be > 0"));
        }
        if self.jpeg_quality == 0 || self.jpeg_quality > 100 {
            return Err(anyhow!("jpeg_quality must be between 1 and 100"));
        }
        if self.report_interval_minutes <= 0 {
            return Err(anyhow!("report_interval_minutes must be > 0"));
        }
        if self.report_grace_seconds < 0 {
            return Err(anyhow!("report_grace_seconds must be >= 0"));
        }
        Ok(())
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        let base = std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("Library/Application Support/productivity-collector");
        let screenshots = base.join("screenshots");
        let db_path = base.join("collector.db");

        Self {
            data_dir: base,
            screenshots_dir: screenshots,
            db_path,
            // Default to less frequent captures; can be adjusted in code/config later if needed.
            screenshot_interval: Duration::minutes(3),
            retention_days: 30,
            queue_max_depth: 10_000,
            jpeg_quality: 80,
            backend_base_url: "http://localhost:8080".to_string(),
            // `apps/web` runs on 3001 by default in this repo.
            web_base_url: "http://localhost:3001".to_string(),
            report_interval_minutes: 15,
            report_grace_seconds: 5,
            clerk_token_template: None,
        }
    }
}
