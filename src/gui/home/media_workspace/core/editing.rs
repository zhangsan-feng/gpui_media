use super::super::{ClipSelection, MediaWorkspace, TimelineTarget};
use gpui_kit::{AsyncApp, Context, ExternalPaths, PathPromptOptions, Pixels, Point};
use player_core::{PlayCoreExportTrim, PlayCoreTimeline};
use std::time::Duration;

impl MediaWorkspace {
    pub(in crate::gui::home::media_workspace) fn sync_clip_selection(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.save_in_progress {
            return;
        }
        let state = self.play_core.read(cx)._view_state();
        let source_key = format!("{}\n{}", state.player.id, state.player.url);
        if self.clip.source_key != source_key {
            log::info!(
                "[media-editor:timeline] source changed: item_id={}",
                state.player.id
            );
            self.clip = ClipSelection {
                source_key,
                ..Default::default()
            };
        }
        if let Some(duration) = state.duration.filter(|value| !value.is_zero()) {
            if let (Some(previous), Some(timeline)) =
                (self.clip.source_duration, self.clip.timeline.as_mut())
            {
                if previous != duration {
                    timeline.update_source_duration(previous, duration);
                    self.clip.source_duration = Some(duration);
                    let edited_duration = timeline.duration();
                    for selection in &mut self.clip.selections {
                        selection.end = selection.end.min(edited_duration);
                    }
                    self.clip.selections.retain(|range| range.start < range.end);
                    log::info!(
                        "[media-editor:duration] source corrected: item_id={} previous={previous:?} duration={duration:?} edited={edited_duration:?}",
                        state.player.id
                    );
                }
            } else if self.clip.timeline.is_none() {
                self.clip.source_duration = Some(duration);
                self.clip.timeline = Some(PlayCoreTimeline::new(duration));
            }
        }
        if state.is_paused
            && self
                .clip
                .active_preview
                .is_some_and(|range| state.position >= range.end)
        {
            self.clip.active_preview = None;
            if self.clip.preview_ranges.is_empty() {
                let auto_next = self.clip.preview_auto_next;
                self.clip.preview_auto_next = false;
                log::info!(
                    "[media-workspace:auto-next] preview finished: full_timeline={auto_next} enabled={} item_id={}",
                    self.auto_play_next,
                    state.player.id
                );
                if auto_next {
                    self.play_next_after_finished(&state.player, cx);
                }
            } else {
                self.play_next_preview(cx);
            }
        }
    }

    pub(in crate::gui::home::media_workspace) fn edited_duration(&self) -> Duration {
        self.clip
            .timeline
            .as_ref()
            .map(|timeline| timeline.duration())
            .unwrap_or_default()
    }

    pub(in crate::gui::home::media_workspace) fn edited_position(
        &self,
        cx: &Context<Self>,
    ) -> Duration {
        let position = self.play_core.read(cx)._progress().position;
        self.clip
            .timeline
            .as_ref()
            .map(|timeline| timeline.edited_position(position))
            .unwrap_or_default()
    }

    pub(in crate::gui::home::media_workspace) fn clip_range(
        &self,
        cx: &Context<Self>,
    ) -> Option<PlayCoreExportTrim> {
        let state = self.play_core.read(cx)._view_state();
        let duration = self.edited_duration();
        if self.save_in_progress
            || duration.is_zero()
            || state.is_idle
            || state.is_loading
            || state.error_message.is_some()
        {
            return None;
        }
        Some(PlayCoreExportTrim {
            start: Duration::ZERO,
            end: duration,
        })
    }

    fn clear_preview(&mut self) {
        self.clip.active_preview = None;
        self.clip.preview_ranges.clear();
        self.clip.preview_auto_next = false;
    }

    pub(in crate::gui::home::media_workspace) fn pause_editor(&mut self, cx: &mut Context<Self>) {
        self.clear_preview();
        self.play_core.update(cx, |player, cx| player._pause(cx));
    }

