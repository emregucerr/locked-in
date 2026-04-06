#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{path::PathBuf, sync::Arc, time::Duration as StdDuration};

use chrono::{DateTime, TimeZone, Utc};
use collector_core::{PauseReason, StatusProvider, Supervisor, SupervisorConfig};
use collector_macos::{
    MacOsContextProvider, MacOsInputSource, MacOsPowerSessionProvider, MacOsScreenshotSource,
};
use config::AppConfig;
use storage_sqlite::SqliteEventSink;
use tauri::{menu::Menu, menu::MenuItem, tray::TrayIconBuilder, Emitter, Manager, State};
use tokio::sync::Mutex;
use tracing::warn;

#[cfg(target_os = "macos")]
use core_foundation::{
    base::TCFType,
    boolean::CFBoolean,
    dictionary::CFDictionary,
    string::CFString,
};

struct AppState {
    supervisor: Arc<Supervisor>,
    sink: Arc<SqliteEventSink>,
    cfg: Arc<AppConfig>,
    auth: Arc<AuthManager>,
    report_lock: Arc<tokio::sync::Mutex<()>>,
}

#[derive(serde::Serialize)]
struct PermissionStatus {
    accessibility_granted: bool,
    screen_recording_granted: bool,
}

#[derive(serde::Serialize)]
struct CaptureDiagnostics {
    latest_screenshot_at: Option<String>,
    latest_key_event_at: Option<String>,
    latest_typing_segment_at: Option<String>,
    screenshot_count: i64,
    key_event_count: i64,
    typing_segment_count: i64,
}

#[tauri::command]
async fn get_permission_status() -> Result<PermissionStatus, String> {
    Ok(permission_status())
}

#[tauri::command]
async fn request_permissions() -> Result<PermissionStatus, String> {
    request_missing_permissions();
    Ok(permission_status())
}

#[tauri::command]
async fn get_capture_diagnostics(
    state: State<'_, Arc<Mutex<AppState>>>,
) -> Result<CaptureDiagnostics, String> {
    let sink = {
        let app = state.lock().await;
        app.sink.clone()
    };

    let latest_screenshot_at: Option<String> =
        sqlx::query_scalar("SELECT MAX(ts) FROM screenshots")
            .fetch_one(sink.pool())
            .await
            .map_err(|e| e.to_string())?;
    let latest_key_event_at: Option<String> =
        sqlx::query_scalar("SELECT MAX(ts) FROM key_events")
            .fetch_one(sink.pool())
            .await
            .map_err(|e| e.to_string())?;
    let latest_typing_segment_at: Option<String> =
        sqlx::query_scalar("SELECT MAX(COALESCE(ended_at, started_at)) FROM typing_segments")
            .fetch_one(sink.pool())
            .await
            .map_err(|e| e.to_string())?;
    let screenshot_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM screenshots")
        .fetch_one(sink.pool())
        .await
        .map_err(|e| e.to_string())?;
    let key_event_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM key_events")
        .fetch_one(sink.pool())
        .await
        .map_err(|e| e.to_string())?;
    let typing_segment_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM typing_segments")
        .fetch_one(sink.pool())
        .await
        .map_err(|e| e.to_string())?;

    Ok(CaptureDiagnostics {
        latest_screenshot_at,
        latest_key_event_at,
        latest_typing_segment_at,
        screenshot_count,
        key_event_count,
        typing_segment_count,
    })
}

