use super::super::MediaWorkspace;
use gpui_kit::{Context, IsZero, Pixels, Point};
use std::time::Duration;

impl MediaWorkspace {
    fn timeline_zoom_limit(&self) -> f64 {
        let width = self
            .clip
            .timeline_bounds
            .map(|bounds| bounds.size.width.as_f32().max(1.0) as f64)
            .unwrap_or(1.0);
        // One logical pixel represents at least one millisecond.
        (self.edited_duration().as_secs_f64() * 1000.0 / width).max(1.0)
    }

    pub(in crate::gui::home::media_workspace) fn timeline_zoom(&self) -> f64 {
        2.0_f64
            .powf(self.clip.timeline_zoom_step as f64 / 2.0)
            .min(self.timeline_zoom_limit())
    }

    pub(in crate::gui::home::media_workspace) fn timeline_viewport(&self) -> (Duration, Duration) {
        let duration = self.edited_duration();
        let span = duration.div_f64(self.timeline_zoom());
        let start = self
            .clip
            .timeline_view_start
            .min(duration.saturating_sub(span));
        (start, span)
    }

    pub(in crate::gui::home::media_workspace) fn reset_timeline_zoom(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.clip.timeline_zoom_step = 0;
        self.clip.timeline_view_start = Duration::ZERO;
        log::info!("[media-editor:viewport] fit full timeline");
        cx.notify();
    }

    pub(in crate::gui::home::media_workspace) fn scroll_timeline(
        &mut self,
        position: Point<Pixels>,
        delta: Point<Pixels>,
        control: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.save_in_progress
            || self.clip.selection_anchor.is_some()
            || self.clip.selection_resize.is_some()
            || self.clip.selection_dragging
        {
            return false;
        }
        let Some(bounds) = self.clip.timeline_bounds else {
            return false;
        };
        let duration = self.edited_duration();
        if duration.is_zero() {
            return false;
        }
        let amount = if delta.y.is_zero() {
            delta.x.as_f32()
        } else {
            delta.y.as_f32()
        };
        if !amount.is_finite() || amount == 0.0 {
            return false;
        }
        let (start, span) = self.timeline_viewport();
        let width = bounds.size.width.as_f32().max(1.0);
        if control {
            let anchor = ((position.x - bounds.origin.x).as_f32() / width).clamp(0.0, 1.0) as f64;
            let anchor_time = start.as_secs_f64() + span.as_secs_f64() * anchor;
            let max_step = (self.timeline_zoom_limit().log2() * 2.0).ceil() as u8;
            let current_step = self.clip.timeline_zoom_step.min(max_step);
            self.clip.timeline_zoom_step = if amount > 0.0 {
                current_step.saturating_add(1).min(max_step)
            } else {
                current_step.saturating_sub(1)
            };
            let new_span = duration.div_f64(self.timeline_zoom());
            let new_start = (anchor_time - new_span.as_secs_f64() * anchor)
                .clamp(0.0, duration.saturating_sub(new_span).as_secs_f64());
            self.clip.timeline_view_start = Duration::from_secs_f64(new_start);
            log::info!(
                "[media-editor:viewport] zoom={:.2} start={:?} span={new_span:?} milliseconds_per_pixel={:.3}",
                self.timeline_zoom(),
                self.clip.timeline_view_start,
                new_span.as_secs_f64() * 1000.0 / width as f64
            );
        } else if self.clip.timeline_zoom_step > 0 {
            let movement = if delta.x.is_zero() {
                delta.y.as_f32()
            } else {
                delta.x.as_f32()
            };
            let new_start = (start.as_secs_f64()
                - movement as f64 / width as f64 * span.as_secs_f64())
            .clamp(0.0, duration.saturating_sub(span).as_secs_f64());
            self.clip.timeline_view_start = Duration::from_secs_f64(new_start);
            log::debug!(
                "[media-editor:viewport] pan start={:?} span={span:?}",
                self.clip.timeline_view_start
            );
        } else {
            return false;
        }
        cx.notify();
        true
    }
}