    pub(in crate::gui::home::media_workspace) fn import_media_files(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.save_in_progress {
            return;
        }
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("导入视频或音频素材".into()),
        });
        let entity = cx.entity();
        let mut cx_async = cx.to_async();
        cx.spawn(move |_, _: &mut AsyncApp| async move {
            match dialog.await {
                Ok(Ok(Some(paths))) => {
                    let _ = entity.update(&mut cx_async, |this, cx| {
                        this.import_dropped_media(&ExternalPaths(paths.into_iter().collect()), cx);
                    });
                }
                Ok(Ok(None)) => {}
                result => {
                    log::error!("[media-editor:import] file picker failed: {result:?}");
                    let _ = entity.update(&mut cx_async, |this, cx| {
                        this.clip.error = Some("无法打开素材选择器，详情见日志".into());
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    pub(in crate::gui::home::media_workspace) fn import_dropped_media(
        &mut self,
        paths: &ExternalPaths,
        cx: &mut Context<Self>,
    ) {
        if self.save_in_progress {
            return;
        }
        if self.playlist_delete_in_progress {
            return;
        }
        let first = self.play_list.len();
        for path in paths
            .paths()
            .iter()
            .filter(|path| path.is_file() && super::is_supported_media_file(path))
        {
            if let Some(item) = self
                .play_core
                .read(cx)
                ._file_drop_source(&ExternalPaths(std::iter::once(path.clone()).collect()))
            {
                self._append_play_item(item, cx);
            }
        }
        let count = self.play_list.len() - first;
        if count > 0 {
            log::info!("[media-editor:import] imported {count} media files");
            self._play_item(first, cx);
        } else {
            self.clip.error = Some("未找到支持的视频或音频文件".into());
            cx.notify();
        }
    }

    pub(in crate::gui::home::media_workspace) fn seek_editor(
        &mut self,
        position: Duration,
        cx: &mut Context<Self>,
    ) {
        if self.save_in_progress {
            return;
        }
        self.clear_preview();
        let Some(source_position) = self
            .clip
            .timeline
            .as_ref()
            .and_then(|timeline| timeline.source_position(position))
        else {
            return;
        };
        let seeked = self.play_core.update(cx, |player, cx| {
            player._drag_progress(source_position, cx) && player._commit_progress_drag(cx)
        });
        self.clip.error = if seeked {
            None
        } else {
            log::warn!(
                "[media-editor:seek] failed: edited={position:?} source={source_position:?}"
            );
            Some("无法定位，请等待素材加载完成；详情见日志".into())
        };
        cx.notify();
    }

    pub(in crate::gui::home::media_workspace) fn move_timeline_pointer(
        &mut self,
        target: TimelineTarget,
        point: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.save_in_progress {
            return;
        }
        let Some(position) = self.timeline_position(point) else {
            return;
        };
        match target {
            TimelineTarget::Playhead => self.seek_editor(position, cx),
            TimelineTarget::Selection => {
                let Some(anchor) = self.clip.selection_anchor else {
                    return;
                };
                if !self.clip.selection_dragging {
                    self.pause_editor(cx);
                    self.clip.active_selection = Some(self.clip.selections.len());
                    self.clip.selections.push(PlayCoreExportTrim {
                        start: anchor,
                        end: anchor,
                    });
                }
                let duration = self.edited_duration();
                let gap = Duration::from_millis(1).min(duration);
                let start = anchor.min(position).min(duration.saturating_sub(gap));
                let end = anchor.max(position).max(start + gap).min(duration);
                if let Some(index) = self.clip.active_selection {
                    self.clip.selections[index] = PlayCoreExportTrim { start, end };
                }
                self.clip.selection_dragging = true;
                self.clip.error = None;
                cx.notify();
            }
            TimelineTarget::SelectionStart | TimelineTarget::SelectionEnd => {
                let Some(index) = self.clip.active_selection else {
                    return;
                };
                let Some(mut range) = self.clip.selections.get(index).copied() else {
                    return;
                };
                if self.clip.selection_resize != Some(target) {
                    return;
                }
                let gap = Duration::from_millis(1).min(self.edited_duration());
                if target == TimelineTarget::SelectionStart {
                    range.start = position.min(range.end.saturating_sub(gap));
                } else {
                    range.end = position.max(range.start + gap).min(self.edited_duration());
                }
                self.clip.selections[index] = range;
                self.clip.selection_dragging = true;
                self.clip.error = None;
                cx.notify();
            }
        }
    }

    fn timeline_position(&self, point: Point<Pixels>) -> Option<Duration> {
        let bounds = self.clip.timeline_bounds?;
        let duration = self.edited_duration();
        if duration.is_zero() {
            return None;
        }
        let ratio = ((point.x.as_f32() - bounds.origin.x.as_f32())
            / bounds.size.width.as_f32().max(1.0))
        .clamp(0.0, 1.0);
        let (start, span) = self.timeline_viewport();
        let position = start + span.mul_f64(ratio as f64);
        Some(
            Duration::from_secs_f64((position.as_secs_f64() * 1000.0).round() / 1000.0)
                .min(duration),
        )
    }

    pub(in crate::gui::home::media_workspace) fn cancel_timeline_selection(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.save_in_progress {
            return;
        }
        self.clip.selections.clear();
        log::info!("[media-editor:selection] cleared all selections");
        self.clip.active_selection = None;
        self.clip.selection_anchor = None;
        self.clip.selection_dragging = false;
        self.clip.selection_resize = None;
        cx.notify();
    }

    pub(in crate::gui::home::media_workspace) fn begin_selection_resize(
        &mut self,
        index: usize,
        target: TimelineTarget,
        cx: &mut Context<Self>,
    ) {
        if self.save_in_progress {
            return;
        }
        if self.clip_range(cx).is_none() || index >= self.clip.selections.len() {
            return;
        }
        self.clip.selection_anchor = None;
        self.clip.selection_dragging = false;
        self.clip.selection_resize = Some(target);
        self.clip.active_selection = Some(index);
        self.pause_editor(cx);
        log::info!(
            "[media-editor:selection] resizing index={index} {} boundary",
            if target == TimelineTarget::SelectionStart {
                "start"
            } else {
                "end"
            }
        );
    }

    pub(in crate::gui::home::media_workspace) fn begin_timeline_selection(
        &mut self,
        point: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.save_in_progress {
            return;
        }
        if self.clip_range(cx).is_none() {
            return;
        }
        let Some(position) = self.timeline_position(point) else {
            return;
        };
        self.clip.active_selection = None;
        self.clip.selection_dragging = false;
        self.clip.selection_resize = None;
        self.clip.selection_anchor = Some(position);
    }

    pub(in crate::gui::home::media_workspace) fn finish_timeline_selection(
        &mut self,
        point: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.save_in_progress {
            return;
        }
        let was_dragging = self.clip.selection_dragging;
        if was_dragging {
            self.move_timeline_pointer(
                self.clip
                    .selection_resize
                    .unwrap_or(TimelineTarget::Selection),
                point,
                cx,
            );
        }
        self.clip.selection_anchor = None;
        self.clip.selection_dragging = false;
        self.clip.selection_resize = None;
        if was_dragging {
            if let Some(range) = self
                .clip
                .active_selection
                .and_then(|index| self.clip.selections.get(index))
                .copied()
            {
                self.seek_editor(range.start, cx);
            }
            self.normalize_selections();
            self.log_clip_selection(cx);
        }
        self.clip.active_selection = None;
        cx.notify();
    }

    fn normalize_selections(&mut self) {
        self.clip.selections.sort_by_key(|range| range.start);
        let mut merged: Vec<PlayCoreExportTrim> = Vec::new();
        for range in self.clip.selections.drain(..) {
            if range.start >= range.end {
                continue;
            }
            if let Some(last) = merged.last_mut().filter(|last| range.start <= last.end) {
                last.end = last.end.max(range.end);
            } else {
                merged.push(range);
            }
        }
        self.clip.selections = merged;
    }

    pub(in crate::gui::home::media_workspace) fn play_timeline_at(
        &mut self,
        point: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.clip_range(cx).is_none() {
            return;
        }
        let Some(position) = self.timeline_position(point) else {
            return;
        };
        let end = self.edited_duration();
        log::info!(
            "[media-editor:seek] timeline click: edited={position:?} end={end:?} selections={} play={}",
            self.clip.selections.len(),
            position < end
        );
        if position < end {
            self.start_preview(
                PlayCoreExportTrim {
                    start: position,
                    end,
                },
                cx,
            );
        } else {
            self.pause_editor(cx);
            self.seek_editor(position, cx);
        }
    }

    pub(in crate::gui::home::media_workspace) fn reset_clip_selection(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.save_in_progress {
            return;
        }
        self.clear_preview();
        self.play_core.update(cx, |player, cx| player._pause(cx));
        self.clip.timeline = self
            .play_core
            .read(cx)
            ._progress()
            .duration
            .map(PlayCoreTimeline::new);
        self.clip.error = None;
        self.cancel_timeline_selection(cx);
        self.reset_timeline_zoom(cx);
        self.seek_editor(Duration::ZERO, cx);
        log::info!("[media-editor:timeline] reset edits to full source");
    }

    fn play_next_preview(&mut self, cx: &mut Context<Self>) {
        let Some(range) = self.clip.preview_ranges.pop_front() else {
            return;
        };
        self.clip.active_preview = Some(range);
        log::info!(
            "[media-editor:preview] source range {:?}..{:?}, {} queued",
            range.start,
            range.end,
            self.clip.preview_ranges.len()
        );
        let played = self.play_core.update(cx, |player, cx| {
            player._play_segment(range.start, range.end, cx)
        });
        if !played {
            self.clear_preview();
            self.clip.error = Some("预览失败，素材可能不支持定位；详情见日志".into());
            cx.notify();
        }
    }

    fn start_preview(&mut self, range: PlayCoreExportTrim, cx: &mut Context<Self>) {
        self.start_preview_ranges(vec![range], true, cx);
    }

    fn start_preview_ranges(
        &mut self,
        selections: Vec<PlayCoreExportTrim>,
        auto_next: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(timeline) = self.clip.timeline.as_ref() else {
            return;
        };
        let ranges: Vec<_> = selections
            .into_iter()
            .flat_map(|range| timeline.ranges_for(range))
            .collect();
        if ranges.is_empty() {
            return;
        }
        self.clear_preview();
        self.clip.preview_auto_next = auto_next;
        self.clip.error = None;
        self.clip.preview_ranges = ranges.into();
        self.play_next_preview(cx);
    }

    pub(in crate::gui::home::media_workspace) fn preview_clip(&mut self, cx: &mut Context<Self>) {
        if self.save_in_progress {
            return;
        }
        let Some(full) = self.clip_range(cx) else {
            return;
        };
        let auto_next = self.clip.selections.is_empty();
        let ranges = if auto_next {
            vec![full]
        } else {
            self.clip.selections.clone()
        };
        log::info!(
            "[media-editor:preview] selected_ranges={} full_timeline={auto_next}",
            ranges.len()
        );
        self.start_preview_ranges(ranges, auto_next, cx);
    }

    pub(in crate::gui::home::media_workspace) fn toggle_editor_playback(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.save_in_progress {
            return;
        }
        let state = self.play_core.read(cx)._view_state();
        if state.is_playing {
            self.clear_preview();
            self.play_core.update(cx, |player, cx| player._pause(cx));
            return;
        }
        let Some(full) = self.clip_range(cx) else {
            return;
        };
        let auto_next = self.clip.selections.is_empty();
        let mut ranges = if auto_next {
            vec![full]
        } else {
            self.clip.selections.clone()
        };
        let position = self.edited_position(cx);
        if let Some(index) = ranges
            .iter()
            .position(|range| position >= range.start && position < range.end)
        {
            ranges.drain(..index);
            ranges[0].start = position;
        }
        self.start_preview_ranges(ranges, auto_next, cx);
    }

    pub(in crate::gui::home::media_workspace) fn delete_selected_clip(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.save_in_progress {
            return;
        }
        if self.clip.selections.is_empty() {
            return;
        }
        self.normalize_selections();
        let selections = self.clip.selections.clone();
        let Some(start) = selections.first().map(|range| range.start) else {
            return;
        };
        self.clear_preview();
        self.play_core.update(cx, |player, cx| player._pause(cx));
        if let Some(timeline) = self.clip.timeline.as_mut() {
            for selection in selections.iter().rev() {
                timeline.delete(*selection);
            }
        }
        self.cancel_timeline_selection(cx);
        self.clip.error = None;
        let duration = self.edited_duration();
        self.seek_editor(start.min(duration), cx);
        log::info!(
            "[media-editor:timeline] deleted selections={selections:?}; remaining={:?} spans={}",
            duration,
            self.clip
                .timeline
                .as_ref()
                .map(|timeline| timeline.ranges().len())
                .unwrap_or(0)
        );
        cx.notify();
    }

    pub(in crate::gui::home::media_workspace) fn log_clip_selection(&self, _: &Context<Self>) {
        for (index, range) in self.clip.selections.iter().enumerate() {
            log::info!(
                "[media-editor:selection] index={index} count={} edited range {:?}..{:?} length={:?}",
                self.clip.selections.len(),
                range.start,
                range.end,
                range.end - range.start
            );
        }
    }
}
