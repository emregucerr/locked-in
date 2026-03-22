use std::{
    hash::{Hash, Hasher},
    path::PathBuf,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{anyhow, Context, Result};
use async_trait::async_trait;
use chrono::Utc;
use collector_core::{
    ActivityContext, CapturedImage, ContextProvider, InputEvent, InputSource, PowerSessionProvider,
    ScreenshotSource, SessionState,
};
use tokio::sync::{mpsc, Mutex};
use tracing::warn;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct MacOsContextProvider;

impl ContextProvider for MacOsContextProvider {
    fn active_context(&self) -> Result<ActivityContext> {
        let script = r#"
            tell application "System Events"
                set frontProc to first application process whose frontmost is true
                set appName to name of frontProc
                set bundleId to bundle identifier of frontProc
                try
                    set winTitle to name of front window of frontProc
                on error
                    set winTitle to ""
                end try
                return appName & "\n" & bundleId & "\n" & winTitle
            end tell
        "#;

        let output = Command::new("osascript")
            .arg("-e")
            .arg(script)
            .output()
            .context("failed to execute osascript")?;

        let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let mut lines = raw.lines();
        let app_name = lines.next().unwrap_or("").trim().to_string();
        let bundle_id = lines.next().unwrap_or("").trim().to_string();
        let win = lines.next().unwrap_or("").trim().to_string();
        let window_title = if win.is_empty() { None } else { Some(win) };

        Ok(ActivityContext {
            id: Uuid::new_v4(),
            ts: Utc::now(),
            bundle_id,
            app_name,
            window_title,
            display_id: 0,
        })
    }
}

#[derive(Debug, Clone)]
pub struct MacOsPowerSessionProvider;

impl PowerSessionProvider for MacOsPowerSessionProvider {
    fn session_state(&self) -> SessionState {
        let cg_session = "/System/Library/CoreServices/Menu Extras/User.menu/Contents/Resources/CGSession";
        let output = Command::new(cg_session).arg("-currentSession").output();
        if let Ok(output) = output {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if stdout.contains("CGSSessionScreenIsLocked = 1")
                || stdout.contains("kCGSSessionOnConsoleKey = 0")
            {
                return SessionState::Locked;
            }
        }
        SessionState::AwakeUnlocked
    }
}

#[derive(Debug, Clone)]
pub struct MacOsScreenshotSource {
    pub screenshots_dir: PathBuf,
}

#[async_trait]
impl ScreenshotSource for MacOsScreenshotSource {
    async fn capture_active_display(&self) -> Result<CapturedImage> {
        let _ = &self.screenshots_dir;
        let path = std::env::temp_dir().join(format!(
            "collector-capture-{}.jpg",
            Utc::now().timestamp_millis()
        ));

        let status = Command::new("screencapture")
            .arg("-x")
            .arg("-m")
            .arg("-t")
            .arg("jpg")
            .arg(&path)
            .status()
            .context("failed to launch screencapture")?;

        if !status.success() {
            return Err(anyhow!("screencapture returned non-zero status"));
        }

        let bytes = tokio::fs::read(&path)
            .await
            .with_context(|| format!("failed reading screenshot at {}", path.display()))?;
        let _ = tokio::fs::remove_file(&path).await;

        Ok(CapturedImage {
            display_id: 0,
            width: 0,
            height: 0,
            bytes,
        })
    }
}

#[derive(Clone)]
pub struct MacOsInputSource {
    rx: Arc<Mutex<mpsc::Receiver<InputEvent>>>,
}

impl MacOsInputSource {
    pub fn new(buffer: usize) -> Self {
        let (tx, rx) = mpsc::channel(buffer);
        let last_position = Arc::new(std::sync::Mutex::new((0.0_f64, 0.0_f64)));
        let secure_cache = Arc::new(std::sync::Mutex::new((Instant::now(), false)));

        std::thread::spawn(move || {
            let last_position = Arc::clone(&last_position);
            let secure_cache = Arc::clone(&secure_cache);
            let callback = move |event: rdev::Event| {
                let secure_input = secure_input_enabled(&secure_cache);
                let mapped = match event.event_type {
                    rdev::EventType::MouseMove { x, y } => {
                        if let Ok(mut pos) = last_position.lock() {
                            *pos = (x, y);
                        }
                        None
                    }
                    rdev::EventType::ButtonPress(button) => {
                        let (x, y) = last_position.lock().map(|p| *p).unwrap_or((0.0, 0.0));
                        let button_id = match button {
                            rdev::Button::Left => 1,
                            rdev::Button::Right => 2,
                            rdev::Button::Middle => 3,
                            _ => 0,
                        };
                        Some(InputEvent::Click {
                            button: button_id,
                            x,
                            y,
                            ts: Utc::now(),
                            secure_input,
                        })
                    }
                    rdev::EventType::KeyPress(key) => {
                        let code = key_to_code(&key);
                        Some(InputEvent::Key {
                            key_code: code,
                            modifiers: 0,
                            text_repr: event.name,
                            is_repeat: false,
                            ts: Utc::now(),
                            secure_input,
                        })
                    }
                    _ => None,
                };

                if let Some(input) = mapped {
                    let _ = tx.blocking_send(input);
                }
            };

            if let Err(err) = rdev::listen(callback) {
                warn!("global input listener failed: {err:?}");
            }
        });

        Self {
            rx: Arc::new(Mutex::new(rx)),
        }
    }
}

#[async_trait]
impl InputSource for MacOsInputSource {
    async fn next_event(&self) -> Result<InputEvent> {
        let mut rx = self.rx.lock().await;
        rx.recv().await.ok_or_else(|| anyhow!("input channel closed"))
    }
}

fn secure_input_enabled(cache: &std::sync::Mutex<(Instant, bool)>) -> bool {
    if let Ok(mut cache) = cache.lock() {
        if cache.0.elapsed() < Duration::from_millis(500) {
            return cache.1;
        }
        let output = Command::new("ioreg")
            .args(["-l", "-w", "0", "-r", "-c", "IOHIDSystem"])
            .output();
        let enabled = match output {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                stdout.contains("\"SecureInput\" = Yes")
                    || stdout.contains("\"SecureInput\"=Yes")
                    || stdout.contains("\"SecureInput\" = 1")
            }
            Err(_) => false,
        };
        *cache = (Instant::now(), enabled);
        enabled
    } else {
        false
    }
}

fn key_to_code(key: &rdev::Key) -> u16 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    (hasher.finish() & 0xFFFF) as u16
}