#[tauri::command]
async fn open_accessibility_settings() -> Result<(), String> {
    open_system_settings_url("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
}

#[tauri::command]
async fn open_screen_recording_settings() -> Result<(), String> {
    open_system_settings_url("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
}

#[tauri::command]
async fn get_status(state: State<'_, Arc<Mutex<AppState>>>) -> Result<collector_core::CollectorStatus, String> {
    let supervisor = {
        let app = state.lock().await;
        app.supervisor.clone()
    };
    Ok(supervisor.status().await)
}

#[tauri::command]
async fn pause_collection(state: State<'_, Arc<Mutex<AppState>>>) -> Result<(), String> {
    let supervisor = {
        let app = state.lock().await;
        app.supervisor.clone()
    };
    supervisor
        .pause(PauseReason::Manual)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn resume_collection(state: State<'_, Arc<Mutex<AppState>>>) -> Result<(), String> {
    let supervisor = {
        let app = state.lock().await;
        app.supervisor.clone()
    };
    supervisor.resume().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_jsonl(
    from: String,
    to: String,
    output_path: String,
    state: State<'_, Arc<Mutex<AppState>>>,
) -> Result<u64, String> {
    let from = from.parse::<DateTime<Utc>>().map_err(|e| e.to_string())?;
    let to = to.parse::<DateTime<Utc>>().map_err(|e| e.to_string())?;
    let output_path = PathBuf::from(output_path);

    let sink = {
        let app = state.lock().await;
        app.sink.clone()
    };
    export_jsonl::export_jsonl(sink.pool(), from, to, &output_path)
        .await
        .map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
struct AuthStatus {
    signed_in: bool,
    store: String,
    token_kind: String,
}

#[tauri::command]
async fn get_auth_status(state: State<'_, Arc<Mutex<AppState>>>) -> Result<AuthStatus, String> {
    let auth = {
        let app = state.lock().await;
        app.auth.clone()
    };
    auth.status().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn start_sign_in(state: State<'_, Arc<Mutex<AppState>>>) -> Result<AuthStatus, String> {
    let (auth, cfg) = {
        let app = state.lock().await;
        (app.auth.clone(), app.cfg.clone())
    };
    auth.interactive_sign_in(cfg).await.map_err(|e| e.to_string())?;
    auth.status().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn sign_out(state: State<'_, Arc<Mutex<AppState>>>) -> Result<(), String> {
    let auth = {
        let app = state.lock().await;
        app.auth.clone()
    };
    auth.clear_token().await.map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
struct ReportTriggerResult {
    mode: String,
    window_start: String,
    window_end: String,
    job_id: Option<String>,
    error: Option<String>,
}

#[tauri::command]
async fn trigger_report_now(
    allow_partial: bool,
    state: State<'_, Arc<Mutex<AppState>>>,
) -> Result<ReportTriggerResult, String> {
    let (sink, cfg, auth, report_lock) = {
        let app = state.lock().await;
        (
            app.sink.clone(),
            app.cfg.clone(),
            app.auth.clone(),
            app.report_lock.clone(),
        )
    };

    let _guard = report_lock.try_lock().map_err(|_| {
        "Upload already in progress (background loop is running). Try again in a moment.".to_string()
    })?;
    let client = reqwest::Client::builder()
        .timeout(StdDuration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

    let interval_seconds = cfg.report_interval_minutes * 60;
    let grace_seconds = cfg.report_grace_seconds;

    let init = align_down_by_seconds(Utc::now(), interval_seconds);
    let mut next_window_start = sink
        .get_or_init_next_window_start(init)
        .await
        .map_err(|e| e.to_string())?;

    let now = Utc::now();
    let current_aligned =
        align_down_by_seconds(now - chrono::Duration::seconds(grace_seconds), interval_seconds);

    // If we have completed windows, process them immediately (same semantics as background loop).
    if next_window_start < current_aligned {
        let mut last = None;
        while next_window_start < current_aligned {
            let window_start = next_window_start;
            let window_end = window_start + chrono::Duration::seconds(interval_seconds);

            let outcome = upload_window(
                &sink,
                &cfg,
                &auth,
                &client,
                window_start,
                window_end,
                UploadMode::CompletedWindow,
            )
            .await
            .map_err(|e| e.to_string())?;

            match outcome {
                UploadOutcome::Uploaded { job_id } => {
                    sink.set_next_window_start(window_end)
                        .await
                        .map_err(|e| e.to_string())?;
                    next_window_start = window_end;
                    last = Some((window_start, window_end, Some(job_id)));
                }
                UploadOutcome::Queued { job_id } => {
                    return Ok(ReportTriggerResult {
                        mode: "queued".to_string(),
                        window_start: window_start.to_rfc3339(),
                        window_end: window_end.to_rfc3339(),
                        job_id: Some(job_id),
                        error: None,
                    });
                }
                UploadOutcome::SkippedEmpty => {
                    sink.set_next_window_start(window_end)
                        .await
                        .map_err(|e| e.to_string())?;
                    next_window_start = window_end;
                    last = Some((window_start, window_end, None));
                }
                UploadOutcome::BlockedAuth => {
                    return Ok(ReportTriggerResult {
                        mode: "blocked_auth".to_string(),
                        window_start: window_start.to_rfc3339(),
                        window_end: window_end.to_rfc3339(),
                        job_id: None,
                        error: Some("not signed in".to_string()),
                    });
                }
                UploadOutcome::Failed { status, body } => {
                    return Ok(ReportTriggerResult {
                        mode: "failed".to_string(),
                        window_start: window_start.to_rfc3339(),
                        window_end: window_end.to_rfc3339(),
                        job_id: None,
                        error: Some(format!(
                            "upload failed (status={}): {}",
                            status,
                            body.trim()
                        )),
                    });
                }
            }
        }

        let (ws, we, job_id) = last.expect("loop ran at least once");
        return Ok(ReportTriggerResult {
            mode: "completed".to_string(),
            window_start: ws.to_rfc3339(),
            window_end: we.to_rfc3339(),
            job_id,
            error: None,
        });
    }

    if !allow_partial {
        return Ok(ReportTriggerResult {
            mode: "noop".to_string(),
            window_start: current_aligned.to_rfc3339(),
            window_end: current_aligned.to_rfc3339(),
            job_id: None,
            error: None,
        });
    }

    // Otherwise: send a partial window for testing (no deletion, no watermark advance).
    let window_end = Utc::now();
    let window_start = align_down_by_seconds(window_end, interval_seconds);
    let outcome = upload_window(
        &sink,
        &cfg,
        &auth,
        &client,
        window_start,
        window_end,
        UploadMode::PartialTestWindow,
    )
    .await
    .map_err(|e| e.to_string())?;

    Ok(ReportTriggerResult {
        mode: match &outcome {
            UploadOutcome::Uploaded { .. } => "partial",
            UploadOutcome::Queued { .. } => "queued",
            UploadOutcome::SkippedEmpty => "noop",
            UploadOutcome::BlockedAuth => "blocked_auth",
            UploadOutcome::Failed { .. } => "failed",
        }
        .to_string(),
        window_start: window_start.to_rfc3339(),
        window_end: window_end.to_rfc3339(),
        job_id: match &outcome {
            UploadOutcome::Uploaded { job_id } => Some(job_id.clone()),
            UploadOutcome::Queued { job_id } => Some(job_id.clone()),
            _ => None,
        },
        error: match outcome {
            UploadOutcome::Uploaded { .. } | UploadOutcome::SkippedEmpty => None,
            UploadOutcome::Queued { .. } => None,
            UploadOutcome::BlockedAuth => Some("not signed in".to_string()),
            UploadOutcome::Failed { status, body } => Some(format!(
                "upload failed (status={}): {}",
                status,
                body.trim()
            )),
        },
    })
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    telemetry::init()?;

    let cfg = Arc::new(AppConfig::load());
    cfg.validate()?;

    tokio::fs::create_dir_all(&cfg.data_dir).await?;
    let sink = Arc::new(SqliteEventSink::connect(&cfg.db_path, cfg.screenshots_dir.clone()).await?);
    let auth = Arc::new(AuthManager::new(cfg.data_dir.join("auth.json")));
    // Load token once at startup (no keychain prompts).
    let _ = auth.load_from_store().await;
    let report_lock = Arc::new(tokio::sync::Mutex::new(()));

    let supervisor = Arc::new(Supervisor::new(
        sink.clone(),
        Arc::new(MacOsContextProvider),
        Arc::new(MacOsPowerSessionProvider),
        Arc::new(MacOsScreenshotSource {
            screenshots_dir: cfg.screenshots_dir.clone(),
        }),
        Arc::new(MacOsInputSource::new(cfg.queue_max_depth)),
        SupervisorConfig {
            screenshot_interval: cfg.screenshot_interval,
            retention_days: cfg.retention_days,
            queue_max_depth: cfg.queue_max_depth,
        },
    ));

    supervisor.start().await?;

    let app_state = Arc::new(Mutex::new(AppState {
        supervisor,
        sink,
        cfg,
        auth,
        report_lock,
    }));

    tauri::Builder::default()
        .manage(app_state)
        .setup(|app| {
            let tray_icon = tauri::image::Image::from_bytes(include_bytes!("../icons/icon.png"))
                .expect("tray icon png must be valid");

            // Create the main window (Tauri config also declares it, but this ensures it exists in dev).
            if app.get_webview_window("main").is_none() {
                tauri::WebviewWindowBuilder::new(
                    app,
                    "main",
                    tauri::WebviewUrl::App("index.html".into()),
                )
                .title("Locked In")
                .inner_size(760.0, 820.0)
                .min_inner_size(520.0, 620.0)
                .resizable(true)
                .build()?;
            }

            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.set_focus();
                let win2 = win.clone();
                win.on_window_event(move |event| {
                    // Hide instead of quitting so background collection + reporter keep running.
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = win2.hide();
                    }
                });
            }

            request_missing_permissions();

            let show_status = MenuItem::with_id(app, "status", "Status", true, None::<&str>)?;
            let pause = MenuItem::with_id(app, "pause", "Pause", true, None::<&str>)?;
            let resume = MenuItem::with_id(app, "resume", "Resume", true, None::<&str>)?;
            let sign_in = MenuItem::with_id(app, "sign_in", "Sign in", true, None::<&str>)?;
            let sign_out = MenuItem::with_id(app, "sign_out", "Sign out", true, None::<&str>)?;
            let open = MenuItem::with_id(app, "open", "Open", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;

            let menu = Menu::with_items(app, &[&open, &show_status, &pause, &resume, &sign_in, &sign_out, &quit])?;

            let state = app.state::<Arc<Mutex<AppState>>>().inner().clone();
            TrayIconBuilder::new()
                .icon(tray_icon)
                .icon_as_template(true)
                .tooltip("Productivity Collector")
                .menu(&menu)
                .on_menu_event(move |app, event| {
                    let state = state.clone();
                    match event.id.as_ref() {
                        "open" => {
                            if let Some(win) = app.get_webview_window("main") {
                                let _ = win.show();
                                let _ = win.set_focus();
                            }
                        }
                        "pause" => {
                            tauri::async_runtime::spawn(async move {
                                let supervisor = {
                                    let s = state.lock().await;
                                    s.supervisor.clone()
                                };
                                let _ = supervisor.pause(PauseReason::Manual).await;
                            });
                        }
                        "resume" => {
                            tauri::async_runtime::spawn(async move {
                                let supervisor = {
                                    let s = state.lock().await;
                                    s.supervisor.clone()
                                };
                                let _ = supervisor.resume().await;
                            });
                        }
                        "sign_in" => {
                            tauri::async_runtime::spawn(async move {
                                let (auth, cfg) = {
                                    let s = state.lock().await;
                                    (s.auth.clone(), s.cfg.clone())
                                };
                                if let Err(err) = auth.interactive_sign_in(cfg).await {
                                    warn!("interactive sign-in failed: {err}");
                                }
                            });
                        }
                        "sign_out" => {
                            tauri::async_runtime::spawn(async move {
                                let auth = {
                                    let s = state.lock().await;
                                    s.auth.clone()
                                };
                                if let Err(err) = auth.clear_token().await {
                                    warn!("sign-out failed: {err}");
                                }
                            });
                        }
                        "status" => {
                            let handle = app.app_handle().clone();
                            tauri::async_runtime::spawn(async move {
                                let supervisor = {
                                    let s = state.lock().await;
                                    s.supervisor.clone()
                                };
                                if let Ok(json) = serde_json::to_string_pretty(&supervisor.status().await) {
                                    let _ = handle.emit("collector://status", json);
                                }
                            });
                        }
                        "quit" => {
                            let handle = app.app_handle().clone();
                            tauri::async_runtime::spawn(async move {
                                let supervisor = {
                                    let s = state.lock().await;
                                    s.supervisor.clone()
                                };
                                let _ = supervisor.stop().await;
                                handle.exit(0);
                            });
                        }
                        _ => {}
                    }
                })
                .build(app)?;

            // Background reporter loop.
            let state2 = app.state::<Arc<Mutex<AppState>>>().inner().clone();
            tauri::async_runtime::spawn(async move {
                let (sink, cfg, auth, report_lock) = {
                    let s = state2.lock().await;
                    (
                        s.sink.clone(),
                        s.cfg.clone(),
                        s.auth.clone(),
                        s.report_lock.clone(),
                    )
                };
                loop {
                    if let Err(err) = reporter_loop(sink.clone(), cfg.clone(), auth.clone(), report_lock.clone()).await
                    {
                        warn!("reporter loop exited with error: {err}");
                        tokio::time::sleep(StdDuration::from_secs(30)).await;
                        continue;
                    }
                    // reporter_loop is intended to run forever; if it returns Ok, restart anyway.
                    tokio::time::sleep(StdDuration::from_secs(5)).await;
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_status,
            pause_collection,
            resume_collection,
            export_jsonl,
            get_auth_status,
            get_capture_diagnostics,
            get_permission_status,
            open_accessibility_settings,
            open_screen_recording_settings,
            start_sign_in,
            request_permissions,
            sign_out,
            trigger_report_now
        ])
        .run(tauri::generate_context!())
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;

    Ok(())
}

#[cfg(target_os = "macos")]
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const std::ffi::c_void) -> bool;
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

#[cfg(target_os = "macos")]
fn permission_status() -> PermissionStatus {
    PermissionStatus {
        accessibility_granted: unsafe { AXIsProcessTrusted() },
        screen_recording_granted: unsafe { CGPreflightScreenCaptureAccess() },
    }
}

#[cfg(not(target_os = "macos"))]
fn permission_status() -> PermissionStatus {
    PermissionStatus {
        accessibility_granted: true,
        screen_recording_granted: true,
    }
}

#[cfg(target_os = "macos")]
fn request_missing_permissions() {
    let status = permission_status();

    if !status.accessibility_granted {
        let key = CFString::new("AXTrustedCheckOptionPrompt");
        let value = CFBoolean::true_value();
        let options = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), value.as_CFType())]);
        let _ = unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef() as *const _) };
    }

    if !status.screen_recording_granted {
        let granted = unsafe { CGRequestScreenCaptureAccess() };
        if !granted {
            let _ = std::process::Command::new("open")
                .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
                .status();
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn request_missing_permissions() {}

#[cfg(target_os = "macos")]
fn open_system_settings_url(url: &str) -> Result<(), String> {
    std::process::Command::new("open")
        .arg(url)
        .status()
        .map_err(|e| e.to_string())
        .and_then(|status| {
            if status.success() {
                Ok(())
            } else {
                Err(format!("failed to open settings url: {url}"))
            }
        })
}

#[cfg(not(target_os = "macos"))]
fn open_system_settings_url(_url: &str) -> Result<(), String> {
    Ok(())
}

// -----------------------
// Auth + reporter runtime
// -----------------------

#[derive(Clone)]
struct AuthManager {
    store_path: PathBuf,
    cache: Arc<tokio::sync::RwLock<TokenCache>>,
}

#[derive(Debug, Default, Clone)]
struct TokenCache {
    token: Option<String>,
    token_id: Option<String>,
    created_at: Option<String>,
    loaded: bool,
}

impl AuthManager {
    fn new(store_path: PathBuf) -> Self {
        Self {
            store_path,
            cache: Arc::new(tokio::sync::RwLock::new(TokenCache::default())),
        }
    }

    async fn load_from_store(&self) -> anyhow::Result<()> {
        #[derive(serde::Deserialize)]
        struct AuthFile {
            token: String,
            token_id: Option<String>,
            created_at: String,
        }

        let contents = match tokio::fs::read_to_string(&self.store_path).await {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut c = self.cache.write().await;
                c.token = None;
                c.token_id = None;
                c.created_at = None;
                c.loaded = true;
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        };

        let parsed: AuthFile = match serde_json::from_str(&contents) {
            Ok(v) => v,
            Err(_) => {
                // Corrupt/partial file; treat as signed out.
                let mut c = self.cache.write().await;
                c.token = None;
                c.token_id = None;
                c.created_at = None;
                c.loaded = true;
                return Ok(());
            }
        };
        let mut c = self.cache.write().await;
        c.token = Some(parsed.token);
        c.token_id = parsed.token_id;
        c.created_at = Some(parsed.created_at);
        c.loaded = true;
        Ok(())
    }

    async fn status(&self) -> anyhow::Result<AuthStatus> {
        if !self.cache.read().await.loaded {
            self.load_from_store().await?;
        }

        let c = self.cache.read().await.clone();

        Ok(AuthStatus {
            signed_in: c.token.is_some(),
            store: "file".to_string(),
            token_kind: if c.token.is_some() {
                "collector_token".to_string()
            } else {
                "none".to_string()
            },
        })
    }

    async fn interactive_sign_in(&self, cfg: Arc<AppConfig>) -> anyhow::Result<()> {
        let received = run_loopback_sign_in(cfg).await?;
        self.set_token(&received.token, received.token_id.as_deref())
            .await?;
        Ok(())
    }

    async fn clear_token(&self) -> anyhow::Result<()> {
        let _ = tokio::fs::remove_file(&self.store_path).await;

        let mut c = self.cache.write().await;
        c.token = None;
        c.token_id = None;
        c.created_at = None;
        c.loaded = true;
        Ok(())
    }

    async fn get_token(&self) -> anyhow::Result<Option<String>> {
        if !self.cache.read().await.loaded {
            self.load_from_store().await?;
        }
        Ok(self.cache.read().await.token.clone())
    }

    async fn set_token(&self, token: &str, token_id: Option<&str>) -> anyhow::Result<()> {
        #[derive(serde::Serialize)]
        struct AuthFile<'a> {
            token: &'a str,
            token_id: Option<&'a str>,
            created_at: String,
        }

        // Update cache first so UI updates immediately.
        {
            let mut c = self.cache.write().await;
            c.token = Some(token.to_string());
            c.token_id = token_id.map(|s| s.to_string());
            c.created_at = Some(Utc::now().to_rfc3339());
            c.loaded = true;
        }

        if let Some(parent) = self.store_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        let payload = AuthFile {
            token,
            token_id,
            created_at: Utc::now().to_rfc3339(),
        };
        let json = serde_json::to_vec_pretty(&payload)?;

        // Write atomically.
        let tmp = self.store_path.with_extension("json.tmp");
        tokio::fs::write(&tmp, json).await?;
        tokio::fs::rename(&tmp, &self.store_path).await?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct ReceivedAuth {
    token: String,
    token_id: Option<String>,
}

async fn run_loopback_sign_in(cfg: Arc<AppConfig>) -> anyhow::Result<ReceivedAuth> {
    use axum::{
        extract::Form,
        extract::State,
        http::{header, HeaderMap, StatusCode},
        response::IntoResponse,
        routing::post,
        Json, Router,
    };
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    #[derive(Clone)]
    struct Shared {
        expected_state: String,
        token_tx: Arc<Mutex<Option<oneshot::Sender<ReceivedAuth>>>>,
        shutdown_tx: Arc<Mutex<Option<oneshot::Sender<()>>>>,
    }

    #[derive(serde::Deserialize, Clone)]
    struct CallbackBody {
        token: String,
        token_id: Option<String>,
        state: String,
    }

    async fn preflight() -> impl IntoResponse {
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".parse().unwrap());
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            "POST, OPTIONS".parse().unwrap(),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            "content-type".parse().unwrap(),
        );
        (StatusCode::NO_CONTENT, headers)
    }

    async fn callback(
        State(shared): State<Shared>,
        Json(body): Json<CallbackBody>,
    ) -> impl IntoResponse {
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".parse().unwrap());

        if body.state != shared.expected_state {
            return (StatusCode::BAD_REQUEST, headers, "bad state").into_response();
        }

        {
            let mut tx = shared.token_tx.lock().await;
            if let Some(tx) = tx.take() {
                let _ = tx.send(ReceivedAuth {
                    token: body.token,
                    token_id: body.token_id,
                });
            }
        }
        {
            let mut tx = shared.shutdown_tx.lock().await;
            if let Some(tx) = tx.take() {
                let _ = tx.send(());
            }
        }

        (
            StatusCode::OK,
            headers,
            "ok (you can close this tab and return to the desktop app)",
        )
            .into_response()
    }

    async fn callback_form(
        State(shared): State<Shared>,
        Form(body): Form<CallbackBody>,
    ) -> impl IntoResponse {
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".parse().unwrap());

        if body.state != shared.expected_state {
            return (StatusCode::BAD_REQUEST, headers, "bad state").into_response();
        }

        {
            let mut tx = shared.token_tx.lock().await;
            if let Some(tx) = tx.take() {
                let _ = tx.send(ReceivedAuth {
                    token: body.token,
                    token_id: body.token_id,
                });
            }
        }
        {
            let mut tx = shared.shutdown_tx.lock().await;
            if let Some(tx) = tx.take() {
                let _ = tx.send(());
            }
        }

        (
            StatusCode::OK,
            headers,
            "ok (you can close this tab and return to the desktop app)",
        )
            .into_response()
    }

    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let addr = listener.local_addr()?;
    let callback_url = format!("http://127.0.0.1:{}/callback", addr.port());
    let callback_form_url = format!("http://127.0.0.1:{}/callback_form", addr.port());
    let expected_state = uuid::Uuid::new_v4().to_string();

    let (token_tx, token_rx) = oneshot::channel::<ReceivedAuth>();
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let shared = Shared {
        expected_state: expected_state.clone(),
        token_tx: Arc::new(Mutex::new(Some(token_tx))),
        shutdown_tx: Arc::new(Mutex::new(Some(shutdown_tx))),
    };

    let app = Router::new()
        .route("/callback", post(callback).options(preflight))
        .route("/callback_form", post(callback_form).options(preflight))
        .with_state(shared);

    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        let _ = shutdown_rx.await;
    });
    tokio::spawn(async move {
        let _ = server.await;
    });

    let url = format!(
        "{}/desktop-auth?callback={}&callback_form={}&state={}{}",
        cfg.web_base_url.trim_end_matches('/'),
        url_encode(&callback_url),
        url_encode(&callback_form_url),
        url_encode(&expected_state),
        cfg.clerk_token_template
            .as_deref()
            .map(|t| format!("&template={}", url_encode(t)))
            .unwrap_or_default(),
    );

    // macOS-first: this repo is currently macOS-only for collection. Keep it simple.
    let _ = std::process::Command::new("open").arg(&url).spawn();

    let token = tokio::time::timeout(StdDuration::from_secs(300), token_rx).await??;
    Ok(token)
}

fn url_encode(s: &str) -> String {
    // Minimal percent-encoding for query values.
    let mut out = String::with_capacity(s.len() + 16);
    for b in s.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            other => {
                out.push('%');
                out.push_str(&format!("{:02X}", other));
            }
        }
    }
    out
}

fn align_down_by_seconds(t: DateTime<Utc>, interval_seconds: i64) -> DateTime<Utc> {
    let ts = t.timestamp();
    let aligned = ts - (ts.rem_euclid(interval_seconds));
    Utc.timestamp_opt(aligned, 0).single().unwrap_or(t)
}

async fn reporter_loop(
    sink: Arc<SqliteEventSink>,
    cfg: Arc<AppConfig>,
    auth: Arc<AuthManager>,
    report_lock: Arc<tokio::sync::Mutex<()>>,
) -> anyhow::Result<()> {
    let interval_seconds = cfg.report_interval_minutes * 60;
    let grace_seconds = cfg.report_grace_seconds;

    let client = reqwest::Client::builder()
        .timeout(StdDuration::from_secs(120))
        .build()?;

    let init = align_down_by_seconds(Utc::now(), interval_seconds);
    let mut next_window_start = sink.get_or_init_next_window_start(init).await?;

    loop {
        let now = Utc::now();
        let current_aligned =
            align_down_by_seconds(now - chrono::Duration::seconds(grace_seconds), interval_seconds);

        // Don't allow concurrent manual triggers.
        let _guard = report_lock.lock().await;
        while next_window_start < current_aligned {
            let window_start = next_window_start;
            let window_end = window_start + chrono::Duration::seconds(interval_seconds);

            let outcome = match upload_window(
                &sink,
                &cfg,
                &auth,
                &client,
                window_start,
                window_end,
                UploadMode::CompletedWindow,
            )
            .await
            {
                Ok(o) => o,
                Err(err) => {
                    sink.upsert_report_window(
                        window_start,
                        window_end,
                        None,
                        "failed",
                        Some(&err.to_string()),
                    )
                    .await?;
                    break;
                }
            };

            match outcome {
                UploadOutcome::Uploaded { .. } | UploadOutcome::SkippedEmpty => {
                    sink.set_next_window_start(window_end).await?;
                    next_window_start = window_end;
                }
                UploadOutcome::Queued { .. } | UploadOutcome::BlockedAuth | UploadOutcome::Failed { .. } => {
                    // Do not advance watermark; try again after sign-in / transient recovery.
                    break;
                }
            }
        }
        drop(_guard);

        // Sleep until just after the next boundary.
        let now = Utc::now();
        let base = align_down_by_seconds(now, interval_seconds) + chrono::Duration::seconds(interval_seconds);
        let wake = base + chrono::Duration::seconds(grace_seconds);
        let dur = (wake - now)
            .to_std()
            .unwrap_or_else(|_| StdDuration::from_secs(30));
        tokio::time::sleep(dur.min(StdDuration::from_secs(300))).await;
    }
}

#[derive(Debug, Clone, Copy)]
enum UploadMode {
    CompletedWindow,
    PartialTestWindow,
}

#[derive(Debug, Clone)]
enum UploadOutcome {
    Uploaded { job_id: String },
    Queued { job_id: String },
    SkippedEmpty,
    BlockedAuth,
    Failed { status: u16, body: String },
}

async fn upload_window(
    sink: &SqliteEventSink,
    cfg: &AppConfig,
    auth: &AuthManager,
    client: &reqwest::Client,
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
    mode: UploadMode,
) -> anyhow::Result<UploadOutcome> {
    // If we already queued a job for this completed window, don't re-upload. Just poll.
    if matches!(mode, UploadMode::CompletedWindow) {
        #[derive(sqlx::FromRow)]
        struct Existing {
            job_id: Option<String>,
            status: String,
        }
        let existing: Option<Existing> = sqlx::query_as(
            "SELECT job_id, status FROM report_windows WHERE window_start = ?1",
        )
        .bind(window_start.to_rfc3339())
        .fetch_optional(sink.pool())
        .await?;

        if let Some(ex) = existing {
            if let Some(job_id) = ex.job_id {
                if ex.status == "queued" || ex.status == "running" {
                    let polled = poll_job_until_done(
                        sink,
                        cfg,
                        auth,
                        client,
                        window_start,
                        window_end,
                        &job_id,
                    )
                    .await?;
                    return Ok(polled);
                }
            }
        }
    }

    // Skip empty windows. For partial uploads, just no-op.
    let start_s = window_start.to_rfc3339();
    let end_s = window_end.to_rfc3339();
    let shot_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM screenshots WHERE ts >= ?1 AND ts < ?2")
            .bind(&start_s)
            .bind(&end_s)
            .fetch_one(sink.pool())
            .await?;
    let key_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM key_events WHERE ts >= ?1 AND ts < ?2")
            .bind(&start_s)
            .bind(&end_s)
            .fetch_one(sink.pool())
            .await?;

    if shot_count == 0 && key_count == 0 {
        if matches!(mode, UploadMode::CompletedWindow) {
            sink.upsert_report_window(window_start, window_end, None, "skipped", Some("empty window"))
                .await?;
        }
        return Ok(UploadOutcome::SkippedEmpty);
    }

    let token = match auth.get_token().await? {
        Some(t) => t,
        None => {
            if matches!(mode, UploadMode::CompletedWindow) {
                sink.upsert_report_window(
                    window_start,
                    window_end,
                    None,
                    "blocked_auth",
                    Some("not signed in"),
                )
                .await?;
            }
            return Ok(UploadOutcome::BlockedAuth);
        }
    };

    let tmp_dir = cfg.data_dir.join("tmp");
    tokio::fs::create_dir_all(&tmp_dir).await?;

    let stamp = window_start.timestamp();
    let jsonl_path = tmp_dir.join(format!("report-{}.jsonl", stamp));
    let zip_path = tmp_dir.join(format!("screenshots-{}.zip", stamp));

    let _rows = export_jsonl::export_jsonl(sink.pool(), window_start, window_end, &jsonl_path).await?;

    let shots = sink.list_screenshots_for_zip(window_start, window_end).await?;
    let zip_path2 = zip_path.clone();
    tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        use std::io::Write;
        let f = std::fs::File::create(&zip_path2)?;
        let mut zw = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);

        for (id, path) in shots {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| format!(".{}", e))
                .unwrap_or_else(|| ".jpg".to_string());
            let name = format!("{}{}", id, ext);
            match std::fs::read(&path) {
                Ok(bytes) => {
                    zw.start_file(name, opts)?;
                    zw.write_all(&bytes)?;
                }
                Err(err) => {
                    eprintln!("missing screenshot {}: {}", path.display(), err);
                }
            }
        }
        zw.finish()?;
        Ok(())
    })
    .await??;

    let events_bytes = tokio::fs::read(&jsonl_path).await?;
    let zip_bytes = tokio::fs::read(&zip_path).await?;

    let form = reqwest::multipart::Form::new()
        .text("window_start", window_start.to_rfc3339())
        .text("window_end", window_end.to_rfc3339())
        .part(
            "events_jsonl",
            reqwest::multipart::Part::bytes(events_bytes)
                .file_name("events.jsonl")
                .mime_str("application/jsonl")?,
        )
        .part(
            "screenshots_zip",
            reqwest::multipart::Part::bytes(zip_bytes)
                .file_name("screenshots.zip")
                .mime_str("application/zip")?,
        );

    if matches!(mode, UploadMode::CompletedWindow) {
        sink.upsert_report_window(window_start, window_end, None, "running", None)
            .await?;
    }

    let res = client
        .post(format!(
            "{}/report/log",
            cfg.backend_base_url.trim_end_matches('/')
        ))
        .header(reqwest::header::AUTHORIZATION, format!("Bearer {}", token))
        .multipart(form)
        .send()
        .await?;

    if !res.status().is_success() {
        let status = res.status().as_u16();
        let body = res.text().await.unwrap_or_default();
        if status == 401 || status == 403 {
            // Token invalid/revoked.
            let _ = auth.clear_token().await;
            if matches!(mode, UploadMode::CompletedWindow) {
                sink.upsert_report_window(window_start, window_end, None, "blocked_auth", Some(&body))
                    .await?;
            }
            return Ok(UploadOutcome::BlockedAuth);
        }
        if matches!(mode, UploadMode::CompletedWindow) {
            sink.upsert_report_window(window_start, window_end, None, "failed", Some(&body))
                .await?;
        }
        return Ok(UploadOutcome::Failed { status, body });
    }

    #[derive(serde::Deserialize)]
    struct Accepted {
        job_id: String,
    }
    let accepted: Accepted = res.json().await?;

    if matches!(mode, UploadMode::CompletedWindow) {
        sink.upsert_report_window(window_start, window_end, Some(&accepted.job_id), "queued", None)
            .await?;
    }

    // For test uploads, don't poll and don't delete.
    if matches!(mode, UploadMode::PartialTestWindow) {
        let _ = tokio::fs::remove_file(&jsonl_path).await;
        let _ = tokio::fs::remove_file(&zip_path).await;
        return Ok(UploadOutcome::Uploaded { job_id: accepted.job_id });
    }

    // For completed-window uploads, after the backend has accepted the payload we can delete the
    // temp artifacts immediately. The actual screenshots + DB rows are deleted only when the job
    // succeeds. Don't block on polling here — the background reporter_loop will pick it up.
    let _ = tokio::fs::remove_file(&jsonl_path).await;
    let _ = tokio::fs::remove_file(&zip_path).await;

    Ok(UploadOutcome::Queued { job_id: accepted.job_id })
}

