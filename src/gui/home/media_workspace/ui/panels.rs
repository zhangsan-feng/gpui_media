use super::super::{MediaWorkspace, PANEL_TRANSITION_DURATION, SidePanelState};
use gpui_kit::*;

impl MediaWorkspace {
    pub(super) fn render_timeline_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let timeline = div()
            .id("workspace-timeline-panel")
            .w_full()
            .min_h_0()
            .flex_shrink_0()
            .overflow_hidden()
            .child(self.render_timeline(cx));
        match self.side_panel_state {
            SidePanelState::Open => timeline.into_any_element(),
            SidePanelState::Closed => timeline.max_h(px(0.)).into_any_element(),
            SidePanelState::Opening | SidePanelState::Closing => {
                let from = self.side_panel_animation_from;
                let target = if self.side_panel_state == SidePanelState::Opening {
                    1.0
                } else {
                    0.0
                };
                timeline
                    .with_animation(
                        format!("workspace-timeline-{}", self.side_panel_animation_id),
                        Animation::new(PANEL_TRANSITION_DURATION).with_easing(ease_in_out),
                        move |timeline, delta| {
                            let progress = from + (target - from) * delta;
                            timeline.max_h(px(240. * progress)).opacity(progress)
                        },
                    )
                    .into_any_element()
            }
        }
    }
}
