use std::sync::Arc;

use chrono::{Duration, Utc};
use parking_lot::Mutex;
use tokio::{sync::RwLock, task::JoinHandle};
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::{
    CollectorStatus, ContextProvider, EventSink, InputEvent, InputSource, PauseReason, PowerSessionProvider,
    ScreenshotEvent, ScreenshotSource, Segmenter, SessionState, StatusProvider,
};

#[derive(Debug, Clone)]
pub struct SupervisorConfig {
    pub screenshot_interval: Duration,
    pub retention_days: i64,
    pub queue_max_depth: usize,
}

impl Default for SupervisorConfig {
    fn default() -> Self {
        Self {
            screenshot_interval: Duration::minutes(3),
            retention_days: 30,
            queue_max_depth: 10_000,
        }
    }
}

pub struct Supervisor {
    sink: Arc<dyn EventSink>,
    context: Arc<dyn ContextProvider>,
    power: Arc<dyn PowerSessionProvider>,
    screenshot_source: Arc<dyn ScreenshotSource>,
    input_source: Arc<dyn InputSource>,
    cfg: SupervisorConfig,
    state: Arc<RwLock<CollectorStatus>>,
    segmenter: Arc<Mutex<Segmenter>>,
    handles: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

impl Supervisor {
    pub fn new(
        sink: Arc<dyn EventSink>,
        context: Arc<dyn ContextProvider>,
        power: Arc<dyn PowerSessionProvider>,
        screenshot_source: Arc<dyn ScreenshotSource>,
        input_source: Arc<dyn InputSource>,
        cfg: SupervisorConfig,
    ) -> Self {
        Self {
            sink,
            context,
            power,
            screenshot_source,
            input_source,
            cfg,
            state: Arc::new(RwLock::new(CollectorStatus {
                running: false,
                paused_reason: None,
                last_capture_at: None,
                queue_depth: 0,
                dropped_events: 0,
            })),
            segmenter: Arc::new(Mutex::new(Segmenter::default())),
            handles: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub async fn start(&self) -> anyhow::Result<()> {
        self.sink.close_orphan_segments(Utc::now()).await?;
        {
            let mut state = self.state.write().await;
            state.running = true;
        }

        self.spawn_screenshot_loop();
        self.spawn_input_loop();
        self.spawn_retention_loop();
        self.persist_status().await
    }

    fn spawn_screenshot_loop(&self) {
        fn next_aligned_instant(period: std::time::Duration) -> tokio::time::Instant {
            use std::time::{SystemTime, UNIX_EPOCH};

            // Align ticks to wall-clock boundaries to avoid drift across restarts:
            // wait until the next multiple of `period` (in seconds) since the UNIX epoch.
            // Sub-second alignment isn't important here; screenshots are taken on the order of minutes.
            let period_secs = period.as_secs().max(1);
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_else(|_| std::time::Duration::from_secs(0));
            let now_secs = now.as_secs();

            let rem = now_secs % period_secs;
            let wait_secs = if rem == 0 {
                period_secs
            } else {
                period_secs - rem
            };

            let subsec = std::time::Duration::from_nanos(now.subsec_nanos() as u64);
            let mut wait = std::time::Duration::from_secs(wait_secs);
            if wait > subsec {
                wait -= subsec;
            }
            if wait.is_zero() {
                wait = std::time::Duration::from_millis(1);
            }

            tokio::time::Instant::now() + wait
        }

        let sink = Arc::clone(&self.sink);
        let context_provider = Arc::clone(&self.context);
        let power_provider = Arc::clone(&self.power);
        let source = Arc::clone(&self.screenshot_source);
        let state = Arc::clone(&self.state);
        let interval = self.cfg.screenshot_interval;

        let handle = tokio::spawn(async move {
            let period = interval
                .to_std()
                .unwrap_or_else(|_| std::time::Duration::from_secs(60));
            let start = next_aligned_instant(period);
            let mut ticker = tokio::time::interval_at(start, period);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                ticker.tick().await;

                let paused = {
                    let s = state.read().await;
                    matches!(s.paused_reason, Some(PauseReason::Manual))
                };
                if paused {
                    continue;
                }

                match power_provider.session_state() {
                    SessionState::AwakeUnlocked => {
                        {
                            let mut st = state.write().await;
                            if matches!(
                                st.paused_reason,
                                Some(PauseReason::Locked) | Some(PauseReason::Sleeping)
                            ) {
                                st.paused_reason = None;
                            }
                        }
                        let context = match context_provider.active_context() {
                            Ok(c) => c,
                            Err(err) => {
                                warn!("failed to resolve context: {err}");
                                continue;
                            }
                        };
                        if let Err(err) = sink.write_context(context.clone()).await {
                            warn!("failed to persist context: {err}");
                        }

                        match source.capture_active_display().await {
                            Ok(capture) => {
                                let event = ScreenshotEvent {
                                    id: Uuid::new_v4(),
                                    ts: Utc::now(),
                                    display_id: capture.display_id,
                                    image_path: String::new(),
                                    sha256: String::new(),
                                    width: capture.width,
                                    height: capture.height,
                                    bytes: capture.bytes.len() as i64,
                                    context_ref: context.id,
                                    bundle_id: context.bundle_id.clone(),
                                    app_name: context.app_name.clone(),
                                    window_title: context.window_title.clone(),
                                };

                                if let Err(err) = sink.write_screenshot(event, capture.bytes).await {
                                    error!("failed to persist screenshot: {err}");
                                } else {
                                    let mut st = state.write().await;
                                    st.last_capture_at = Some(Utc::now());
                                }
                            }
                            Err(err) => warn!("screenshot capture failed: {err}"),
                        }
                    }
                    SessionState::Locked => {
                        let mut st = state.write().await;
                        st.paused_reason = Some(PauseReason::Locked);
                    }
                    SessionState::Sleeping => {
                        let mut st = state.write().await;
                        st.paused_reason = Some(PauseReason::Sleeping);
                    }
                }
            }
        });
        self.handles.lock().push(handle);
    }

    fn spawn_input_loop(&self) {
        let sink = Arc::clone(&self.sink);
        let source = Arc::clone(&self.input_source);
        let context_provider = Arc::clone(&self.context);
        let power_provider = Arc::clone(&self.power);
        let state = Arc::clone(&self.state);
        let segmenter = Arc::clone(&self.segmenter);

        let handle = tokio::spawn(async move {
            loop {
                let paused = {
                    let st = state.read().await;
                    matches!(st.paused_reason, Some(PauseReason::Manual))
                };
                if paused || power_provider.session_state() != SessionState::AwakeUnlocked {
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                    continue;
                }

                match source.next_event().await {
                    Ok(InputEvent::Click {
                        button,
                        x,
                        y,
                        ts,
                        secure_input: _,
                    }) => {
                        let _ = (button, x, y); // click is used only as a segmentation boundary (not persisted)
                        let context = match context_provider.active_context() {
                            Ok(c) => c,
                            Err(err) => {
                                warn!("failed to resolve context for click: {err}");
                                continue;
                            }
                        };
                        if let Err(err) = sink.write_context(context.clone()).await {
                            warn!("failed to write context for click: {err}");
                        }

                        let (closed, opened) = {
                            let mut s = segmenter.lock();
                            s.on_click(ts, &context)
                        };

                        if let Some(closed) = closed {
                            if let Err(err) = sink.write_typing_segment(closed).await {
                                error!("failed to close segment: {err}");
                            }
                        }
                        if let Err(err) = sink.write_typing_segment(opened).await {
                            error!("failed to open new segment: {err}");
                        }
                    }
                    Ok(InputEvent::Key {
                        key_code,
                        modifiers,
                        text_repr,
                        is_repeat,
                        ts,
                        secure_input,
                    }) => {
                        let segment_id = {
                            let s = segmenter.lock();
                            s.current_segment_id()
                        };

                        if let Some(segment_id) = segment_id {
                            let key = crate::KeyEvent {
                                id: Uuid::new_v4(),
                                segment_id,
                                ts,
                                key_code,
                                modifiers,
                                text_repr: if secure_input { None } else { text_repr },
                                is_repeat,
                                redacted: secure_input,
                            };
                            if let Err(err) = sink.write_key_event(key.clone()).await {
                                warn!("failed to persist key event: {err}");
                            } else {
                                let mut s = segmenter.lock();
                                s.on_key(&key);
                            }
                        }
                    }
                    Err(err) => {
                        warn!("input source error: {err}");
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    }
                }
            }
        });
        self.handles.lock().push(handle);
    }

    fn spawn_retention_loop(&self) {
        let sink = Arc::clone(&self.sink);
        let retention_days = self.cfg.retention_days;

        let handle = tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
                let cutoff = Utc::now() - Duration::days(retention_days);
                if let Err(err) = sink.purge_older_than(cutoff).await {
                    warn!("retention purge failed: {err}");
                }
            }
        });