async fn poll_job_until_done(
    sink: &SqliteEventSink,
    cfg: &AppConfig,
    auth: &AuthManager,
    client: &reqwest::Client,
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
    job_id: &str,
) -> anyhow::Result<UploadOutcome> {
    let token = match auth.get_token().await? {
        Some(t) => t,
        None => {
            sink.upsert_report_window(window_start, window_end, Some(job_id), "blocked_auth", Some("not signed in"))
                .await?;
            return Ok(UploadOutcome::BlockedAuth);
        }
    };

    #[derive(serde::Deserialize)]
    struct JobResp {
        status: String,
        error: Option<String>,
    }

    let mut backoff = StdDuration::from_millis(500);
    let deadline = std::time::Instant::now() + StdDuration::from_secs(180);
    let mut last: Option<JobResp> = None;
    while std::time::Instant::now() < deadline {
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(StdDuration::from_secs(5));

        let jr = client
            .get(format!(
                "{}/report/log/jobs/{}",
                cfg.backend_base_url.trim_end_matches('/'),
                job_id
            ))
            .header(reqwest::header::AUTHORIZATION, format!("Bearer {}", token))
            .send()
            .await?;
        if !jr.status().is_success() {
            continue;
        }
        let body: JobResp = jr.json().await?;
        if body.status == "succeeded" || body.status == "failed" {
            last = Some(body);
            break;
        }
        last = Some(body);
    }

    let Some(last) = last else {
        // If we couldn't fetch any status, don't fail permanently; retry later.
        sink.upsert_report_window(window_start, window_end, Some(job_id), "queued", Some("job status unavailable; will retry"))
            .await?;
        return Ok(UploadOutcome::Queued {
            job_id: job_id.to_string(),
        });
    };

    if last.status != "succeeded" && last.status != "failed" {
        // Job still queued/running; don't mark failed.
        sink.upsert_report_window(
            window_start,
            window_end,
            Some(job_id),
            &last.status,
            Some("job still running/queued; will retry"),
        )
        .await?;
        return Ok(UploadOutcome::Queued {
            job_id: job_id.to_string(),
        });
    }

    if last.status != "succeeded" {
        sink.upsert_report_window(window_start, window_end, Some(job_id), "failed", last.error.as_deref())
            .await?;
        return Ok(UploadOutcome::Failed {
            status: 0,
            body: last.error.unwrap_or_else(|| "job failed".to_string()),
        });
    }

    sink.upsert_report_window(window_start, window_end, Some(job_id), "succeeded", None)
        .await?;

    // Delete only data strictly inside [window_start, window_end).
    let paths = sink.list_screenshot_paths_in_window(window_start, window_end).await?;
    let _counts = sink.delete_window_rows(window_start, window_end).await?;
    for p in paths {
        match tokio::fs::remove_file(&p).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => warn!("failed to delete screenshot {}: {}", p.display(), e),
        }
    }

    Ok(UploadOutcome::Uploaded {
        job_id: job_id.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn auth_store_roundtrip_and_clear() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("auth.json");

        let auth = AuthManager::new(path.clone());
        assert_eq!(auth.get_token().await.unwrap(), None);

        auth.set_token("li_ct_test_token", Some("token-id-1"))
            .await
            .unwrap();

        let auth2 = AuthManager::new(path);
        auth2.load_from_store().await.unwrap();
        assert_eq!(
            auth2.get_token().await.unwrap().as_deref(),
            Some("li_ct_test_token")
        );

        auth2.clear_token().await.unwrap();
        assert_eq!(auth2.get_token().await.unwrap(), None);
    }
}
