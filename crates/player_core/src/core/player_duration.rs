use crate::PlayCore;
use anyhow::{Context as _, bail};
use gpui_kit::{Context, http_client::Url};
use gstreamer::{self as gst, prelude::*};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

impl PlayCore {
    pub(crate) fn start_local_duration_probe(&mut self, cx: &mut Context<Self>) {
        let uri = self.player_static.url.clone();
        let Some(path) = Url::parse(&uri)
            .ok()
            .and_then(|url| url.to_file_path().ok())
        else {
            return;
        };
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mp3"))
        {
            return;
        }
        // Headerless VBR MP3 duration queries are bitrate estimates, even at EOS.
        // Decode once off the UI thread; use decoded timestamps for editing bounds.
        self.progress.duration_probe_pending = true;
        let session = self.pipeline.session_id;
        log::info!(
            "[gst:duration] measuring local MP3: session={session} path={}",
            path.display()
        );
        self.task.duration_probe_task = Some(cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move {
                measure_mp3_duration(&uri)
            }).await;
            let _ = this.update(cx, |this, cx| {
                if !this.pipeline.is_current_session(session) {
                    return;
                }
                this.progress.duration_probe_pending = false;
                match result {
                    Ok(duration) => {
                        this.progress.duration = Some(duration);
                        this.progress.duration_is_exact = true;
                        log::info!("[gst:duration] decoded duration: session={session} duration={duration:?}");
                    }
                    Err(error) => log::warn!("[gst:duration] measurement failed: session={session} error={error:#}"),
                }
                this.task.duration_probe_task = None;
                cx.notify();
            });
        }));
    }
}

/// Measure decoded audio rather than the parser's bitrate-derived duration.
/// No audio device is opened, and the original file is never modified.
pub(super) fn measure_mp3_duration(uri: &str) -> anyhow::Result<Duration> {
    gst::init()?;
    let pipeline = gst::Pipeline::new();
    let source = gst::ElementFactory::make("uridecodebin")
        .property("uri", uri)
        .build()?;
    let sink = gst::ElementFactory::make("fakesink")
        .property("sync", false)
        .property("async", false)
        .build()?;
    let end = Arc::new(Mutex::new(0u64));
    let measured = end.clone();
    let sink_pad = sink
        .static_pad("sink")
        .context("测量音频输出缺少 sink pad")?;
    sink_pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        if let Some(buffer) = info.buffer() {
            if let (Some(pts), Some(duration)) = (buffer.pts(), buffer.duration()) {
                let mut end = measured.lock().unwrap();
                *end = (*end).max(pts.nseconds().saturating_add(duration.nseconds()));
            }
        }
        gst::PadProbeReturn::Ok
    });
    source.connect_pad_added(move |_, pad| {
        let audio = pad
            .current_caps()
            .and_then(|caps| {
                caps.structure(0)
                    .map(|structure| structure.name().starts_with("audio/x-raw"))
            })
            .unwrap_or(false);
        if audio && !sink_pad.is_linked() {
            if let Err(error) = pad.link(&sink_pad) {
                log::warn!("[gst:duration] decoded audio link failed: {error}");
            }
        }
    });
    pipeline.add_many([&source, &sink])?;
    let result = (|| {
        pipeline.set_state(gst::State::Playing)?;
        let bus = pipeline.bus().context("测量音频缺少消息总线")?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if Instant::now() >= deadline {
                bail!("测量音频时长超时");
            }
            let Some(message) = bus.timed_pop(gst::ClockTime::from_mseconds(100)) else {
                continue;
            };
            match message.view() {
                gst::MessageView::Eos(_) => break,
                gst::MessageView::Error(error) => bail!("{} ({:?})", error.error(), error.debug()),
                _ => {}
            }
        }
        let duration = Duration::from_nanos(*end.lock().unwrap());
        if duration.is_zero() {
            bail!("没有解码到有效音频采样");
        }
        Ok(duration)
    })();
    let _ = pipeline.set_state(gst::State::Null);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        PlayCoreExport, PlayCoreExportRequest, PlayCoreExportTrim, PlayCoreTranscodeFormat,
    };

    #[test]
    #[ignore = "requires MEDIO_AUDIO_SMOKE_URI pointing to a real local MP3"]
    fn local_mp3_duration_and_tail_export() {
        let uri = std::env::var("MEDIO_AUDIO_SMOKE_URI").unwrap();
        let duration = measure_mp3_duration(&uri).unwrap();
        let input = Url::parse(&uri).unwrap().to_file_path().unwrap();
        let directory =
            std::env::temp_dir().join(format!("medio-duration-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        let output = directory.join("tail.wav");
        let result = (|| -> anyhow::Result<()> {
            PlayCoreExport::export_blocking(PlayCoreExportRequest {
                input,
                output: output.clone(),
                format: PlayCoreTranscodeFormat::WAV,
                trim: Some(PlayCoreExportTrim {
                    start: duration - Duration::from_secs(3),
                    end: duration,
                }),
            })?;
            let tail_uri = Url::from_file_path(&output).unwrap();
            let tail_duration = measure_mp3_duration(tail_uri.as_str())?;
            println!("decoded source={duration:?}; last 3 seconds exported={tail_duration:?}");
            anyhow::ensure!(
                tail_duration.abs_diff(Duration::from_secs(3)) < Duration::from_millis(30),
                "tail was truncated: {tail_duration:?}"
            );
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&directory);
        result.unwrap();
    }
}