        self.handles.lock().push(handle);
    }

    pub async fn stop(&self) -> anyhow::Result<()> {
        {
            let mut state = self.state.write().await;
            state.running = false;
            state.paused_reason = Some(PauseReason::Manual);
        }

        let closed = {
            let mut seg = self.segmenter.lock();
            seg.force_close(Utc::now(), "shutdown")
        };
        if let Some(segment) = closed {
            self.sink.write_typing_segment(segment).await?;
        }

        for handle in self.handles.lock().drain(..) {
            handle.abort();
        }

        self.persist_status().await?;
        info!("supervisor stopped");
        Ok(())
    }

    async fn persist_status(&self) -> anyhow::Result<()> {
        let status = self.state.read().await.clone();
        self.sink.update_collector_status(status).await
    }
}

#[async_trait::async_trait]
impl StatusProvider for Supervisor {
    async fn status(&self) -> CollectorStatus {
        self.state.read().await.clone()
    }

    async fn pause(&self, reason: PauseReason) -> anyhow::Result<()> {
        {
            let mut state = self.state.write().await;
            state.paused_reason = Some(reason);
        }

        let segment = {
            let mut segmenter = self.segmenter.lock();
            segmenter.force_close(Utc::now(), "pause")
        };
        if let Some(segment) = segment {
            self.sink.write_typing_segment(segment).await?;
        }

        self.persist_status().await
    }

