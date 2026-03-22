use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::{ActivityContext, KeyEvent, TypingSegment};

#[derive(Debug, Default)]
pub struct Segmenter {
    current: Option<TypingSegment>,
}

impl Segmenter {
    pub fn on_click(
        &mut self,
        click_ts: DateTime<Utc>,
        context: &ActivityContext,
    ) -> (Option<TypingSegment>, TypingSegment) {
        let mut closed = None;
        if let Some(mut open) = self.current.take() {
            open.ended_at = Some(click_ts);
            open.close_reason = Some("next_click".to_string());
            closed = Some(open);
        }

        let opened = TypingSegment {
            id: Uuid::new_v4(),
            started_at: click_ts,
            ended_at: None,
            context_ref: context.id,
            key_count: 0,
            close_reason: None,
            bundle_id: context.bundle_id.clone(),
            app_name: context.app_name.clone(),
            window_title: context.window_title.clone(),
        };
        self.current = Some(opened.clone());
        (closed, opened)
    }

    pub fn on_key(&mut self, key: &KeyEvent) {
        if let Some(seg) = self.current.as_mut() {
            if seg.id == key.segment_id {
                seg.key_count += 1;
            }
        }
    }

    pub fn current_segment_id(&self) -> Option<Uuid> {
        self.current.as_ref().map(|s| s.id)
    }

    pub fn force_close(&mut self, ts: DateTime<Utc>, reason: &str) -> Option<TypingSegment> {
        if let Some(mut seg) = self.current.take() {
            seg.ended_at = Some(ts);
            seg.close_reason = Some(reason.to_string());
            return Some(seg);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use crate::{ActivityContext, Segmenter};

    #[test]
    fn closes_previous_segment_when_next_click_arrives() {
        let now = Utc::now();
        let mut segmenter = Segmenter::default();

        let ctx = ActivityContext {
            id: uuid::Uuid::new_v4(),
            ts: now,
            bundle_id: "com.example".to_string(),
            app_name: "Example".to_string(),
            window_title: Some("Title".to_string()),
            display_id: 1,
        };

        let (closed_a, _open_a) = segmenter.on_click(now, &ctx);
        assert!(closed_a.is_none());

        let (closed_b, open_b) = segmenter.on_click(now + chrono::Duration::seconds(3), &ctx);
        assert!(closed_b.is_some());
        let closed = closed_b.expect("segment should close");
        assert!(closed.ended_at.is_some());
        assert!(open_b.ended_at.is_none());
    }
}
