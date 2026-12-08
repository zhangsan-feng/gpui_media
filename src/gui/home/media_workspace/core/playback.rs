use super::super::MediaWorkspace;
use super::file_path_from_url;
use gpui_kit::Context;
use player_core::PlayStatic;

impl MediaWorkspace {
    pub(in crate::gui::home::media_workspace) fn toggle_playback(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.playlist_delete_in_progress || self.save_in_progress {
            return;
        }
        self.toggle_editor_playback(cx);
    }
    pub(in crate::gui::home::media_workspace) fn open_playlist_item_folder(
        &self,
        item: &PlayStatic,
        cx: &mut Context<Self>,
    ) {
        let path = match file_path_from_url(&item.url) {
            Ok(path) => path,
            Err(error) => {
                log::warn!(
                    "[media-workspace:folder] refusing to open folder for non-local item id={} url={}: {error:#}",
                    item.id,
                    item.url
                );
                return;
            }
        };
        log::info!(
            "[media-workspace:folder] revealing file in folder: item_id={} path={} exists={}",
            item.id,
            path.display(),
            path.exists()
        );
        cx.reveal_path(&path);
    }

    pub(in crate::gui::home::media_workspace) fn set_auto_play_next(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.auto_play_next == enabled {
            return;
        }
        self.auto_play_next = enabled;
        log::info!("[media-workspace:auto-next] enabled={enabled}");
        cx.notify();
    }

    pub(in crate::gui::home::media_workspace) fn play_next_after_finished(
        &mut self,
        finished: &PlayStatic,
        cx: &mut Context<Self>,
    ) {
        if self.playlist_delete_in_progress || self.save_in_progress {
            return;
        }
        let Some(index) = self.current_index else {
            return;
        };
        let Some(current) = self.play_list.get(index) else {
            return;
        };
        if current.id != finished.id || current.url != finished.url {
            log::debug!(
                "[media-workspace:auto-next] ignored stale completion: finished_id={} current_id={}",
                finished.id,
                current.id
            );
            return;
        }
        let has_edits = self.clip.timeline.as_ref().is_some_and(|timeline| {
            self.clip
                .source_duration
                .is_some_and(|duration| timeline.duration() != duration)
        });
        if !self.clip.selections.is_empty() || has_edits {
            log::info!(
                "[media-workspace:auto-next] retained editing item: selections={} has_edits={has_edits} item_id={}",
                self.clip.selections.len(),
                finished.id
            );
            return;
        }
        if !self.auto_play_next {
            log::info!(
                "[media-workspace:auto-next] stopped at current item: enabled=false item_id={}",
                finished.id
            );
            return;
        }
        let Some(next) = self.play_list.get(index + 1) else {
            log::info!(
                "[media-workspace:auto-next] playlist finished: item_id={} count={}",
                finished.id,
                self.play_list.len()
            );
            return;
        };
        log::info!(
            "[media-workspace:auto-next] finished_id={} next_id={} next_index={}",
            finished.id,
            next.id,
            index + 1
        );
        self._play_next(cx);
    }
}