    async fn resume(&self) -> anyhow::Result<()> {
        {
            let mut state = self.state.write().await;
            state.paused_reason = None;
        }
        self.persist_status().await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use chrono::Utc;

    use crate::{
        ActivityContext, CollectorStatus, ContextProvider, EventSink, HealthState, InputEvent,
        InputSource, KeyEvent, PauseReason, PowerSessionProvider, ScreenshotEvent, ScreenshotSource,
        SessionState, StatusProvider, Supervisor, SupervisorConfig, TypingSegment,
    };

    struct MockContext;

    impl ContextProvider for MockContext {
        fn active_context(&self) -> anyhow::Result<ActivityContext> {
            Ok(ActivityContext {
                id: uuid::Uuid::new_v4(),
                ts: Utc::now(),
                bundle_id: "com.example.app".to_string(),
                app_name: "Example".to_string(),
                window_title: Some("Title".to_string()),
                display_id: 1,
            })
        }
    }

    struct MockPower;

    impl PowerSessionProvider for MockPower {
        fn session_state(&self) -> SessionState {
            SessionState::AwakeUnlocked
        }
    }

    struct MockScreenshot;

    #[async_trait::async_trait]
    impl ScreenshotSource for MockScreenshot {
        async fn capture_active_display(&self) -> anyhow::Result<crate::CapturedImage> {
            Ok(crate::CapturedImage {
                display_id: 1,
                width: 2,
                height: 2,
                bytes: vec![0; 4],
            })
        }
    }

    struct MockInput;

    #[async_trait::async_trait]
    impl InputSource for MockInput {
        async fn next_event(&self) -> anyhow::Result<InputEvent> {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            Ok(InputEvent::Click {
                button: 1,
                x: 1.0,
                y: 1.0,
                ts: Utc::now(),
                secure_input: false,
            })
        }
    }

    struct MockSink;

    #[async_trait::async_trait]
    impl EventSink for MockSink {
        async fn write_context(&self, _context: ActivityContext) -> anyhow::Result<()> {
            Ok(())
        }
        async fn write_screenshot(&self, _event: ScreenshotEvent, _bytes: Vec<u8>) -> anyhow::Result<()> {
            Ok(())
        }
        async fn write_typing_segment(&self, _event: TypingSegment) -> anyhow::Result<()> {
            Ok(())
        }
        async fn write_key_event(&self, _event: KeyEvent) -> anyhow::Result<()> {
            Ok(())
        }
        async fn update_collector_status(&self, _status: CollectorStatus) -> anyhow::Result<()> {
            Ok(())
        }
        async fn close_orphan_segments(&self, _ended_at: chrono::DateTime<Utc>) -> anyhow::Result<()> {
            Ok(())
        }
        async fn purge_older_than(&self, _cutoff: chrono::DateTime<Utc>) -> anyhow::Result<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn pause_and_resume_changes_status() {
        let sup = Supervisor::new(
            Arc::new(MockSink),
            Arc::new(MockContext),
            Arc::new(MockPower),
            Arc::new(MockScreenshot),
            Arc::new(MockInput),
            SupervisorConfig::default(),
        );

        sup.pause(PauseReason::Manual).await.expect("pause should work");
        let paused = sup.status().await;
        assert_eq!(paused.paused_reason, Some(PauseReason::Manual));

        sup.resume().await.expect("resume should work");
        let resumed = sup.status().await;
        assert!(resumed.paused_reason.is_none());
    }

    #[test]
    fn health_state_enum_compiles() {
        let state = HealthState::Healthy;
        assert!(matches!(state, HealthState::Healthy));
    }
}
